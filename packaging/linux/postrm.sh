#!/bin/sh
set -e
[ -d /run/systemd/system ] && systemctl daemon-reload || true
# «purge» de dpkg: también los ajustes.
if [ "$1" = purge ]; then rm -rf /var/lib/dalewifi; fi
