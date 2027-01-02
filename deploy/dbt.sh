#!/usr/bin/env bash
# dbt for the app on a server: it came out of the image together with its Python and all libraries, so
# nothing has to be installed. The app runs this in place of dbt (DBT_COMMAND).
HERE=$(cd "$(dirname "$0")/.." && pwd)
DBT=$HERE/releases/${RELEASE:-$(cat "$HERE/releases/CURRENT")}/dbt
[ -x "$DBT/python" ] || { echo "there is no dbt in $DBT: make deploy brings it" >&2; exit 2; }
START=("$DBT/libraries/ld-linux-x86-64.so.2" --library-path "$DBT/libraries" "$DBT/python")
export PYTHONHOME=$DBT PYTHONPATH=$DBT/packages PYTHONDONTWRITEBYTECODE=1
# dbt itself starts Python once more: with this file, as is said below.
[ -z "${DBT_SH_IS_PYTHON:-}" ] || exec "${START[@]}" "$@"
# The app builds one after the other in this folder. One that is still there has lost its app.
if [ "$*" != --version ]; then
    OLD=$(cat "$HERE/dbt.pid" 2>/dev/null)
    if [ -n "$OLD" ] && tr '\0' ' ' < "/proc/$OLD/cmdline" 2>/dev/null | grep -qF "$HERE/releases/"; then kill -9 "$OLD"; fi
    echo $$ > "$HERE/dbt.pid"
fi
# It runs with its own libraries, whatever Linux this is.
SELF=$HERE/deploy/dbt.sh exec "${START[@]}" -c 'import os, sys
sys.executable, os.environ["DBT_SH_IS_PYTHON"] = os.environ.pop("SELF"), "1"
from dbt.cli.main import cli
sys.argv[0] = "dbt"
sys.exit(cli())' "$@"
