#!/usr/bin/env bash
# Deploys IMAGE to Kubernetes from this machine, with the tools that are in the image.
# Run by `make deploy`:  bash deploy/k8s.sh IMAGE
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1
SETTINGS=.env
. deploy/docker.sh
trap 'rm -rf "$LOGIN" .env company.tar' EXIT
get_image "$1"
shopt -s nullglob
tar -cf company.tar deploy .env [c]a.pem [k]8s-ca.pem
# The files go in through stdin, so that nobody has to be allowed to read a folder of this machine.
dk_with company.tar run --rm -i --network host --user 0 -w /tmp --entrypoint bash "$1" \
    -c 'mkdir company && cd company && tar -xf - && exec bash deploy/k8s-deploy.sh "$1"' - "${1%:*}:$TAG"
