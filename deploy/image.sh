#!/usr/bin/env bash
# Gets the app from the registry in CROSSDOCK_IMAGE to this machine. Run by `make image`:  bash deploy/image.sh
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1
SETTINGS=.env
. deploy/docker.sh
trap 'rm -rf "$LOGIN" .env' EXIT
for part in "$FROM" "$FROM-builder"; do
    download "$part" && ok "$part is on $(hostname)" || fail "$(hostname) does not get $part"
done
