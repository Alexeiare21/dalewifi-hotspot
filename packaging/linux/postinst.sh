#!/bin/sh
set -e
if [ -d /run/systemd/system ]; then
  systemctl daemon-reload || true
  systemctl enable --now dalewifi.socket || true
  # Al actualizar, la versión nueva sustituye a la que esté en marcha.
  systemctl try-restart dalewifi.service || true
  systemctl try-reload-or-restart NetworkManager.service || true
else
  systemctl enable dalewifi.socket >/dev/null 2>&1 || true
fi
