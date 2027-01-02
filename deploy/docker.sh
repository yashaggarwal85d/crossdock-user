# shellcheck shell=bash
# docker for the other scripts: . deploy/docker.sh; then `dk ARGS...`, and `dk_with FILE ARGS...` for
# input. Uses sudo where the login may not use docker itself (SUDO_PASSWORD in $SETTINGS).
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
ok()   { echo "  [ok]   $*"; }
fail() { echo "  [FAIL] $*"; exit 1; }

SUDO_PW=$(env_get SUDO_PASSWORD "$SETTINGS")
SUDO=0
command -v docker >/dev/null 2>&1 || fail "docker is not installed on $(hostname). That machine need not have it if another one builds: set BUILD_HOST in .env to one with docker"
if ! docker info >/dev/null 2>&1; then
    printf '%s\n' "$SUDO_PW" | sudo -S -p '' docker info >/dev/null 2>&1 || fail "$(id -un) cannot use docker on $(hostname), neither directly nor with sudo: add it to the group docker, or set SUDO_PASSWORD in .env"
    SUDO=1
fi
dk_with() {
    local input=$1; shift
    if [ "$SUDO" = 1 ]; then { printf '%s\n' "$SUDO_PW"; cat "$input"; } | sudo -S -p '' env DOCKER_BUILDKIT="${DOCKER_BUILDKIT:-}" docker "$@"
    else docker "$@" < "$input"; fi
}
dk() { dk_with /dev/null "$@"; }
has_image() { dk image inspect "$1" >/dev/null 2>&1; }

# The login of the registry is kept in a folder that goes away again.
LOGIN=$(mktemp -d)
trap 'rm -rf "$LOGIN"' EXIT
log_in() {  # log_in IMAGE
    local host=${1%%/*} user password said
    user=$(env_get REGISTRY_USERNAME "$SETTINGS"); password=$(env_get REGISTRY_PASSWORD "$SETTINGS")
    [ -n "$user" ] || return 0
    said=$(dk_with <(printf '%s\n' "$password") --config "$LOGIN" login "$host" -u "$user" --password-stdin 2>&1) \
        && ok "registry login $host as $user" \
        || fail "registry login to $host failed (user '$user', password length ${#password}): $(grep -vi 'credentials are stored\|credential helper\|docs.docker.com\|unencrypted' <<< "$said" | head -3)"
}
# The app itself, without your workflows; the same with -builder has the compiler.
FROM=$(env_get CROSSDOCK_IMAGE "$SETTINGS"); FROM=${FROM:-crossdock-app:latest}
OURS=$(env_get DOCKER_REGISTRY "$SETTINGS")
download() {  # download IMAGE
    is_in_registry "$1" || return 1  # It came from a file, and no registry has it.
    if [ -n "$OURS" ] && [ "${1%%/*}" = "${OURS%%/*}" ] && [ ! -f "$LOGIN/config.json" ]; then log_in "$1"; fi
    dk --config "$LOGIN" pull -q "$1" >/dev/null
}
is_in_registry() { case $1 in */*) return 0 ;; *) return 1 ;; esac; }
# Brings IMAGE here if it comes from a registry, and sets TAG to what it was built as.
get_image() {
    if is_in_registry "$1"; then
        log_in "$1"
        dk --config "$LOGIN" pull -q "$1" >/dev/null && ok "image $1" || fail "cannot get $1: run make build first, or see whether $(hostname) reaches the registry"
    fi
    has_image "$1" || fail "there is no image $1 on $(hostname): run make build first"
    # shellcheck disable=SC2034
    TAG=$(dk image inspect -f '{{index .Config.Labels "crossdock.tag"}}' "$1")
    [ -n "$TAG" ] || fail "$1 was not built by make build"
}
