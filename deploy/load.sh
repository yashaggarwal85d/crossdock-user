#!/usr/bin/env bash
# Puts a file with images of the app, which `make image` has brought to this machine, into docker:
#   bash deploy/load.sh is_whole FILE     did all of it arrive? If not it is emptied
#   bash deploy/load.sh load FILE
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1
FILE=../files/$2 SETTINGS=.env
if [ "$1" = is_whole ]; then
    # A compressed file knows whether it is right. An archive can only be read to its end.
    case $FILE in *.gz) gzip -t "$FILE" ;; *) tar -tf "$FILE" >/dev/null ;; esac && [ -s "$FILE" ] && exit 0
    echo "  $2 is broken on $(hostname). Free there: $(df -Ph ../files | awk 'NR==2 {print $4 " on " $6}') (BUILD_DIR in .env says where it goes)"
    : > "$FILE"
    exit 1
fi
. deploy/docker.sh
trap 'rm -rf "$LOGIN" "$FILE" .env' EXIT
SAID=$(dk_with "$FILE" load 2>&1) \
    || fail "docker on $(hostname) does not take $2: $(tail -n 3 <<< "$SAID") ($(df -Ph "$(dk info -f '{{.DockerRootDir}}')" 2>/dev/null | awk 'NR==2 {print $4 " free on " $6}'))"
# Whatever the images in the file are called, here they get the name that the build looks for.
LOADED=$(sed -n 's/^Loaded image: //p' <<< "$SAID")
[ -n "$LOADED" ] || fail "the images in $2 have no name: save them by name, with docker save NAME:TAG"
for name in $LOADED; do
    case $name in *-builder) part=$FROM-builder ;; *) part=$FROM ;; esac
    if [ "$name" != "$part" ]; then dk tag "$name" "$part" && dk rmi "$name" >/dev/null || fail "$name cannot be called $part"; fi
    ok "$(hostname) has $part"
done
