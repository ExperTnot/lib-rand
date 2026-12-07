#!/bin/sh
# Starts as root only to fix /config ownership, then drops to PUID:PGID.
set -e
PUID="${PUID:-568}"
PGID="${PGID:-568}"
CONFIG="${LIBRAND_CONFIG:-/config}"

if [ "$(id -u)" = "0" ]; then
    mkdir -p "$CONFIG"
    if [ "$(stat -c %u "$CONFIG")" != "$PUID" ] || [ "$(stat -c %g "$CONFIG")" != "$PGID" ]; then
        echo "lib-rand: giving $CONFIG to $PUID:$PGID"
        chown -R "$PUID:$PGID" "$CONFIG" || echo "lib-rand: warning: could not chown $CONFIG"
    fi
    exec setpriv --reuid="$PUID" --regid="$PGID" --clear-groups \
        env HOME=/tmp python -m librand.web "$@"
fi
exec python -m librand.web "$@"
