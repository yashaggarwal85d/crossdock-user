#!/bin/sh
# Ask in the terminal for the settings make needs and .env does not have, and add them to
# .env. What the app itself needs is asked, and tried, on its setup page.
#   sh deploy/setup.sh NAME...
cd "$(dirname "$0")/.." || exit 1
. deploy/env.sh
# make asks before it has read a new or changed .env, so what is in there is left out here.
for name in "$@"; do
    shift
    [ -n "$(env_get "$name")" ] || set -- "$@" "$name"
done
[ $# -gt 0 ] || exit 0
[ -t 0 ] || { echo "ERROR: not set in .env: $*"; exit 1; }
[ -f .env ] || echo "There is no .env file yet. Have one from another machine? Stop (Ctrl-C) and copy it here."
umask 077
trap 'stty echo 2>/dev/null; echo; exit 1' INT TERM
save() {  # Takes out an empty line for it, then adds the answer.
    { [ -f .env ] && grep -v "^$1=" .env; printf '%s=%s\n' "$1" "$2"; } > .env.asked; mv .env.asked .env
}
for name in "$@"; do
    # The comment above the setting in .env.example explains it.
    about=$(awk -v n="$name" '/^# /{c=c substr($0,2); next} $0 ~ "^#?" n "="{print c; exit} {if ($0 !~ /^#[A-Z]/) c=""}' .env.example)
    example=$(sed -n "s/^#*$name=\(..*\)/ (like \1)/p" .env.example | head -1)
    while :; do
        printf '%s%s: ' "$name" "$example"
        case $name in *PASSWORD | *TOKEN) stty -echo; IFS= read -r value; stty echo; echo ;; *) IFS= read -r value ;; esac
        [ -n "$value" ] && break
        echo "  needed.${about}"
    done
    case $value in *\'*) value="\"$value\"" ;; *) value="'$value'" ;; esac
    save "$name" "$value"
    # The server need not have docker, but then another machine has to build.
    if [ "$name" = HOST ] && [ "$value" != "'localhost'" ] && [ -z "$(env_get BUILD_HOST)$(env_get K8S_API_SERVER)" ]; then
        printf 'BUILD_HOST, the machine with docker that builds (Enter if HOST has docker itself): '
        IFS= read -r value
        [ -z "$value" ] || save BUILD_HOST "'$value'"
    fi
done
echo "Saved to .env."
