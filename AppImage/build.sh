#!/usr/bin/env bash
set -euo pipefail

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
source_root=$(CDPATH= cd -- "$here/../Arch/aether-arch-x86_64" && pwd -P)
version=$(tr -d ' \r\n' < "$source_root/VERSION")
case "$version" in ''|*[!0-9.]*|.*|*.) echo "Invalid VERSION: $version" >&2; exit 1 ;; esac
if [[ $(uname -m) != x86_64 ]]; then
    echo "AppImage target is currently x86_64." >&2
    exit 1
fi
for command in curl tar install file pkg-config python3; do
    command -v "$command" >/dev/null 2>&1 || { echo "Missing command: $command" >&2; exit 1; }
done

# Build the app from the same source used by the Arch installer.
PATH="$HOME/.cargo/bin:/usr/bin:/bin" "$source_root/bin/build"

work=$(mktemp -d "${TMPDIR:-/tmp}/aether-appimage.XXXXXX")
trap 'rm -rf -- "$work"' EXIT
appdir="$work/AppDir"
tools="${AETHER_APPIMAGE_TOOLS_DIR:-${TMPDIR:-/tmp}/aether-appimage-tools}"
mkdir -p "$tools" "$appdir/usr/bin" "$appdir/usr/share/aether" \
    "$appdir/usr/share/icons/hicolor/512x512/apps" "$appdir/usr/share/applications"

fetch() {
    local output=$1 url=$2
    if [[ ! -s $output ]]; then curl -fL --retry 2 --output "$output" "$url"; fi
    chmod +x "$output"
}
fetch "$tools/linuxdeploy-x86_64.AppImage" \
    https://github.com/linuxdeploy/linuxdeploy/releases/download/continuous/linuxdeploy-x86_64.AppImage
fetch "$tools/appimagetool-x86_64.AppImage" \
    https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage
fetch "$tools/linuxdeploy-plugin-gtk.sh" \
    https://raw.githubusercontent.com/linuxdeploy/linuxdeploy-plugin-gtk/master/linuxdeploy-plugin-gtk.sh
# Current Arch uses glycin instead of the legacy GdkPixbuf loader directory.
# Keep the GTK plugin compatible with both layouts; an empty cache is valid
# when the host has no legacy loader modules.
python3 - "$tools/linuxdeploy-plugin-gtk.sh" <<'PY'
from pathlib import Path
import re
import sys

p = Path(sys.argv[1])
s = p.read_text()
s = s.replace('copy_lib_tree "$gdk_pixbuf_binarydir" "$APPDIR/"',
'''if [ -d "$gdk_pixbuf_binarydir" ]; then
    copy_lib_tree "$gdk_pixbuf_binarydir" "$APPDIR/"
else
    mkdir -p "$APPDIR/${gdk_pixbuf_binarydir/$LD_GTK_LIBRARY_PATH//usr/lib}/loaders"
fi''')
s = s.replace('    "$gdk_pixbuf_query" > "$APPDIR/${gdk_pixbuf_cache_file/$LD_GTK_LIBRARY_PATH//usr/lib}"',
'''    "$gdk_pixbuf_query" > "$APPDIR/${gdk_pixbuf_cache_file/$LD_GTK_LIBRARY_PATH//usr/lib}"
else
    : > "$APPDIR/${gdk_pixbuf_cache_file/$LD_GTK_LIBRARY_PATH//usr/lib}"''')
s = s.replace('sed -i "s|$gdk_pixbuf_moduledir/||g" "$APPDIR/${gdk_pixbuf_cache_file/$LD_GTK_LIBRARY_PATH//usr/lib}"',
'''if [ -f "$APPDIR/${gdk_pixbuf_cache_file/$LD_GTK_LIBRARY_PATH//usr/lib}" ]; then
    sed -i "s|$gdk_pixbuf_moduledir/||g" "$APPDIR/${gdk_pixbuf_cache_file/$LD_GTK_LIBRARY_PATH//usr/lib}"
fi''')
# Replace the query/cache block as a whole; this remains safe if the plugin
# script is already patched from a previous build attempt.
s = re.sub(r'if \[ -x "\$gdk_pixbuf_query" \]; then.*?\necho "Copying more libraries"', '''if [ -x "$gdk_pixbuf_query" ]; then
    echo "Updating pixbuf cache in $APPDIR/${gdk_pixbuf_cache_file/$LD_GTK_LIBRARY_PATH//usr/lib}"
    "$gdk_pixbuf_query" > "$APPDIR/${gdk_pixbuf_cache_file/$LD_GTK_LIBRARY_PATH//usr/lib}"
else
    : > "$APPDIR/${gdk_pixbuf_cache_file/$LD_GTK_LIBRARY_PATH//usr/lib}"
fi
if [ -f "$APPDIR/${gdk_pixbuf_cache_file/$LD_GTK_LIBRARY_PATH//usr/lib}" ]; then
    sed -i "s|$gdk_pixbuf_moduledir/||g" "$APPDIR/${gdk_pixbuf_cache_file/$LD_GTK_LIBRARY_PATH//usr/lib}"
fi

echo "Copying more libraries"''', s, count=1, flags=re.S)
p.write_text(s)
PY
chmod +x "$tools/linuxdeploy-plugin-gtk.sh"

install -m 755 "$source_root/build/aether" "$appdir/usr/bin/aether"
install -m 755 "$source_root/vendor/xray/xray" "$appdir/usr/bin/xray"
install -m 644 "$source_root/vendor/xray/geoip.dat" "$source_root/vendor/xray/geosite.dat" "$appdir/usr/bin/"
install -m 644 "$source_root/VERSION" "$appdir/usr/share/aether/VERSION"
install -m 644 "$source_root/desktop/aether-vpn.png" "$appdir/usr/share/icons/hicolor/512x512/apps/aether-vpn.png"
install -m 644 "$source_root/desktop/aether-shield.png" "$appdir/.DirIcon"

cat > "$appdir/usr/share/applications/ru.mikaela.Aether.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Aether
Comment=Сетевая защита
Exec=aether
Icon=aether-vpn
Terminal=false
Categories=Network;Security;
StartupWMClass=ru.mikaela.Aether
X-AppImage-Version=$version
DESKTOP

(
    cd "$work"
    PATH="$tools:$PATH" \
    APPIMAGE_EXTRACT_AND_RUN=1 \
    DEPLOY_GTK_VERSION=4 \
    APPIMAGETOOL="$tools/appimagetool-x86_64.AppImage" \
    "$tools/linuxdeploy-x86_64.AppImage" \
        --appdir "$appdir" \
        --executable "$appdir/usr/bin/aether" \
        --executable "$appdir/usr/bin/xray" \
        --executable "$(command -v curl)" \
        --desktop-file "$appdir/usr/share/applications/ru.mikaela.Aether.desktop" \
        --icon-file "$source_root/desktop/aether-vpn.png" \
        --plugin gtk \
        --output appimage
)

artifact=$(find "$work" -maxdepth 1 -type f -name '*.AppImage' -print -quit)
if [[ -z $artifact ]]; then
    echo "linuxdeploy did not produce an AppImage." >&2
    exit 1
fi
mkdir -p "$here/dist"
output="$here/dist/Aether-$version-x86_64.AppImage"
install -m 755 "$artifact" "$output"
file "$output"
printf 'Created %s\n' "$output"
