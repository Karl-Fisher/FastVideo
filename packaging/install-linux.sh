#!/usr/bin/env bash
set -euo pipefail

repo=Karl-Fisher/FastVideo
version=0.4.3
if [[ $(uname -m) != x86_64 || ! -r /etc/os-release ]]; then
    echo "FastVideo packages require Linux x86_64." >&2
    exit 1
fi
. /etc/os-release
case "$ID" in
    arch|cachyos|endeavouros)
        pkg="fastvideo-$version-1-x86_64.pkg.tar.zst"
        install=(pacman -U) ;;
    debian|ubuntu|linuxmint)
        pkg="fastvideo_${version}-1_amd64.deb"
        install=(apt install) ;;
    fedora)
        pkg="fastvideo-$version-1.x86_64.rpm"
        install=(dnf install) ;;
    *)
        echo "No package for ${PRETTY_NAME:-$ID}. Try the AppImage." >&2
        exit 1 ;;
esac
if [[ ${1:-} == --dry-run ]]; then echo "${install[*]} ./$pkg"; exit 0; fi
if (( EUID == 0 )); then echo 'Run as your regular user. Only installation needs sudo.' >&2; exit 1; fi
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
gh release download "v$version" --repo "$repo" -p "$pkg" -p SHA256SUMS
awk -v path="./$pkg" '$2 == path {print}' SHA256SUMS | sha256sum --check --strict -
sudo "${install[@]}" "./$pkg"
