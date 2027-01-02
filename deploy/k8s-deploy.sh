#!/usr/bin/env bash
# Deploy the hub (UI + API) to Kubernetes. Run inside the image by deploy/k8s.sh, which `make
# deploy` starts:  bash deploy/k8s-deploy.sh IMAGE
# In the working folder are the settings (.env) and, if there are any, the certificates that the
# cluster (k8s-ca.pem) and everything else (ca.pem) are checked with.
#
# Everything goes through the API server with curl: permissions are checked first
# (SelfSubjectAccessReview), then objects are applied with server-side apply, so
# re-running is an update. The hub it creates drives one pod per node in the same
# namespace with its own service account (hub/runtime/k8s.rs).
set -uo pipefail

. "$(dirname "$0")/env.sh"
IMAGE=$1 ENV_FILE=.env
API=$(env_get K8S_API_SERVER); TOKEN=$(env_get K8S_TOKEN)
NS=$(env_get K8S_NAMESPACE); NS=${NS:-crossdock}
SA=$(env_get K8S_SERVICE_ACCOUNT); SA=${SA:-crossdock}
NODE_PORT=$(env_get DASHBOARD_NODE_PORT); NODE_PORT=${NODE_PORT:-30090}
REG_USER=$(env_get REGISTRY_USERNAME); REG_PASS=$(env_get REGISTRY_PASSWORD)
REG_HOST=${IMAGE%%/*}
NAME=crossdock-hub
PULL=registry-pull
SETTINGS=crossdock-settings
FAILED=0
ok()   { echo "  [ok]   $*"; }
fail() { echo "  [FAIL] $*"; FAILED=1; }
CA=; CA_CERT=$(env_get CA_CERT)
if [ -f k8s-ca.pem ]; then CA=k8s-ca.pem
elif [ -n "$CA_CERT" ]; then
    CA=cluster.pem; base64 -d <<< "$CA_CERT" > "$CA" || { echo "  [FAIL] CA_CERT is not a certificate file in base64"; exit 1; }
elif [ -f ca.pem ]; then CA=ca.pem
fi
TLS=(); [ -n "$CA" ] && TLS=(--cacert "$CA")
if [ "$(env_get K8S_TLS_VERIFY)" = false ]; then
    TLS=(-k); echo "  [warn] K8S_TLS_VERIFY=false: the token goes to whoever answers at $API"
fi
# curl with the token, which it reads from a pipe: a command line can be seen by everybody.
ask() { curl -s ${TLS[@]+"${TLS[@]}"} --noproxy '*' -K <(printf 'header = "Authorization: Bearer %s"\n' "$TOKEN") "$@"; }

# Sets $BODY and $CODE (HTTP status). Never call it inside $(...): a subshell loses them.
CODE=""; BODY=""
call() {
    local method=$1 path=$2 ctype=${3:-application/json} data=${4:-}
    local out
    if [ -n "$data" ]; then
        out=$(printf '%s' "$data" | ask -m 60 -X "$method" -H "Content-Type: $ctype" \
            --data-binary @- -w '\n%{http_code}' "$API$path")
    else
        out=$(ask -m 60 -X "$method" -w '\n%{http_code}' "$API$path")
    fi
    CODE=${out##*$'\n'}
    BODY=${out%$'\n'*}
}
apply() {  # apply PATH JSON
    call PATCH "$1?fieldManager=crossdock-deploy&force=true" application/apply-patch+yaml "$2"
    case "$CODE" in 200|201) return 0;; *) echo "    HTTP $CODE: $(printf '%s' "$BODY" | head -c 400)"; return 1;; esac
}
can() {  # can VERB GROUP RESOURCE [SUBRESOURCE]
    call POST /apis/authorization.k8s.io/v1/selfsubjectaccessreviews application/json \
        "{\"apiVersion\":\"authorization.k8s.io/v1\",\"kind\":\"SelfSubjectAccessReview\",\"spec\":{\"resourceAttributes\":{\"namespace\":\"$NS\",\"verb\":\"$1\",\"group\":\"$2\",\"resource\":\"$3\",\"subresource\":\"${4:-}\"}}}"
    printf '%s' "$BODY" | grep -q '"allowed": *true'
}

echo "==> Preflight: Kubernetes API $API, namespace $NS"
call GET /version; VER=$BODY
[ "$CODE" = 200 ] && ok "API server reachable ($(printf '%s' "$VER" | grep -o '"gitVersion": *"[^"]*"' | head -1 | cut -d'"' -f4))" \
    || { WHY=$(ask -S -m 10 -o /dev/null "$API/version" 2>&1)
         fail "API server not reachable or token rejected (HTTP '$CODE')${WHY:+: $WHY}"
         case "$WHY" in *certificate*) echo "         Set K8S_CA_FILE to the certificate of the cluster (certificate-authority-data of a kubeconfig, decoded), or K8S_TLS_VERIFY=false to go on without checking it.";; esac
         exit 1; }
call GET "/api/v1/namespaces/$NS" >/dev/null
[ "$CODE" = 200 ] && ok "namespace $NS visible" || fail "namespace $NS not visible to this token (HTTP $CODE)"
call GET "/api/v1/namespaces/$NS/serviceaccounts/$SA" >/dev/null
[ "$CODE" = 200 ] && ok "service account $SA exists" || fail "service account $SA not found in $NS (HTTP $CODE)"

# What this script does itself. What the app needs to run loads, it tries itself in the check below.
NEED=(
  "create:apps:deployments" "patch:apps:deployments" "get:apps:deployments"
  "create:batch:jobs" "patch:batch:jobs" "get:batch:jobs"
  "create::services" "patch::services"
  "create::secrets" "patch::secrets"
  "list::pods" "get::pods:log"
)
for n in "${NEED[@]}"; do
    IFS=: read -r verb group res sub <<<"$n"
    if can "$verb" "$group" "$res" "$sub"; then ok "may $verb ${res}${sub:+/$sub}"; else fail "may NOT $verb ${res}${sub:+/$sub} (group '${group:-core}')"; fi
done
HAS_PVC=0
if can create "" persistentvolumeclaims; then
    call GET /apis/storage.k8s.io/v1/storageclasses
    if [ "$CODE" = 200 ] && printf '%s' "$BODY" | grep -q 'storageclass.kubernetes.io/is-default-class": *"true"'; then
        HAS_PVC=1; ok "default storage class present — hub data gets a persistent volume"
    else
        echo "  [warn] no default storage class — hub history (hub_data) will use emptyDir and reset on restart"
    fi
else
    echo "  [warn] may not create persistentvolumeclaims — hub history will use emptyDir and reset on restart"
fi
[ "$FAILED" = 0 ] || { echo "==> ERROR: the token may not deploy; ask the cluster admin to grant the [FAIL] items to it"; exit 1; }

echo "==> Applying"
AUTH=$(printf '%s:%s' "$REG_USER" "$REG_PASS" | base64 -w0)
DOCKERCFG=$(printf '{"auths":{"%s":{"username":"%s","password":"%s","auth":"%s"}}}' "$REG_HOST" "$REG_USER" "$REG_PASS" "$AUTH" | base64 -w0)
apply "/api/v1/namespaces/$NS/secrets/$PULL" \
  "{\"apiVersion\":\"v1\",\"kind\":\"Secret\",\"metadata\":{\"name\":\"$PULL\",\"namespace\":\"$NS\"},\"type\":\"kubernetes.io/dockerconfigjson\",\"data\":{\".dockerconfigjson\":\"$DOCKERCFG\"}}" \
  && ok "image-pull secret $PULL" || { echo "==> ERROR: secret"; exit 1; }

# The app's settings: the .env file as one secret, mounted into the hub and every run.
CA_ENTRY=""
[ ! -f ca.pem ] || CA_ENTRY=",\"ca.pem\":\"$(base64 -w0 < ca.pem)\""
# Settings only the deployment needs (registry, cluster, build host) stay out of the cluster.
ENV_B64=$( { sh deploy/env.sh app "$ENV_FILE" | grep -v '^CA_CERT_FILE='; [ ! -f ca.pem ] || echo "CA_CERT_FILE=/etc/crossdock/ca.pem"; } | base64 -w0)
apply "/api/v1/namespaces/$NS/secrets/$SETTINGS" \
  "{\"apiVersion\":\"v1\",\"kind\":\"Secret\",\"metadata\":{\"name\":\"$SETTINGS\",\"namespace\":\"$NS\"},\"type\":\"Opaque\",\"data\":{\".env\":\"$ENV_B64\"$CA_ENTRY}}" \
  && ok "settings secret $SETTINGS" || { echo "==> ERROR: settings secret"; exit 1; }
SET_VOL="{\"name\":\"settings\",\"secret\":{\"secretName\":\"$SETTINGS\"}}"
SET_MNT='{"name":"settings","mountPath":"/etc/crossdock","readOnly":true}'
SET_ENV='{"name":"ENV_FILE","value":"/etc/crossdock/.env"}'

# Deploy gate: run `crossdock serve ... --check` as a one-shot Job INSIDE the cluster
# (the network the hub will actually run on). It proves the connection stores and the state
# database are reachable from there, and creates any missing tables.
# A failure stops the deployment before the hub Deployment is touched.
echo "==> preflight inside the cluster"
PF="crossdock-preflight-$(date +%s)"
apply "/apis/batch/v1/namespaces/$NS/jobs/$PF" \
  "{\"apiVersion\":\"batch/v1\",\"kind\":\"Job\",\"metadata\":{\"name\":\"$PF\",\"namespace\":\"$NS\"},\"spec\":{\"backoffLimit\":0,\"ttlSecondsAfterFinished\":900,\"template\":{\"metadata\":{\"labels\":{\"preflight\":\"$PF\"}},\"spec\":{\"restartPolicy\":\"Never\",\"serviceAccountName\":\"$SA\",\"imagePullSecrets\":[{\"name\":\"$PULL\"}],\"securityContext\":{\"runAsNonRoot\":true,\"runAsUser\":185,\"seccompProfile\":{\"type\":\"RuntimeDefault\"}},\"volumes\":[$SET_VOL],\"containers\":[{\"name\":\"preflight\",\"image\":\"$IMAGE\",\"imagePullPolicy\":\"Always\",\"args\":[\"serve\",\"--data-dir\",\"/tmp/hub_data\",\"--k8s-namespace\",\"$NS\",\"--k8s-image\",\"$IMAGE\",\"--check\"],\"env\":[$SET_ENV],\"volumeMounts\":[$SET_MNT],\"securityContext\":{\"allowPrivilegeEscalation\":false,\"capabilities\":{\"drop\":[\"ALL\"]}}}]}}}}" \
  || { echo "==> ERROR: could not create the preflight job"; exit 1; }
PF_OK=""
for _ in $(seq 1 60); do
    call GET "/apis/batch/v1/namespaces/$NS/jobs/$PF"
    if printf '%s' "$BODY" | grep -q '"succeeded": *1'; then PF_OK=1; break; fi
    if printf '%s' "$BODY" | grep -q '"failed": *[1-9]'; then PF_OK=0; break; fi
    sleep 5
done
call GET "/api/v1/namespaces/$NS/pods?labelSelector=preflight%3D$PF"
POD=$(printf '%s' "$BODY" | grep -o '"name": *"'"$PF"'-[a-z0-9]*"' | head -1 | cut -d'"' -f4)
[ -n "$POD" ] && { call GET "/api/v1/namespaces/$NS/pods/$POD/log"; printf '%s\n' "$BODY" | sed 's/^/    /'; }
if [ "$PF_OK" != 1 ]; then
    echo "==> ERROR: preflight failed inside the cluster (or timed out); the hub was NOT deployed"
    exit 1
fi
ok "preflight passed in the cluster"

if [ "$HAS_PVC" = 1 ]; then
    call GET "/api/v1/namespaces/$NS/persistentvolumeclaims/$NAME-data" >/dev/null
    if [ "$CODE" = 404 ]; then
        apply "/api/v1/namespaces/$NS/persistentvolumeclaims/$NAME-data" \
          "{\"apiVersion\":\"v1\",\"kind\":\"PersistentVolumeClaim\",\"metadata\":{\"name\":\"$NAME-data\",\"namespace\":\"$NS\"},\"spec\":{\"accessModes\":[\"ReadWriteOnce\"],\"resources\":{\"requests\":{\"storage\":\"5Gi\"}}}}" \
          && ok "persistent volume claim $NAME-data" || { echo "==> ERROR: pvc"; exit 1; }
    else
        ok "persistent volume claim $NAME-data (already exists)"
    fi
    DATA_VOL="{\"name\":\"data\",\"persistentVolumeClaim\":{\"claimName\":\"$NAME-data\"}}"
else
    DATA_VOL='{"name":"data","emptyDir":{}}'
fi

# Other settings start the hub again, which reads them only then.
SETTINGS_SUM=$(printf '%s' "$ENV_B64$CA_ENTRY" | sha256sum | cut -d' ' -f1)
DEPLOY=$(cat <<EOF
{"apiVersion":"apps/v1","kind":"Deployment",
 "metadata":{"name":"$NAME","namespace":"$NS","labels":{"app":"$NAME"}},
 "spec":{"replicas":1,"strategy":{"type":"Recreate"},
  "selector":{"matchLabels":{"app":"$NAME"}},
  "template":{"metadata":{"labels":{"app":"$NAME"},"annotations":{"checksum/settings":"$SETTINGS_SUM"}},
   "spec":{"serviceAccountName":"$SA",
    "imagePullSecrets":[{"name":"$PULL"}],
    "securityContext":{"runAsNonRoot":true,"runAsUser":185,"fsGroup":185,"seccompProfile":{"type":"RuntimeDefault"}},
    "volumes":[$DATA_VOL,$SET_VOL],
    "containers":[{"name":"hub","image":"$IMAGE","imagePullPolicy":"Always",
     "args":["serve","--bind","0.0.0.0:9096","--data-dir","/work/hub_data","--k8s-namespace","$NS","--k8s-image","$IMAGE","--k8s-pull-secret","$PULL","--k8s-settings-secret","$SETTINGS"],
     "env":[$SET_ENV],
     "ports":[{"name":"http","containerPort":9096}],
     "volumeMounts":[{"name":"data","mountPath":"/work/hub_data"},$SET_MNT],
     "securityContext":{"allowPrivilegeEscalation":false,"capabilities":{"drop":["ALL"]}},
     "readinessProbe":{"httpGet":{"path":"/hub/health","port":9096},"periodSeconds":5,"failureThreshold":24},
     "resources":{"requests":{"cpu":"100m","memory":"256Mi"},"limits":{"cpu":"2","memory":"2Gi"}}}]}}}}
EOF
)
apply "/apis/apps/v1/namespaces/$NS/deployments/$NAME" "$DEPLOY" && ok "deployment $NAME" || { echo "==> ERROR: deployment"; exit 1; }

apply "/api/v1/namespaces/$NS/services/$NAME" \
  "{\"apiVersion\":\"v1\",\"kind\":\"Service\",\"metadata\":{\"name\":\"$NAME\",\"namespace\":\"$NS\"},\"spec\":{\"type\":\"NodePort\",\"selector\":{\"app\":\"$NAME\"},\"ports\":[{\"name\":\"http\",\"port\":9096,\"targetPort\":9096,\"nodePort\":$NODE_PORT}]}}" \
  && ok "service $NAME (NodePort $NODE_PORT)" || { echo "==> ERROR: service"; exit 1; }

# The number after "$1": in the answer.
number() { printf '%s' "$BODY" | grep -o "\"$1\": *[0-9]*" | head -1 | grep -o '[0-9]*$'; }

echo "==> Waiting for the hub pod"
for _ in $(seq 1 60); do
    call GET "/apis/apps/v1/namespaces/$NS/deployments/$NAME"
    # Only the pod of this version counts, not the one that is being replaced.
    if [ "$(number observedGeneration)" = "$(number generation)" ] && [ "$(number updatedReplicas)" = 1 ] && [ "$(number availableReplicas)" = 1 ]; then
        echo "==> Hub is running in namespace $NS — open any node's IP on port $NODE_PORT: http://<node>:$NODE_PORT/ui"
        exit 0
    fi
    sleep 5
done
call GET "/api/v1/namespaces/$NS/pods?labelSelector=app%3D$NAME"
echo "==> ERROR: hub pod not ready after 5 minutes. Pod status:"
printf '%s' "$BODY" | grep -E '"(phase|reason|message)"' | head -8
exit 1
