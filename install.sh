#!/usr/bin/env bash
set -euo pipefail

root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
core="$root/vendor/xray"
desktop="$root/desktop"

if [[ $(uname -m) != x86_64 ]]; then
    echo "The bundled Xray core requires x86_64 Arch Linux." >&2
    exit 1
fi

if [[ ${1:-} != --install ]]; then
    if [[ $EUID == 0 || $# != 0 ]]; then
        echo "Run bash install.sh as your regular user. It requests sudo after building." >&2
        exit 1
    fi
    use_prebuilt=false
    if [[ -x "$root/build/aether" ]] && QT_QPA_PLATFORM=offscreen "$root/build/aether" --version >/dev/null 2>&1; then
        use_prebuilt=true
    fi
    missing_pkgs=()
    if [[ $use_prebuilt == false ]]; then
        for cmd in qmake6 make g++ setcap; do
            if ! command -v "$cmd" >/dev/null; then
                case "$cmd" in
                    qmake6) missing_pkgs+=(qt6-base) ;;
                    make|g++) missing_pkgs+=(base-devel) ;;
                    setcap) missing_pkgs+=(libcap) ;;
                esac
            fi
        done
    elif ! command -v setcap >/dev/null; then
        missing_pkgs+=(libcap)
    fi
    if command -v pacman >/dev/null 2>&1; then
        for pkg in qt6-base qt6-declarative qt6-svg qt6-wayland libcap; do
            if ! pacman -Q "$pkg" >/dev/null 2>&1; then
                missing_pkgs+=("$pkg")
            fi
        done
    fi
    if (( ${#missing_pkgs[@]} > 0 )); then
        mapfile -t unique_pkgs < <(printf '%s\n' "${missing_pkgs[@]}" | sort -u)
        echo "Не найдены зависимости: ${unique_pkgs[*]}"
        if [[ -t 0 ]]; then
            read -r -p "Установить их через pacman сейчас? [Y/n] " answer
            if [[ ${answer:-Y} =~ ^[NnНн]$ ]]; then
                exit 1
            fi
        fi
        sudo pacman -S --needed --noconfirm "${unique_pkgs[@]}"
    fi
    if [[ $use_prebuilt == false ]]; then
        build_log=$(mktemp)
        if ! sh "$root/bin/build" >"$build_log" 2>&1; then
            cat "$build_log" >&2
            rm -f "$build_log"
            exit 1
        fi
        rm -f "$build_log"
    fi
    exec sudo -- /usr/bin/bash "$root/install.sh" --install
fi

if [[ $EUID != 0 || $# != 1 ]]; then
    echo "Run bash install.sh as your regular user." >&2
    exit 1
fi
for file in "$root/build/aether" "$core"/{xray,geoip.dat,geosite.dat,LICENSE} "$desktop"/aether-vpn.{png,desktop}; do
    if [[ ! -f $file ]]; then
        echo "Missing $file" >&2
        exit 1
    fi
done

install -d -m 755 /opt/aether/bin /opt/aether/share
stage=$(mktemp -d /opt/aether/.install.XXXXXX)
trap 'rm -rf -- "$stage"' EXIT
install -m 755 "$core/xray" "$root/build/aether" "$stage/"
setcap cap_net_admin+eip "$stage/xray"
install -m 644 "$core/geoip.dat" "$core/geosite.dat" /opt/aether/bin/
install -m 644 "$core/LICENSE" /opt/aether/share/xray-LICENSE
install -m 644 "$desktop/aether-vpn.png" /opt/aether/share/
mv -fT "$stage/xray" /opt/aether/bin/xray
mv -fT "$stage/aether" /opt/aether/bin/aether

install -Dm644 "$desktop/aether-vpn.png" /usr/share/icons/hicolor/512x512/apps/aether-vpn.png
install -Dm644 "$desktop/aether-vpn.desktop" /usr/share/applications/aether-vpn.desktop
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor 2>/dev/null || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q /usr/share/applications 2>/dev/null || true
fi
if pgrep -x aether >/dev/null 2>&1; then
    echo "Aether VPN установлен. Закройте запущенную копию через значок в трее и откройте приложение заново из меню."
else
    echo "Aether VPN установлен. Откройте его из меню приложений."
fi
