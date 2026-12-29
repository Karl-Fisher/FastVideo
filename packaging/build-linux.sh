#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export VERSION=$(awk -F'"' '/^version = /{print $2; exit}' Cargo.toml)
out="$PWD/dist/v$VERSION"
mkdir -p "$out"
cargo build --release --locked
for kind in deb rpm archlinux; do
    nfpm package --config packaging/nfpm.yaml --packager "$kind" --target "$out/"
done
app=$(mktemp -d)
chmod 755 "$app"
trap 'rm -rf "$app"' EXIT
id=io.github.fastvideo.FastVideo
install -Dm755 target/release/fastvideo "$app/usr/bin/fastvideo"
install -Dm644 assets/fastvideo.svg "$app/$id.svg"
install -Dm644 assets/fastvideo.svg "$app/usr/share/icons/hicolor/scalable/apps/$id.svg"
install -Dm644 "packaging/$id.desktop" "$app/$id.desktop"
ln -s usr/bin/fastvideo "$app/AppRun"
args=()
if [[ -n ${APPIMAGE_RUNTIME:-} ]]; then args+=(--runtime-file "$APPIMAGE_RUNTIME"); fi
ARCH=x86_64 "${APPIMAGETOOL:-appimagetool}" "${args[@]}" "$app" "$out/FastVideo-$VERSION-x86_64.AppImage"
(cd "$out" && sha256sum ./*.deb ./*.rpm ./*.pkg.tar.zst ./*.AppImage >SHA256SUMS)
