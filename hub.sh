#!/usr/bin/env bash
# Asks the dashboard for something, or has it do something, from a terminal. CLAUDE.md and
# docs/api.md say what there is.
#   bash hub.sh runs                                  look at something (GET)
#   bash hub.sh POST ready load.json                  send a file (JSON)
#   echo '{"by": "Ann"}' | bash hub.sh POST plan/Every%20night/start -
#   bash hub.sh PUT plan/Every%20night --plan night.yaml by=Ann     save a load plan from its YAML
#   bash hub.sh DELETE plan/Every%20night?by=Ann
# It prints the answer. If the dashboard refuses, its reason is printed and the exit code is 1.
# Address and login come from .env beside it (HOST, HUB_PORT, HUB_USERNAME, HUB_PASSWORD), or from
# the environment, which wins: HUB_URL, HUB_USERNAME, HUB_PASSWORD, HUB_API_TOKEN.
set -uo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
. "$here/deploy/env.sh"
stop() { echo "ERROR: $*" >&2; exit 2; }
setting() { local given=${!1:-}; printf '%s' "${given:-$(env_get "$1" "$here/.env")}"; }

# A password in .env may name the place where it is kept. Only what can be read here is.
secret() {
    local value; value=$(setting "$1")
    case $value in
        env:*) value=${value#env:}; [ -n "${!value:-}" ] || stop "$1 is kept in the variable $value, which is not set here. Set it, or HUB_API_TOKEN"; value=${!value} ;;
        file:*) [ -r "${value#file:}" ] || stop "$1 is kept in the file ${value#file:}, which is not on this computer. Set $1 or HUB_API_TOKEN in the environment"; value=$(cat "${value#file:}") ;;
        vault:* | cyberark:* | aws-sm:* | gcp-sm:* | azure-kv:*) stop "$1 is kept in a vault. Set $1 or HUB_API_TOKEN in the environment" ;;
    esac
    printf '%s' "$value"
}
# As a text in JSON.
quoted() { awk 'BEGIN { printf "\"" } { gsub(/\\/, "\\\\"); gsub(/"/, "\\\""); gsub(/\t/, "\\t"); sub(/\r$/, ""); printf "%s%s", (NR > 1 ? "\\n" : ""), $0 } END { printf "\"" }'; }

case ${1:-} in
    GET | POST | PUT | DELETE) method=$1; shift ;;
    "" | -h | --help) sed -n '2,/^set /{/^set /d;s/^# \{0,1\}//p;}' "$0"; exit 0 ;;
    *) method=GET ;;
esac
path=${1:-}; path=${path#/}; path=${path#hub/}
[ -n "$path" ] || stop "say what to ask for, such as: bash hub.sh runs"
shift

url=${HUB_URL:-}
if [ -z "$url" ]; then
    host=$(env_get HOST "$here/.env") port=$(setting HUB_PORT)
    if [ -n "$(env_get K8S_API_SERVER "$here/.env")" ]; then stop "the dashboard runs in Kubernetes: set HUB_URL to its address, such as http://node.example.com:30090"; fi
    url="http://${host:-localhost}:${port:-9096}"
fi
url=${url%/}; url=${url%/ui}

work=$(mktemp -d) || exit 2
trap 'rm -rf "$work"' EXIT
send=()
case ${1:-} in
    "") [ "$method" = GET ] || [ "$method" = DELETE ] || { echo '{}' > "$work/body"; send=(--data-binary "@$work/body"); } ;;
    --plan)
        [ -r "${2:-}" ] || stop "there is no file ${2:-}"
        { printf '{"text": '; quoted < "$2"
          for more in "${@:3}"; do
              case $more in
                  version=*) printf ', "version": %s' "${more#*=}" ;;
                  *=*) printf ', "%s": ' "${more%%=*}"; printf '%s\n' "${more#*=}" | quoted ;;
                  *) stop "$more is not NAME=VALUE" ;;
              esac
          done
          printf '}'; } > "$work/body"
        send=(--data-binary "@$work/body") ;;
    -) cat > "$work/body"; send=(--data-binary "@$work/body") ;;
    *) [ -r "$1" ] || stop "there is no file $1"; cat "$1" > "$work/body"; send=(--data-binary "@$work/body") ;;
esac

# The login goes to curl through its input, so that no list of processes shows it.
token=$(setting HUB_API_TOKEN)
case $token in env:* | file:* | vault:* | cyberark:* | aws-sm:* | gcp-sm:* | azure-kv:*) token=$(secret HUB_API_TOKEN) || exit 2 ;; esac
escaped() { printf '%s' "$1" | sed 's/[\\"]/\\&/g'; }
if [ -n "$token" ]; then
    login="header = \"x-hub-token: $(escaped "$token")\""
else
    user=$(setting HUB_USERNAME); password=$(secret HUB_PASSWORD) || exit 2
    login="user = \"$(escaped "${user:-rustuseradmin}"):$(escaped "${password:-rustuseradmin}")\""
fi
status=$(curl -sS --noproxy "${url#*://}" -m "${HUB_TIMEOUT:-660}" -K - -X "$method" -H 'content-type: application/json' ${send[@]+"${send[@]}"} \
    -o "$work/answer" -w '%{http_code}' "$url/hub/$path" <<< "$login") || stop "no answer from $url"
cat "$work/answer" 2>/dev/null; echo
case $status in
    2*) ;;
    *) echo "ERROR: $method $path was refused ($status)" >&2; exit 1 ;;
esac
