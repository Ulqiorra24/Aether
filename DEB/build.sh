#!/usr/bin/env bash
set -euo pipefail

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
source_root=$(CDPATH= cd -- "$here/../Arch/aether-arch-x86_64" && pwd -P)
version=$(tr -d ' \r\n' < "$source_root/VERSION")
case "$version" in
    ''|*[!0-9.]*|.*|*.) echo "Invalid VERSION: $version" >&2; exit 1 ;;
esac
if [[ $(uname -m) != x86_64 ]]; then
    echo "DEB packages are currently built for x86_64." >&2
    exit 1
fi
for command in dpkg-deb bash install; do
    command -v "$command" >/dev/null 2>&1 || { echo "Missing command: $command" >&2; exit 1; }
done

if [[ ! -x "$source_root/build/aether" ]]; then
    "$source_root/bin/build"
fi

work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
pkg="$work/aether"
mkdir -p "$pkg/DEBIAN" "$work/stage"
bash "$source_root/install.sh" --stage "$work/stage"
cp -a "$work/stage/." "$pkg/"
install -Dm644 "$source_root/VERSION" "$pkg/usr/share/aether/VERSION"
printf 'deb\n' > "$pkg/usr/share/aether/package-managed"
chmod 644 "$pkg/usr/share/aether/package-managed"
install -Dm644 "$here/debian/postinst" "$pkg/DEBIAN/postinst"
install -Dm644 "$here/debian/control.in" "$pkg/DEBIAN/control"
sed -i "s/@VERSION@/$version/g" "$pkg/DEBIAN/control"
chmod 755 "$pkg/DEBIAN/postinst"

mkdir -p "$here/dist"
output="$here/dist/aether_${version}_amd64.deb"
rm -f -- "$output"
dpkg-deb --root-owner-group --build "$pkg" "$output"
printf 'Created %s\n' "$output"
