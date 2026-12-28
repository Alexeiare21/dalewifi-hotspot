#!/bin/sh
set -e
# Con dpkg, «upgrade»; con rpm, el número de versiones que quedan: al actualizar no se quita nada.
case "$1" in upgrade | 1) exit 0 ;; esac
if [ -d /run/systemd/system ]; then
  systemctl disable --now dalewifi.socket || true
  # Detenerlo apaga el hotspot y deshace los cambios de red.
  systemctl stop dalewifi.service || true
fi
