# 🛡️ Aether — Сетевая защита для Linux

[![Release](https://img.shields.io/github/v/release/Ulqiorra24/Aether-Arch?style=for-the-badge&label=Latest%20Release&color=0969DA)](https://github.com/Ulqiorra24/Aether-Arch/releases/latest)

Приложение «Сетевая защита» для **Linux x86_64**, написанное на Rust и GTK4. Для маршрутизации сетевого трафика в комплекте поставляется **Xray-core v26.11.9** с базами GeoIP и GeoSite. Установщик `install.sh` предназначен для Arch Linux и Omarchy; пакеты DEB собираются для Debian/Ubuntu, RPM — для Fedora и совместимых систем.

## Установка и обновление

Распакуйте архив релиза, откройте терминал в папке проекта и выполните:

```bash
bash install.sh
```

Установщик проверит зависимости и предложит поставить недостающие пакеты через pacman. Если готового GTK-бинарника ещё нет, он установит Rust/Cargo и средства сборки (`rust`, `pkgconf`, `base-devel`), соберёт клиент и установит его. Также ставится `polkit`, который нужен для обновления клиента из приложения. Клиент устанавливается в `/opt/aether`; ядро Xray получает право `CAP_NET_ADMIN`, необходимое для TUN.

Для обновления запустите `bash install.sh` из папки новой версии и перезапустите **Aether** из меню. Настройки и сессия сохраняются. Старый файл настроек импортируется при первом запуске.

## Debian, Ubuntu и Fedora

Для Debian 12+ и Ubuntu 24.04+ скачайте `.deb` из [релизов](https://github.com/Ulqiorra24/Aether-Arch/releases/latest) и установите его командой `sudo apt install ./aether_0.5_amd64.deb`. Для Fedora и совместимых RPM-дистрибутивов скачайте `.rpm` и выполните `sudo dnf install ./aether-0.5-1.x86_64.rpm`. Пакеты содержат приложение, Xray и базы GeoIP/GeoSite; системные зависимости устанавливаются пакетным менеджером.

Если пакетная установка сообщает о доступной версии, скачайте новый пакет со страницы релизов и обновите его через системный пакетный менеджер.

## Удаление

```bash
sudo rm -rf /opt/aether /usr/share/applications/ru.mikaela.Aether.desktop /usr/share/icons/hicolor/512x512/apps/aether-vpn.png
```
