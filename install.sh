#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo build --locked --release
data="${XDG_DATA_HOME:-$HOME/.local/share}"
bin="$HOME/.local/bin/fastvideo"
icon="$data/icons/hicolor/scalable/apps/io.github.fastvideo.FastVideo.svg"
desktop="$data/applications/io.github.fastvideo.FastVideo.desktop"
install -Dm755 target/release/fastvideo "$bin.new"
mv "$bin.new" "$bin"
install -Dm644 assets/fastvideo.svg "$icon"
mkdir -p "$(dirname "$desktop")"
cat > "$desktop" <<END
[Desktop Entry]
Type=Application
Name=FastVideo
GenericName=Screen Recorder
GenericName[ru]=Запись экрана
Comment=Lightweight screen recording with low memory use and instant replay
Comment[ru]=Запись экрана и мгновенные повторы с низким расходом ОЗУ и небольшой нагрузкой на ПК
Icon=io.github.fastvideo.FastVideo
Exec="$bin"
Categories=AudioVideo;Recorder;Video;
Keywords=screen;video;record;replay;
Keywords[ru]=экран;видео;запись;повтор;
Terminal=false
StartupNotify=true
END
printf '%s\n' "$bin"
