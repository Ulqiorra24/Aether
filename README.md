# 🛡️ Aether — Сетевая защита для Arch Linux

[![Release](https://img.shields.io/github/v/release/Ulqiorra24/Aether-Arch?style=for-the-badge&label=Latest%20Release&color=0969DA)](https://github.com/Ulqiorra24/Aether-Arch/releases/latest)

Приложение «Сетевая защита» для **Arch Linux и Omarchy (x86_64)**, написанное на Rust и GTK4. Для маршрутизации сетевого трафика в комплекте поставляется **Xray-core v26.11.9** с базами GeoIP и GeoSite.

## Установка и обновление

Распакуйте архив релиза, откройте терминал в папке проекта и выполните:

```bash
bash install.sh
```

Установщик проверит зависимости и предложит поставить недостающие пакеты через pacman. Если готового GTK-бинарника ещё нет, он установит Rust/Cargo и средства сборки (`rust`, `pkgconf`, `base-devel`), соберёт клиент и установит его. Также ставится `polkit`, который нужен для обновления клиента из приложения. Клиент устанавливается в `/opt/aether`; ядро Xray получает право `CAP_NET_ADMIN`, необходимое для TUN.

Для обновления запустите `bash install.sh` из папки новой версии и перезапустите **Aether** из меню. Настройки и сессия сохраняются. Старый файл настроек импортируется при первом запуске.

## Удаление

```bash
sudo rm -rf /opt/aether /usr/share/applications/ru.mikaela.Aether.desktop /usr/share/icons/hicolor/512x512/apps/aether-vpn.png
```
