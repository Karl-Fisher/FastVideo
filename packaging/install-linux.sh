#!/usr/bin/env bash
set -euo pipefail

version=1.0.0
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
cd "$(dirname "$0")"
if [[ ! -f $pkg || ! -f SHA256SUMS ]]; then
    echo "Extract FastVideo-1.0.0-Linux-x86_64.tar.gz and run its install-linux.sh." >&2
    exit 1
fi
awk -v path="./$pkg" '$2 == path {print}' SHA256SUMS | sha256sum --check --strict -
sudo "${install[@]}" "./$pkg"
