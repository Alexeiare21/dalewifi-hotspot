#!/bin/sh
# Compila DaleWifi Hotspot para Linux y deja en dist/linux el .deb, el .rpm y el .tar.gz.
# En Ubuntu o Debian hacen falta: build-essential pkg-config libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev rpm
set -e
cd "$(dirname "$0")/../.."
# Sin las rutas de quien compila dentro del programa.
export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-stable}"
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=~"
out="${CARGO_TARGET_DIR:-target}/release"
version=$(sed -n 's/.*"version": "\(.*\)".*/\1/p' app/tauri.conf.json)

cargo test -p hotspot-core --lib
cargo build --release -p dalewifi-service
mkdir -p target/linux dist/linux
install -m755 "$out/dalewifi-service" target/linux/dalewifi-service
if command -v cargo-tauri >/dev/null; then tauri="cargo tauri"; else tauri="npx --yes @tauri-apps/cli@2.13.1"; fi
$tauri build --features release-app

cp "$out"/bundle/deb/*.deb "$out"/bundle/rpm/*.rpm dist/linux/
name="dalewifi-hotspot-$version-linux-x86_64"
tmp=$(mktemp -d)
mkdir "$tmp/$name"
install -m644 packaging/linux/* LICENSE "$tmp/$name/"
install -m644 app/icons/icon.png "$tmp/$name/dalewifi-hotspot.png"
install -m755 packaging/linux/instalar.sh target/linux/dalewifi-service "$out/dalewifi-hotspot" "$tmp/$name/"
rm "$tmp/$name/compilar.sh"
tar -C "$tmp" --owner=0 --group=0 -czf "dist/linux/$name.tar.gz" "$name"
rm -r "$tmp"
(cd dist/linux && sha256sum ./*.deb ./*.rpm ./*.tar.gz > SHA256SUMS.txt)
ls -lh dist/linux
