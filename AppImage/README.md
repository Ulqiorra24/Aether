# Aether AppImage

Build the portable x86_64 AppImage locally:

```bash
./build.sh
```

The result is written to `dist/Aether-<version>-x86_64.AppImage`. This build does not modify the Arch installer and does not upload anything.

## Running

```bash
chmod +x Aether-0.5-x86_64.AppImage
./Aether-0.5-x86_64.AppImage
```

If FUSE is unavailable, run it with the built-in extraction fallback:

```bash
APPIMAGE_EXTRACT_AND_RUN=1 ./Aether-0.5-x86_64.AppImage
```

GTK 4 and its runtime resources are bundled. On first network-protection connection, Aether asks for system authorization through polkit and grants `CAP_NET_ADMIN` to its Xray copy in `~/.cache/aether-appimage/<version>/`. The application itself is not installed. The host needs `pkexec`, a polkit authentication agent, and `setcap` (`libcap`/`libcap2-bin`); the cache filesystem must support Linux file capabilities.

The current artifact targets x86_64 Linux systems with glibc 2.39 or newer. It is not a universal binary for every Linux architecture or older glibc releases.
