#!/bin/sh
# Reyminal.app paketini kurar: bundle.sh <ikili> <sürüm> <çıktı klasörü>
# İmza: geçici (ad-hoc). Apple onaylı değil; ilk açılışta sağ tık → Aç gerekir.
set -e
bin="$1"; version="$2"; out="$3"
app="$out/Reyminal.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/reyminal"
sed "s/@VERSION@/$version/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"

# Simge: 256 px PNG'den .icns
iconset=$(mktemp -d)/reyminal.iconset
mkdir -p "$iconset"
for s in 16 32 128 256; do
    sips -z $s $s assets/icon.png --out "$iconset/icon_${s}x${s}.png" >/dev/null
    d=$((s * 2))
    if [ $d -le 256 ]; then
        sips -z $d $d assets/icon.png --out "$iconset/icon_${s}x${s}@2x.png" >/dev/null
    fi
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/reyminal.icns"

codesign --force --deep --sign - "$app"
