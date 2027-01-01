# Native `libmpv` Kütüphanesi (Windows)

Windows tek dosya (`Flux IPTV Player.exe`) derlemesi sırasında `src-tauri/build.rs`, bu klasördeki `libmpv-2.dll` dosyasını otomatik olarak sıkıştırıp (`.gz`) doğrudan `.exe` içine gömer.

`libmpv-2.dll` dosyası ~104 MB olduğu için GitHub'ın 100 MB tek dosya sınırı nedeniyle repoda saklanmaz.

## Kurulum (Windows Derlemesi İçin)
1. [shinchiro/mpv-winbuild-cmake](https://github.com/shinchiro/mpv-winbuild-cmake/releases) sayfasından güncel `mpv-dev-x86_64-*.7z` arşivini indirin.
2. Arşiv içindeki `libmpv-2.dll` dosyasını bu klasöre (`src-tauri/lib/libmpv-2.dll`) kopyalayın.
3. Ardından `cargo build --release --features custom-protocol` veya `scripts/build-windows.ps1` ile derleyin.

> **Linux** sürümlerinde bu klasöre dosya koymanıza gerek yoktur; sistemde kurulu `libmpv2` / `libmpv-dev` paketi doğrudan kullanılır.
