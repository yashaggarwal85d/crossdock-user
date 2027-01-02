#!/usr/bin/env bash
# Builds the workflows of this folder into the app, on this machine. Nothing is fetched if the
# app is here already. Run by `make build`:  bash deploy/build.sh TARGET_IMAGE
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1

IMAGE=$1 TAG=$(date +%Y%m%d-%H%M%S) SETTINGS=.env
echo "==> Preflight on $(hostname)"
. deploy/docker.sh
if is_in_registry "$IMAGE"; then log_in "$IMAGE"; fi
rm -f .env  # It holds passwords and has been read.
has_image "$FROM-builder" && NEEDED=3 || NEEDED=8
AVAIL_GB=$(df -Pk "$(dk info -f '{{.DockerRootDir}}' 2>/dev/null)" 2>/dev/null | awk 'NR==2 {print int($4/1048576)}')
[ "${AVAIL_GB:-$NEEDED}" -ge "$NEEDED" ] && ok "room on the disk of docker" || fail "only ${AVAIL_GB} GB free on the disk of docker (need about $NEEDED)"

# The app itself, and what workflows are built with.
for part in "$FROM" "$FROM-builder"; do
    if has_image "$part"; then
        ok "$part of $(dk image inspect -f '{{.Created}}' "$part" | cut -dT -f1) is here"
    elif download "$part"; then
        ok "$part fetched"
    else
        fail "$part is not on $(hostname). Bring it there with: make image, which takes the files crossdock.tar.gz and crossdock-builder.tar.gz from the folder of the Makefile"
    fi
done

mkdir -p workflows dbt
chmod -R a+rX workflows dbt
echo "==> Building $IMAGE:$TAG with $(find workflows -mindepth 1 -maxdepth 1 ! -name examples | wc -l) of your workflows"
# Both ways to build do; the newer one is a part of docker that can be missing.
dk buildx version >/dev/null 2>&1 && DOCKER_BUILDKIT=1 || DOCKER_BUILDKIT=0
export DOCKER_BUILDKIT BUILDX_NO_DEFAULT_ATTESTATIONS=1
dk build --network none -f deploy/Dockerfile --build-arg "IMAGE=$FROM" --label "crossdock.tag=$TAG" -t "$IMAGE:$TAG" -t "$IMAGE:latest" . 2>&1 | tail -n 60
[ "${PIPESTATUS[0]}" = 0 ] || { echo "==> ERROR: the build failed, see above"; exit 1; }

# The five newest stay for a deployment of one of before (IMAGE_TAG).
dk image ls "$IMAGE" --format '{{.Tag}}' | grep -E '^[0-9]{8}-[0-9]{6}$' | sort -r | tail -n +6 | while read -r old; do dk rmi "$IMAGE:$old" >/dev/null 2>&1; done

if is_in_registry "$IMAGE"; then
    for tag in "$TAG" latest; do
        dk --config "$LOGIN" push -q "$IMAGE:$tag" >/dev/null || { echo "==> ERROR: push of $IMAGE:$tag failed (push rights?)"; exit 1; }
    done
    ok "pushed to the registry"
fi
echo "==> Built $IMAGE:$TAG. Next: make deploy"
