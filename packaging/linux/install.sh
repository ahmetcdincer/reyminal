#!/bin/sh
# Reyminal'i kullanıcı klasörüne kurar (sudo gerekmez):
#   ~/.local/bin/reyminal, uygulama menüsü girişi ve simge.
# Kaldırmak için: ./install.sh --uninstall
set -e
here=$(cd "$(dirname "$0")" && pwd)
bin="$HOME/.local/bin"
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
icons="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/256x256/apps"

if [ "$1" = "--uninstall" ]; then
    rm -f "$bin/reyminal" "$apps/reyminal.desktop" "$icons/reyminal.png"
    echo "Reyminal kaldırıldı."
    exit 0
fi

mkdir -p "$bin" "$apps" "$icons"
install -m 755 "$here/reyminal" "$bin/reyminal"
install -m 644 "$here/reyminal.png" "$icons/reyminal.png"
sed "s|^Exec=reyminal|Exec=$bin/reyminal|" "$here/reyminal.desktop" > "$apps/reyminal.desktop"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$apps" >/dev/null 2>&1 || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q "${icons%/256x256/apps}" >/dev/null 2>&1 || true
echo "Reyminal kuruldu: $bin/reyminal (uygulama menüsünde de var)."
