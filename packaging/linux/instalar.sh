#!/bin/sh
# Instala DaleWifi Hotspot en distribuciones sin paquete .deb ni .rpm, como Arch.
# Uso: sudo ./instalar.sh        para quitarlo: sudo ./instalar.sh --quitar
set -e
cd "$(dirname "$0")"
[ "$(id -u)" = 0 ] || { echo "Ejecútalo con sudo." >&2; exit 1; }

files() {
  cat <<'L'
755 dalewifi-hotspot /usr/bin/dalewifi-hotspot
755 dalewifi-service /usr/lib/dalewifi/dalewifi-service
644 dalewifi.socket /usr/lib/systemd/system/dalewifi.socket
644 dalewifi.service /usr/lib/systemd/system/dalewifi.service
644 io.github.alexeiare21.dalewifi.policy /usr/share/polkit-1/actions/io.github.alexeiare21.dalewifi.policy
644 networkmanager.conf /usr/lib/NetworkManager/conf.d/90-dalewifi.conf
644 dalewifi-hotspot.desktop /usr/share/applications/dalewifi-hotspot.desktop
644 dalewifi-hotspot.png /usr/share/icons/hicolor/256x256/apps/dalewifi-hotspot.png
L
}

if [ "$1" = "--quitar" ]; then
  sh ./prerm.sh remove
  files | while read -r _ _ to; do rm -f "$to"; done
  rmdir /usr/lib/dalewifi 2>/dev/null || true
  sh ./postrm.sh remove
  echo "Quitado. Los ajustes siguen en /var/lib/dalewifi."
  exit 0
fi

missing=
for c in hostapd nft tc iw ip pkcheck systemctl; do command -v "$c" >/dev/null || missing="$missing $c"; done
if [ -n "$missing" ]; then
  echo "Faltan estos programas:$missing" >&2
  echo "En Arch: pacman -S hostapd nftables iproute2 iw polkit webkit2gtk-4.1 libayatana-appindicator" >&2
  exit 1
fi
files | while read -r mode from to; do install -Dm"$mode" "$from" "$to"; done
sh ./postinst.sh
echo "Listo. Abre «DaleWifi Hotspot» desde el menú de aplicaciones."
