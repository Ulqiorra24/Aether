#!/usr/bin/env bash
set -euo pipefail

root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
core="$root/vendor/xray"
desktop="$root/desktop"

if [[ $(uname -m) != x86_64 ]]; then
    echo "Встроенное ядро Xray требует Arch Linux x86_64." >&2
    exit 1
fi

is_gtk_build() {
    [[ -x "$root/build/aether" ]] &&
        [[ $(/usr/bin/timeout 3s "$root/build/aether" --build-toolkit 2>/dev/null) == GTK4 ]]
}

run_privileged() {
    if (( EUID == 0 )); then
        "$@"
    elif command -v sudo >/dev/null 2>&1; then
        sudo -- "$@"
    elif command -v doas >/dev/null 2>&1; then
        doas "$@"
    elif [[ -x /usr/bin/su ]]; then
        local command
        printf -v command '%q ' "$@"
        /usr/bin/su -c "$command"
    else
        echo "Для установки зависимостей нужны sudo, doas или пароль root." >&2
        return 1
    fi
}

if [[ $# == 0 ]]; then
    if [[ $EUID == 0 ]]; then
        echo "Запусти bash install.sh от обычного пользователя." >&2
        exit 1
    fi

    if [[ ! -x /usr/bin/pacman ]]; then
        echo "Этот установщик предназначен для Arch Linux и требует pacman." >&2
        exit 1
    fi
    required_pkgs=(gtk4 libcap curl polkit)
    if ! is_gtk_build; then
        # Cargo may be a mise shim without a selected Rust toolchain.
        # Install Arch's toolchain and build tools, then build with /usr/bin first in PATH.
        required_pkgs+=(rust pkgconf base-devel)
    fi
    missing_pkgs=()
    for pkg in "${required_pkgs[@]}"; do
        if ! pacman -Q "$pkg" >/dev/null 2>&1; then missing_pkgs+=("$pkg"); fi
    done
    if [[ ${#missing_pkgs[@]} -gt 0 ]]; then
        printf 'Не найдены зависимости: %s\n' "${missing_pkgs[@]}"
        if [[ -t 0 ]]; then
            read -r -p "Установить их через pacman сейчас? [Y/n] " answer
            if [[ ${answer:-Y} =~ ^[NnНн]$ ]]; then exit 1; fi
        fi
        run_privileged /usr/bin/pacman -S --needed "${missing_pkgs[@]}"
    fi
    if ! is_gtk_build; then
        if [[ ! -x /usr/bin/cargo || ! -x /usr/bin/rustc ]]; then
            echo "Пакет Rust установлен не полностью: не найдены /usr/bin/cargo и /usr/bin/rustc." >&2
            exit 1
        fi
        env PATH=/usr/bin:/bin /bin/sh "$root/bin/build"
    fi
    run_privileged /usr/bin/bash "$root/install.sh" --install
    exit $?
fi

destination=
case $1 in
    --stage)
        if [[ $# != 2 || ! -d $2 || $2 != /* ]]; then
            echo "Укажите абсолютный путь к существующему каталогу пакета." >&2
            exit 1
        fi
        destination=$(realpath -- "$2")
        [[ $destination != / ]] || exit 1
        ;;
    --install)
        if [[ $# != 1 || $EUID != 0 ]]; then
            echo "Запусти bash install.sh от обычного пользователя." >&2
            exit 1
        fi
        ;;
    *)
        echo "Неизвестный параметр установщика." >&2
        exit 1
        ;;
esac

for file in "$root/build/aether" "$core/xray" "$core/geoip.dat" "$core/geosite.dat" "$core/LICENSE" "$desktop/aether-vpn.png" "$desktop/aether-vpn.desktop"; do
    if [[ ! -f $file ]]; then
        echo "Отсутствует файл: $file" >&2
        exit 1
    fi
done
bindir="$destination/opt/aether/bin"
share="$destination/opt/aether/share"
install -d -m 755 "$bindir" "$share"
stage=$(mktemp -d "$destination/opt/aether/.install.XXXXXX")
trap 'rm -rf -- "$stage"' EXIT
install -m 755 "$core/xray" "$root/build/aether" "$stage/"
install -m 644 "$core/geoip.dat" "$core/geosite.dat" "$stage/"
if [[ -z $destination ]]; then setcap cap_net_admin+eip "$stage/xray"; fi
install -m 644 "$core/LICENSE" "$share/xray-LICENSE"
install -m 644 "$desktop/aether-vpn.png" "$share/"
for file in geoip.dat geosite.dat xray aether; do
    mv -fT "$stage/$file" "$bindir/$file"
done

install -Dm644 "$desktop/aether-vpn.png" "$destination/usr/share/icons/hicolor/512x512/apps/aether-vpn.png"
applications="$destination/usr/share/applications"
install -Dm644 "$desktop/aether-vpn.desktop" "$applications/ru.mikaela.Aether.desktop"
if [[ -n $destination ]]; then exit 0; fi

rm -f -- "$applications/aether-vpn.desktop"
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor 2>/dev/null || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q "$applications" 2>/dev/null || true
fi

local_aether="$root/build/aether"
caller="${SUDO_UID:-${PKEXEC_UID:-$UID}}"
while IFS= read -r pid; do
    running=$(readlink -- "/proc/$pid/exe" || true)
    if [[ $running == "$local_aether" || $running == "$local_aether (deleted)" ]]; then
        if kill -TERM "$pid" 2>/dev/null; then
            echo "Остановлена копия Aether из каталога сборки (PID $pid)."
        elif [[ $(readlink -- "/proc/$pid/exe") == "$local_aether" ]]; then
            echo "Не удалось остановить копию Aether из каталога сборки (PID $pid)." >&2
        fi
    fi
done < <(pgrep -x -u "$caller" aether)

echo "Aether VPN установлен. Откройте его из меню приложений."
