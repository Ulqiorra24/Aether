# 🛡️ Aether — Сетевая защита для Linux

[![Release](https://img.shields.io/github/v/release/Ulqiorra24/Aether-Arch?style=for-the-badge&label=Latest%20Release&color=0969DA)](https://github.com/Ulqiorra24/Aether-Arch/releases/latest)

Приложение «Сетевая защита» для **Linux x86_64**, написанное на Rust и GTK4. Для маршрутизации сетевого трафика в комплекте поставляется **Xray-core v26.11.9** с базами GeoIP и GeoSite. Готовые файлы DEB и AppImage доступны на [странице релиза](https://github.com/Ulqiorra24/Aether-Arch/releases/latest).

## Arch Linux и Omarchy

Скачайте архив исходного кода со страницы релиза, распакуйте его и выполните в папке проекта:

```bash
bash install.sh
```

Установщик проверит зависимости и предложит поставить недостающие пакеты через pacman. Если готового GTK-бинарника ещё нет, он установит Rust/Cargo и средства сборки (`rust`, `pkgconf`, `base-devel`), соберёт клиент и установит его. Также ставится `polkit`, необходимый для обновления клиента из приложения. Клиент устанавливается в `/opt/aether`; ядро Xray получает право `CAP_NET_ADMIN`, необходимое для TUN.

Для обновления запустите `bash install.sh` из папки новой версии и перезапустите **Aether** из меню. Настройки и сессия сохраняются.

## Debian и Ubuntu

Для Debian 12+ и Ubuntu 24.04+ x86_64 скачайте `.deb` из [релизов](https://github.com/Ulqiorra24/Aether-Arch/releases/latest) и установите:

```bash
sudo apt install ./aether_0.5_amd64.deb
```

## Portable AppImage

Скачайте `Aether-0.5-x86_64.AppImage` со [страницы релиза](https://github.com/Ulqiorra24/Aether-Arch/releases/latest), разрешите запуск и откройте файл:

```bash
chmod +x Aether-0.5-x86_64.AppImage
./Aether-0.5-x86_64.AppImage
```

Если в системе недоступен FUSE, используйте встроенный режим распаковки:

```bash
APPIMAGE_EXTRACT_AND_RUN=1 ./Aether-0.5-x86_64.AppImage
```

AppImage рассчитан на Linux x86_64 с glibc 2.39 или новее. Для первого подключения нужны `pkexec`, агент polkit и `setcap` из пакета libcap. Приложение запросит системное разрешение через polkit и сохранит копию Xray с правом `CAP_NET_ADMIN` в пользовательском кэше. Само приложение при этом не устанавливается.

## Сборка AppImage

В каталоге `AppImage` выполните:

```bash
./build.sh
```

Скрипт собирает GTK-клиент и AppImage из исходников. Для сборки нужны Rust/Cargo, GTK4 development files, `curl`, `pkg-config`, `python3`, `file` и инструменты linuxdeploy/AppImageTool, которые скрипт загрузит автоматически.

## Удаление Arch-версии

```bash
sudo rm -rf /opt/aether /usr/share/applications/ru.mikaela.Aether.desktop /usr/share/icons/hicolor/512x512/apps/aether-vpn.png
```
