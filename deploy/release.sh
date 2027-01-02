#!/usr/bin/env bash
# Prints what a server needs of the image, as an archive: the program, and dbt with the Python and
# the libraries it runs with. So a server needs no docker. Run on the machine that has built, by
# `make deploy`:  bash deploy/release.sh IMAGE
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1
exec 3>&1 1>&2
SETTINGS=.env
. deploy/docker.sh
get_image "$1"
dk run --rm --network none --entrypoint bash "$1" -c '
    set -euo pipefail
    python=$(readlink -f /opt/dbt-env/bin/python3) && version=${python##*/}
    packages=/opt/dbt-env/lib/$version/site-packages
    # The libraries of the system that any part of it uses, and what starts a program with them.
    mapfile -t libraries < <(find "$python" "/usr/lib/$version/lib-dynload" "$packages" -type f \( -name "*.so*" -o -name "$version" \) \
        -exec ldd {} + 2>/dev/null | grep -oE "^\s.*(/lib[^ ]*)" | grep -oE "/lib[^ ]*$" | sort -u)
    echo "$1" > /tmp/TAG
    exec tar -czhf - --owner=0 --group=0 -P --transform "s,^/usr/local/bin/,," --transform "s,^/tmp/TAG,TAG," \
        --transform "s,^$packages,dbt/packages,;s,^/usr/lib/$version,dbt/lib/$version,;s,^$python,dbt/python,;s,^/lib.*/,dbt/libraries/," \
        /usr/local/bin/crossdock /tmp/TAG "$packages" "/usr/lib/$version" "$python" "${libraries[@]}"
' release "$TAG" >&3 || { echo "==> ERROR: the release could not be taken out of $1"; exit 1; }
