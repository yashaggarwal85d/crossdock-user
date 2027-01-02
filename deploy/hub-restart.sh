#!/bin/bash
# (Re)start the hub: `crossdock serve --bind 0.0.0.0:PORT FLAGS...`.
#
# Usage: hub-restart.sh [PORT HUB_FLAGS...]. They are saved to .hub_flags, so that a bare
# `bash deploy/hub-restart.sh` on the server uses them again.
#
# Only the hub is stopped (by its pid file, verified to be a `serve` process) —
# never `pkill crossdock`, which would also hit every run on this host.
# Must run under bash (a non-interactive ksh login shell kills `nohup ... &`).
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1

export RUST_LOG='info,opendal::layers::retry=off,oracle_rs=warn,tokio_postgres=warn'
# Proxy variables are dropped by the hub itself unless .env says USE_PROXY=true.
mkdir -p logs

FLAGS_FILE=".hub_flags"
[ $# -gt 0 ] && printf '%s\n' "$@" > "$FLAGS_FILE"
[ -s "$FLAGS_FILE" ] || { echo "==> ERROR: no hub flags given and no saved $FLAGS_FILE"; exit 1; }
HUB_ARGS=()
while IFS= read -r a; do [ -n "$a" ] && HUB_ARGS+=("$a"); done < "$FLAGS_FILE"
PORT=${HUB_ARGS[0]}
HUB_ARGS=("${HUB_ARGS[@]:1}")

PID_FILE="hub.pid"
if [ -s "$PID_FILE" ]; then
    OLD=$(cat "$PID_FILE")
    if tr '\0' ' ' < "/proc/$OLD/cmdline" 2>/dev/null | grep -q ' serve --bind '; then
        kill "$OLD" && echo "==> stopped hub (pid $OLD)"
        for _ in $(seq 1 20); do kill -0 "$OLD" 2>/dev/null || break; sleep 0.5; done
        kill -9 "$OLD" 2>/dev/null || true
    fi
    rm -f "$PID_FILE"
fi

LOG_FILE="logs/hub-$(date +%Y%m%d-%H%M%S).log"
echo "==> crossdock serve --bind 0.0.0.0:${PORT} ${HUB_ARGS[*]}"
nohup ./target/release/crossdock serve --bind "0.0.0.0:${PORT}" "${HUB_ARGS[@]}" > "$LOG_FILE" 2>&1 < /dev/null &
HUB_PID=$!
echo "$HUB_PID" > "$PID_FILE"

is_healthy() {  # Without curl, which a server need not have.
    (exec 3<> "/dev/tcp/127.0.0.1/$PORT" && printf 'GET /hub/health HTTP/1.0\r\n\r\n' >&3 && timeout 5 head -n 1 <&3 | grep -q ' 200 ') 2>/dev/null
}
for _ in $(seq 1 90); do
    if is_healthy; then
        echo "==> hub up on :${PORT} (pid $HUB_PID, log $LOG_FILE)"
        exit 0
    fi
    if ! kill -0 "$HUB_PID" 2>/dev/null; then
        echo "==> ERROR: hub exited during startup"; tail -30 "$LOG_FILE"; exit 1
    fi
    sleep 2
done
echo "==> ERROR: hub did not answer /hub/health on :${PORT}"; tail -30 "$LOG_FILE"; exit 1
