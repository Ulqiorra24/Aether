# Пакет DEB

Сборка рассчитана на Debian 12+ и Ubuntu 24.04+ x86_64. Используются исходники из `Arch/aether-arch-x86_64`; пакет появится в `DEB/dist`.

Установи инструменты сборки (`dpkg-dev`, Rust/Cargo и GTK4 development files), затем выполни:

```bash
bash build.sh
```

Пакет из GitHub Releases можно установить так:

```bash
sudo apt install ./aether_<версия>_amd64.deb
```
