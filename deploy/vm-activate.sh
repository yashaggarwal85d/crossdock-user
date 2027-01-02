#!/usr/bin/env bash
# Install the release that make has sent as the active one and restart the hub. The server needs no
# docker: the program runs on the server itself, so that loads outlive a deployment, and dbt comes
# with everything it needs (deploy/release.sh).
#
# Invoked by `make deploy`:  bash incoming/deploy/vm-activate.sh PORT [HUB_FLAGS...]
#                          or   bash deploy/vm-activate.sh --rollback TAG PORT [HUB_FLAGS...]
# TAG `previous` is the release that was active before this one.
# A rollback starts the hub with the flags of the last deployment, so that it shows the same machines.
# PORT "-" installs the program without restarting a hub.
#
# `incoming/` has what make sent: release/, deploy/, dbt/, .env and ca.pem.
# Layout under the deploy dir:  releases/<tag>/crossdock, .../dbt  and
# target/release/crossdock -> ../../releases/<tag>/crossdock  (what the hub
# launches). Running runs keep their old inode; only the hub is restarted.
set -uo pipefail

MODE=deploy
if [ "$1" = "--rollback" ]; then MODE=rollback; TAG=$2; shift 2; fi
PORT=$1; shift
HERE=$(cd "$(dirname "$0")" && pwd)
FLAGS=releases/HUB_FLAGS
ok() { echo "  [ok]   $*"; }

if [ "$MODE" = rollback ]; then
    cd "$HERE/.." || exit 1
    if [ "$TAG" = previous ]; then
        TAG=$(cat releases/PREVIOUS 2>/dev/null) || { echo "==> ERROR: there is no release before this one"; exit 1; }
    fi
    if [ -s "$FLAGS" ]; then mapfile -t KNOWN < "$FLAGS"; set -- "${KNOWN[@]}"; fi
    SETTINGS=.env
else
    cd "$HERE/../.." || exit 1
    SETTINGS=incoming/.env
    trap 'rm -rf .env.new incoming' EXIT
    TAG=$(cat incoming/release/TAG 2>/dev/null) || { echo "==> ERROR: the release did not arrive on $(hostname), see above"; exit 1; }
    # One that is here already stays as it is: loads may run it, and start more processes from it.
    if [ ! -x "releases/$TAG/crossdock" ] || [ ! -d "releases/$TAG/dbt" ]; then
        mkdir -p releases && rm -rf "releases/$TAG" && mv incoming/release "releases/$TAG" || exit 1
    fi

    # The settings replace .env together with the release, or are thrown away if this fails.
    if [ -f incoming/.env ]; then
        umask 077
        sh incoming/deploy/env.sh app incoming/.env | grep -v '^CA_CERT_FILE=' > .env.new
        [ ! -f incoming/ca.pem ] || echo "CA_CERT_FILE=$PWD/ca.pem" >> .env.new
        # dbt comes with the release.
        grep -q '^DBT_COMMAND=' .env.new || echo "DBT_COMMAND=$PWD/deploy/dbt.sh" >> .env.new
        SETTINGS=.env.new
        # Settings answered on the dashboard's setup page stay when the sent file has none of its own.
        if [ -f .env ] && ! grep -qE '^(STATE_DB|CONNECTION_STORE)=' .env.new; then
            grep -E '^[A-Za-z_][A-Za-z0-9_]*=' .env | while IFS= read -r line; do
                grep -q "^${line%%=*}=" .env.new || printf '%s\n' "$line" >> .env.new
            done
        fi
    fi
    # Scripts and dbt models are the same for every release.
    chmod -R u+rwX,go-w incoming
    for part in deploy dbt; do
        [ -d "incoming/$part" ] || continue
        rm -rf "$part.old"; [ ! -d "$part" ] || mv "$part" "$part.old"
        mv "incoming/$part" "$part" && rm -rf "$part.old"
    done
    chmod 755 deploy/*.sh
    [ ! -f incoming/ca.pem ] || mv incoming/ca.pem ca.pem
fi

[ -x "releases/$TAG/crossdock" ] || { echo "==> ERROR: releases/$TAG/crossdock does not exist"; exit 1; }
# Sanity: it must be a Linux executable that starts.
if ! "releases/$TAG/crossdock" --version >/dev/null 2>&1; then
    echo "==> ERROR: the program does not run on this host (--version failed)"; exit 1
fi
ok "binary runs: $(releases/$TAG/crossdock --version 2>&1 | head -1)"

# Deploy gate: every dependency is tried: connection stores, the state database and its
# tables (created if missing), every stored connection, disk space, the port, the other
# machines. Any failure stops the deploy BEFORE the
# release is switched or the hub restarted, so the running version is untouched.
# The new binary runs it, so it is the version that will actually start.
echo "==> preflight on $(hostname)"
[ -f "$SETTINGS" ] && export ENV_FILE="$SETTINGS"
export RELEASE="$TAG"  # for dbt.sh
CHECK=(infradb preflight)
[ "$PORT" = "-" ] || CHECK=(serve --bind "0.0.0.0:$PORT" "$@" --check)
if ! "releases/$TAG/crossdock" "${CHECK[@]}"; then
    echo "==> ERROR: preflight failed on $(hostname); nothing was activated"
    exit 1
fi
unset ENV_FILE RELEASE
if [ -f .env.new ]; then
    [ -f .env ] && cp -p .env .env.previous
    mv .env.new .env && ok "settings updated (the old ones are in .env.previous)"
fi

mkdir -p target/release
BEFORE=$(cat releases/CURRENT 2>/dev/null)
# Keep a pre-image regular binary as a release so it can be rolled back to.
if [ -f target/release/crossdock ] && [ ! -L target/release/crossdock ]; then
    mkdir -p releases/pre-image && mv target/release/crossdock releases/pre-image/crossdock
fi
ln -sfn "../../releases/$TAG/crossdock" target/release/crossdock.new \
    && mv -Tf target/release/crossdock.new target/release/crossdock \
    && echo "$TAG" > releases/CURRENT && ok "active release: $TAG" \
    || { echo "==> ERROR: could not switch the active release"; exit 1; }
[ -z "$BEFORE" ] || [ "$BEFORE" = "$TAG" ] || echo "$BEFORE" > releases/PREVIOUS

# Keep the five newest releases, the active one and the one before, and never delete one a live process still
# runs: a coordinator spawns its nodes from its own executable's path (`current_exe`), so
# deleting it fails every later spawn.
in_use=$(readlink /proc/[0-9]*/exe 2>/dev/null | grep -o "$(pwd)/releases/[^/]*/" | sort -u)
ls -1dt releases/*/ 2>/dev/null | tail -n +6 | while read -r d; do
    case "$(basename "$d")" in "$TAG" | "$(cat releases/PREVIOUS 2>/dev/null)") continue ;; esac
    case "$in_use" in *"$(pwd)/${d%/}/"*) echo "    kept $d (still running)"; continue ;; esac
    rm -rf "$d"
done

if [ "$PORT" = "-" ]; then
    echo "==> binary installed; hub not restarted on this host"
    exit 0
fi
printf '%s\n' "$@" > "$FLAGS"
bash deploy/hub-restart.sh "$PORT" "$@"
