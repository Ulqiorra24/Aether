#!/usr/bin/env bash
set -euo pipefail

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd -P)
version=$(tr -d ' \r\n' < "$root/VERSION")
case "$version" in
    ''|*[!0-9.]*|.*|*.) echo "Invalid VERSION: $version" >&2; exit 1 ;;
esac
if [[ $(uname -m) != x86_64 ]]; then
    echo "DEB/RPM packages are currently built for x86_64." >&2
    exit 1
fi
for command in dpkg-deb rpmbuild tar; do
    if ! command -v "$command" >/dev/null 2>&1; then
        echo "Missing package builder: $command" >&2
        exit 1
    fi
done

if [[ ! -x "$root/build/aether" ]]; then
    "$root/bin/build"
fi

work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
stage="$work/root"
mkdir -p "$stage"
bash "$root/install.sh" --stage "$stage"
install -Dm644 "$root/VERSION" "$stage/usr/share/aether/VERSION"
install -Dm644 /dev/null "$stage/usr/share/aether/package-managed"
mkdir -p "$root/dist"
rm -f "$root/dist/aether_${version}_amd64.deb" "$root/dist/aether-$version-1"*.rpm

deb="$work/deb"
mkdir -p "$deb/DEBIAN"
cp -a "$stage/." "$deb/"
printf 'deb\n' > "$deb/usr/share/aether/package-managed"
chmod 644 "$deb/usr/share/aether/package-managed"
cat > "$deb/DEBIAN/control" <<EOF
Package: aether
Version: $version
Section: net
Priority: optional
Architecture: amd64
Depends: libgtk-4-1, libcap2-bin, curl, policykit-1 | polkitd, policykit-1 | pkexec
Maintainer: Ulqiorra24 <71073304+Ulqiorra24@users.noreply.github.com>
Description: Aether network protection client
 GTK4 desktop client with Xray-core for protected network routing.
EOF
cat > "$deb/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
/usr/sbin/setcap cap_net_admin+eip /opt/aether/bin/xray
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q /usr/share/applications || true
fi
EOF
chmod 755 "$deb/DEBIAN/postinst"
dpkg-deb --root-owner-group --build "$deb" "$root/dist/aether_${version}_amd64.deb"

rpm_top="$work/rpmbuild"
mkdir -p "$rpm_top"/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS}
tar -C "$stage" -czf "$rpm_top/SOURCES/aether-payload.tar.gz" .
cat > "$rpm_top/SPECS/aether.spec" <<EOF
Name: aether
Version: $version
Release: 1%{?dist}
Summary: Aether network protection client
License: Proprietary
BuildArch: x86_64
Requires: gtk4, libcap, curl, polkit
Requires(post): libcap
Source0: aether-payload.tar.gz

%description
GTK4 desktop client with Xray-core for protected network routing.

%prep
%setup -q -c -T
tar -xzf %{SOURCE0}

%build

%install
mkdir -p %{buildroot}
cp -a . %{buildroot}/

%post
/usr/sbin/setcap cap_net_admin+eip /opt/aether/bin/xray
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || :
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q /usr/share/applications || :
fi

%files
/opt/aether/bin/aether
/opt/aether/bin/xray
/opt/aether/bin/geoip.dat
/opt/aether/bin/geosite.dat
/opt/aether/share/aether-vpn.png
/opt/aether/share/xray-LICENSE
/usr/share/aether/VERSION
/usr/share/aether/package-managed
/usr/share/applications/ru.mikaela.Aether.desktop
/usr/share/icons/hicolor/512x512/apps/aether-vpn.png

EOF
rpmbuild -bb --define "_topdir $rpm_top" "$rpm_top/SPECS/aether.spec"
cp "$rpm_top"/RPMS/x86_64/aether-"$version"-1*.rpm "$root/dist/"
printf 'Created:\n  %s\n  %s\n' \
    "$root/dist/aether_${version}_amd64.deb" \
    "$(find "$root/dist" -maxdepth 1 -name "aether-$version-1*.rpm" -print -quit)"
