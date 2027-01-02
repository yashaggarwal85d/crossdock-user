#!/bin/sh
# Read a .env file without running it as a script, so a value may hold anything.
#   . deploy/env.sh; env_get NAME [FILE]     print one setting (empty when unset)
#   sh deploy/env.sh app [FILE]              print the file without the settings
#                                                  only `make` needs (build host, registry
#                                                  and cluster logins)
env_get() {
    [ -f "${2:-.env}" ] || return 0
    sed -n -e 's/\r$//' -e "s/^$1=//p" "${2:-.env}" | tail -1 | sed -e "s/^'\(.*\)'\$/\1/" -e 's/^"\(.*\)"$/\1/'
}
case "${0##*/}:${1:-}" in
    env.sh:app)
        sed -e 's/\r$//' "${2:-.env}" | grep -vE '^(K8S_API_SERVER|K8S_TOKEN|K8S_CA_FILE|K8S_TLS_VERIFY|SUDO_PASSWORD|REGISTRY_USERNAME|REGISTRY_PASSWORD|BUILD_[A-Z]+|SSH_KEY|HOST|DASHBOARD)=' || true ;;
esac
