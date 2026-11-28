# 🛡️ Aether VPN для Arch Linux

[![Release](https://img.shields.io/github/v/release/Ulqiorra24/Aether-Arch?style=for-the-badge&label=Latest%20Release&color=0969DA)](https://github.com/Ulqiorra24/Aether-Arch/releases/latest)

Графический VPN-клиент для **Arch Linux / Omarchy (x86_64)** на Qt Quick (C++ / QML) с встроенным ядром **Xray-core v26.11.9** и базами GeoIP/GeoSite.

## Установка и обновление

Распакуйте архив релиза, откройте терминал в папке проекта и выполните:

```bash
bash install.sh
```

Скрипт проверит необходимые зависимости (`base-devel`, `qt6-base`, `qt6-declarative`, `qt6-svg`, `qt6-wayland`, `libcap`), при необходимости предложит установить недостающие через `pacman`, соберёт клиент от обычного пользователя и установит его в `/opt/aether`. Только ядро `xray` получает `CAP_NET_ADMIN` для работы TUN. После установки **Aether VPN** появится в меню приложений.

Для обновления завершите Aether через значок в трее и запустите `bash install.sh` из папки новой версии проекта (настройки аккаунта сохраняются).

## Удаление

```bash
sudo rm -rf /opt/aether /usr/share/applications/aether-vpn.desktop /usr/share/icons/hicolor/512x512/apps/aether-vpn.png
```
