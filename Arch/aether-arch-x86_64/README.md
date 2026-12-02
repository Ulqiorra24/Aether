# Aether — Сетевая защита для Linux

[![Release](https://img.shields.io/github/v/release/Ulqiorra24/Aether?style=for-the-badge&label=Latest%20Release&color=0969DA)](https://github.com/Ulqiorra24/Aether/releases/latest)

Клиент «Сетевая защита» для **Linux x86_64**, написанный на Rust и GTK4. Для маршрутизации используется Xray-core. DEB и AppImage доступны на [странице релизов](https://github.com/Ulqiorra24/Aether/releases/latest).

## Arch Linux и Omarchy

Скачайте архив `aether-arch-x86_64.tar.gz` из релиза, распакуйте и выполните в каталоге проекта:

```bash
bash install.sh
```

Установщик проверит зависимости и предложит поставить недостающие пакеты через pacman. Если бинарник GTK-клиента отсутствует, установит Rust/Cargo и средства сборки, соберёт клиент и установит его. Ядро Xray устанавливается с правом `CAP_NET_ADMIN`, необходимым для TUN.

Приложение проверяет обновления при запуске и затем каждые 10 минут. Если доступна новая версия, она появится внизу боковой панели. Нажмите «Проверить обновления» и «Скачать и обновить»; установщик запросит системное подтверждение и обновит файлы на месте. Настройки и сессия сохраняются.

## Debian и Ubuntu

Для Debian 12+ и Ubuntu 24.04+ x86_64 скачайте `.deb` из [релизов](https://github.com/Ulqiorra24/Aether/releases/latest) и установите:

```bash
sudo apt install ./aether_<версия>_amd64.deb
```

## Portable AppImage

Скачайте `Aether-<версия>-x86_64.AppImage` со [страницы релизов](https://github.com/Ulqiorra24/Aether/releases/latest), разрешите запуск и откройте файл. При первом подключении приложение запросит разрешение через polkit.

AppImage предназначен для Linux x86_64 с glibc 2.39 или новее.

## Сборка AppImage

В корне репозитория выполните `AppImage/build.sh`. Скрипт соберёт GTK-клиент и AppImage из исходников.
