#!/bin/sh
# Probe only the dynamic loader and --version. Never retry a user operation.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
export LD_LIBRARY_PATH="$root/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
if [ -z "${AGENTVILLE_2D+x}" ] && "$root/agentville-3d" --version >/dev/null 2>&1; then
    exec "$root/agentville-3d" "$@"
fi
exec "$root/agentville-2d" "$@"
