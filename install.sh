#!/data/data/com.termux/files/usr/bin/bash
cd "$(dirname "$0")" || exit 1
pkg install -y rust ffmpeg mpv termux-api
cargo build --release || exit 1
install -m755 target/release/rscam "$PREFIX/bin/rscam"
F=$(find ~/.termux ~/.local/share/fonts "$PREFIX/share/fonts" -iname '*nerd*.ttf' 2>/dev/null | head -1)
cp "${F:-$HOME/.termux/font.ttf}" "$PREFIX/share/rscam.ttf" || echo "instale uma Nerd Font para os icones"
install -Dm644 rscam.png "$HOME/.local/share/icons/hicolor/128x128/apps/rscam.png"
install -Dm644 rscam.desktop "$HOME/.local/share/applications/rscam.desktop"
sed -i "s|^Icon=.*|Icon=$HOME/.local/share/icons/hicolor/128x128/apps/rscam.png|" "$HOME/.local/share/applications/rscam.desktop"
