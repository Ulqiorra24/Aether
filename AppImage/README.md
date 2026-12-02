# Aether AppImage

Build the portable x86_64 AppImage locally:

```bash
./build.sh
```

The result is written to `dist/Aether-<version>-x86_64.AppImage`. The script uses the source in `Arch/aether-arch-x86_64` and does not upload anything.

## Running

```bash
chmod +x Aether-<version>-x86_64.AppImage
./Aether-<version>-x86_64.AppImage
```

If FUSE is unavailable, use the built-in extraction fallback:

```bash
APPIMAGE_EXTRACT_AND_RUN=1 ./Aether-<version>-x86_64.AppImage
```

GTK 4 and its runtime resources are bundled. On first network-protection connection, Aether requests system authorization through polkit and grants `CAP_NET_ADMIN` to its Xray copy in the user cache. The application itself is not installed. The host needs `pkexec`, a polkit authentication agent, and `setcap` (`libcap`/`libcap2-bin`).

The AppImage targets x86_64 Linux with glibc 2.39 or newer.
