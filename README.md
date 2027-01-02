<div align="center">
  <img src="src/assets/logo.png" alt="Flux IPTV Player Logo" width="112" height="112" />
  <h1>Flux IPTV Player</h1>
  <p>
    <strong>Windows ve Linux için <code>libmpv</code> GPU motorlu, Timeshift/Catch-up, EPG, Çoklu Ekran, canlı önizleme ve yapay zeka destekli modern masaüstü IPTV oynatıcı.</strong>
  </p>
<p>
  <b>Beta Sürümü — Aktif Geliştirme Aşamasında</b><br>
  <b>Flux IPTV Player</b> şu an beta aşamasındadır. Hata düzeltmeleri, performans iyileştirmeleri ve yeni özellikler nedeniyle kısa aralıklarla güncellemeler yayınlanabilir. Karşılaştığınız sorunları <b>Issues</b> sekmesinden bildirebilirsiniz.<br>
  <i>(Note: Flux IPTV Player is currently in beta. Frequent updates may be released for bug fixes, improvements, and new features. Please report any issues via the Issues tab.)</i>
</p>
  <p>
    <img src="https://img.shields.io/badge/Tauri-v2-24C8D8?style=flat-square&logo=tauri&logoColor=white" alt="Tauri v2" />
    <img src="https://img.shields.io/badge/Rust-Backend-orange?style=flat-square&logo=rust&logoColor=white" alt="Rust" />
    <img src="https://img.shields.io/badge/React-19%20%2B%20TypeScript-61DAFB?style=flat-square&logo=react&logoColor=black" alt="React 19" />
    <img src="https://img.shields.io/badge/Tailwind%20CSS-v4-38BDF8?style=flat-square&logo=tailwindcss&logoColor=white" alt="Tailwind CSS v4" />
    <img src="https://img.shields.io/badge/Engine-libmpv%20GPU-8B5CF6?style=flat-square&logo=mpv&logoColor=white" alt="libmpv GPU" />
    <img src="https://img.shields.io/badge/Platform-Windows%20%7C%20Linux-0EA5E9?style=flat-square&logo=windows11&logoColor=white" alt="Windows & Linux" />
  </p>
</div>

> [!IMPORTANT]
> **Yasal Uyarı — Bu Bir IPTV Sağlayıcısı Değildir (Media Player Only)**
>
> **Flux IPTV Player** bir IPTV servisi, yayın sağlayıcısı veya abonelik satıcısı **değildir**. Uygulama içinde hiçbir canlı TV kanalı, film, dizi, M3U listesi veya yayın bağlantısı barındırılmaz, sağlanmaz ve satılmaz.
>
> Bu yazılım yalnızca kullanıcıların **kendi sahip oldukları yasal M3U / M3U8 veya Xtream kaynaklarını** oynatabilmesi için geliştirilmiş bağımsız bir masaüstü medya oynatıcısıdır.
>
> *(Disclaimer: Flux IPTV Player does **not** host, provide, sell, or distribute any IPTV streams, channels, playlists, or copyrighted content. Users must supply their own legal media sources.)*

---

## Öne Çıkan Özellikler

### Oynatma Motoru & Yayın Desteği
- **Doğrudan Rust FFI `libmpv` GPU Motoru:** Windows'ta `D3D11VA / NVDEC`, Linux'ta `VA-API / NVDEC` donanım hızlandırmalı oynatma. RAW MPEG-TS (`.ts`), HLS (`.m3u8`), HEVC (H.265), AV1, AC3/EAC3 çoklu ses (otomatik Türkçe/İngilizce önceliği + stereo downmix) ve gömülü/harici altyazı desteği.
- **Windows Kurulumu:** `libmpv-2.dll` derleme sırasında uygulamaya gömülür. Yayınlanan dosyalar NSIS `.exe` ve `.msi` kurulum paketleridir.
- **Otomatik Yeniden Bağlanma & Hızlı Kanal Geçişi:** Canlı yayın kopmalarında otomatik toparlanma; oynatıcı içi hızlı kanal çekmecesi (`C`), zapping (`PageUp/Down`), kanal numarası (`0-9`) ve önceki kanala dönüş (`Backspace`).
- **Canlı DVR Kayıt & Mini Oynatıcı (PiP):** İzlediğiniz canlı yayını tek tıkla (`● Kaydet`) diske kaydetme ve her zaman üstte kalan Mini Player modu.

### Timeshift / Catch-up & Canlı TV
- **Saat Bazlı Timeshift & Tekrar İzleme:**
  - **Xtream Codes API** (`tv_archive`, `timeshift` endpoint'leri, otomatik port/protokol denemesi)
  - **M3U / M3U8 Catch-up** (`default`, `append`, `shift`, `flussonic`, `xc`)
  - Timeshift destekleyen kanallarda **saat seçerek geri sarma**, **Baştan İzle (Start Over)**, hız ayarı ve tek tıkla **Canlıya Dön**; desteklemeyen kanallarda yalnızca sade canlı saat ve oynat/durdur kontrolleri.
- **Sağ Panel Canlı Mini Önizleme:** Kanal listesinde ve EPG rehberinde gezerken seçili kanalı anında küçük ekranda (16:9) önizleme, ses/duraklatma kontrolü ve çift tıkla tam ekran `libmpv` oynatıcıya geçiş.
- **Yatay TV Rehberi (EPG Grid) & XMLTV (`.xml` / `.xml.gz`):** Saat ofseti ayarlı tam program rehberi.
- **Kalıcı Çoklu Ekran (Multi-View):** Aynı anda 2 veya 4 kanalı yan yana izleme, tek tıkla aktif ses ekranını değiştirme ve sekmeler arası geçişte ekranları kaybetmeden koruma.

### Film (VOD) & Dizi Kütüphanesi
- **İzlemeye Devam Et & Otomatik İzlenme:** SQLite üzerinde saniye bazlı kayıt, `%93+` izlenince otomatik tamamlandı işaretleme, dizilerde Netflix tarzı sonraki bölüm geri sayımı.
- **YouTube Fragman Desteği:** Film ve dizi detay ekranından tek tıkla uygulama içi fragman oynatma.
- **Türkçe Karakter Duyarlı Arama & Sıralama:** Özel SQLite `tr_norm` fonksiyonu ile `İ/ı/Ş/Ğ/Ü/Ö/Ç` tam uyumlu hızlı arama ve sınırsız kaydırma.

### Yapay Zeka (AI) & Modern Temalar
- **`Ctrl+K` AI Akıllı Asistan ("Ne İzlesem?"):** Tüm kataloğunuzdaki canlı kanallar, aktif EPG yayınları, filmler ve diziler üzerinden gerçek (uydurma olmayan) öneriler ve doğal Türkçe komutlar (*"2024 sonrası 7.5+ puanlı gerilim filmi öner"*, *"Şu an hangi spor kanallarında maç var?"*, *"Sesi 60 yap"*).
- **AI Film/Dizi Analizi & Benzer Yapımlar:** Mevcut açıklamayı tekrar etmeden süre/tempo analizi, Vikipedi arka plan bilgisi, ruh hali etiketleri ve kataloğunuzdaki aynı oyuncu/yönetmen/türden tıklanabilir benzer yapımlar.
- **AI Günün Seçkisi:** Ana Sayfa'da izleme geçmişi, aktif canlı yayınlar ve yüksek puanlı içeriklerden 5'li karma öneri küratörü.
- **Esnek AI Altyapısı:** Anahtarsız **Yerel Akıllı Motor** ile kutudan çıktığı gibi çalışır. İstenirse küçük bir yerel dil modeli indirilebilir; Ayarlar'dan **Google Gemini**, **Ollama**, **OpenAI** veya **OpenRouter** da bağlanabilir.
- **Güncelleme Denetimi:** Sol menüden GitHub sürümleri kontrol edilir; kurulum kullanıcı onayından sonra başlar.
- **4 Modern Tema + Dinamik Ortam Işığı:** `AI Aurora` (cam derinliği ve mavi-mor geçiş), `Klasik Gece`, `OLED Siyah` ve `Sinema Amber`.

### Gizlilik, Yönetim & Yedekleme
- **Ebeveyn PIN Kilidi & Kategori Gizleme:** 4 haneli PIN ile istenen kategorileri kilitleme ve gereksiz kategorileri gizleme.
- **`.fluxbackup` Yedekleme:** Profilleri, ayarları ve izleme geçmişini tek dosyaya dışa/içe aktarma.

---

## Ekran Görüntüleri

<table>
  <tr>
    <td width="50%">
      <img src="docs/screenshots/home.png" alt="Ana Sayfa - AI Aurora ve Günün Seçkisi" />
      <p align="center"><sub><b>Ana Sayfa &amp; AI Günün Seçkisi:</b> AI Aurora teması, 5'li küratör önerileri, İzlemeye Devam Et ve Timeshift kanalları</sub></p>
    </td>
    <td width="50%">
      <img src="docs/screenshots/live-tv.png" alt="Canlı TV, Mini Önizleme ve EPG" />
      <p align="center"><sub><b>Canlı TV &amp; Sağ Panel Önizleme:</b> 16:9 canlı mini önizleme, Timeshift/Arşiv rozetleri ve tam EPG rehberi</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/screenshots/ai-assistant.png" alt="Ctrl+K AI Akıllı Asistan" />
      <p align="center"><sub><b>AI Akıllı Asistan (<code>Ctrl+K</code>):</b> Tüm katalog üzerinden doğal Türkçe keşif, öneri ve oynatıcı komutları</sub></p>
    </td>
    <td width="50%">
      <img src="docs/screenshots/vod-ai.png" alt="Film Detay, Ortam Işığı ve AI Analizi" />
      <p align="center"><sub><b>Film/Dizi AI Analizi:</b> Dinamik ortam ışığı, spoiler'sız izleme profili ve katalogdaki tıklanabilir benzer yapımlar</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/screenshots/multiview.png" alt="Çoklu Ekran (Multi-View)" />
      <p align="center"><sub><b>Çoklu Ekran (Multi-View):</b> Aynı anda 2 veya 4 canlı kanalı kalıcı olarak yan yana izleme</sub></p>
    </td>
    <td width="50%">
      <img src="docs/screenshots/settings-themes.png" alt="Tema Seçici ve AI Motor Ayarları" />
      <p align="center"><sub><b>Temalar &amp; AI Motoru:</b> 4 modern tema, Ambient Glow ve Gemini / Ollama / OpenAI / OpenRouter entegrasyonu</sub></p>
    </td>
  </tr>
</table>

---

## İndirme ve Kurulum

Güncel kurulum dosyaları [GitHub Releases](https://github.com/yusuftwistter/flux-iptv-player/releases/latest) sayfasındadır. Uygulama içinden de sol menüdeki güncelleme kartı yeni sürümü denetler.

| Sistem | Dosya | Kurulum |
| :--- | :--- | :--- |
| Windows | `Flux IPTV Player_…_x64-setup.exe` | Kurulum sihirbazını çalıştırın. |
| Windows | `Flux IPTV Player_…_x64_en-US.msi` | MSI paketini çalıştırın. |
| Ubuntu / Debian | `Flux IPTV Player_…_amd64.deb` | `sudo apt install ./Flux\ IPTV\ Player_*_amd64.deb` |
| Fedora / RPM | `Flux IPTV Player_…_x86_64.rpm` | `sudo rpm -i Flux\ IPTV\ Player_*_x86_64.rpm` |
| Arch Linux | `flux-iptv-player-…-x86_64.pkg.tar.zst` | `sudo pacman -U flux-iptv-player-*.pkg.tar.zst` |
| Diğer Linux | `Flux IPTV Player_…_amd64.AppImage` | `chmod +x` verip çalıştırın. |

Linux paketleri sistemdeki `libmpv` ve WebKitGTK 4.1 paketlerini kullanır. Debian / Ubuntu için:

```bash
sudo apt install -y libmpv2 libwebkit2gtk-4.1-0
```

Windows kurulumunda `libmpv` uygulama içine gömülüdür; ayrıca DLL kopyalamanız gerekmez.

---

## Klavye Kısayolları

| Kısayol | İşlev |
| :--- | :--- |
| `Ctrl + K` | AI Akıllı Asistan & Keşif Paneli |
| `Space` / `K` | Durdur / Başlat |
| `C` | Oynatıcı İçi Hızlı Kanal Çekmecesi |
| `PageUp` / `PageDown` | Sonraki / Önceki Kanal (Zapping) |
| `0 – 9` | Kanal Numarasıyla Doğrudan Geçiş |
| `Backspace` | Önceki Kanala Dön |
| `←` / `→` | VOD: `10 sn` • Timeshift: `1 dk` geri/ileri |
| `Shift + ←` / `→` | VOD: `1 dk` • Timeshift: `5 dk` geri/ileri |
| `L` | Canlı Yayına Dön (Timeshift) |
| `E` | Program Rehberi (EPG) Çekmecesi |
| `F` | Tam Ekran Aç / Kapat |
| `↑` / `↓` / `M` | Ses Artır / Azalt / Sessize Al |
| `I` | Teknik Yayın Bilgisi (Çözünürlük, Codec, Bitrate, FPS) |

---

## Proje Mimarisi

```text
flux-iptv-player/
├── src/                         # React 19 + TypeScript + Tailwind CSS v4
│   ├── assets/logo.png          # Birleşik Flux IPTV Player uygulama logosu
│   ├── components/
│   │   ├── ai/                  # Ctrl+K AI Asistan & Film/Dizi AI Analiz kartı
│   │   ├── common/              # Fragman modalı
│   │   ├── layout/              # Sol menü (Sidebar)
│   │   ├── live/                # Sağ panel canlı mini önizleme oynatıcısı
│   │   └── player/              # Şeffaf GPU oynatıcı HUD, Timeshift, DVR, PiP
│   ├── pages/                   # Ana Sayfa, Canlı TV, EPG Grid, Çoklu Ekran, VOD, Diziler, Profiller, Ayarlar
│   ├── player/engine.ts         # Hibrit libmpv + HLS.js oynatıcı köprüsü
│   ├── services/api.ts          # Tauri IPC istemcisi
│   └── store/useAppStore.ts     # Zustand uygulama durumu
├── src-tauri/                   # Rust + Tauri v2 arka uç
│   ├── src/
│   │   ├── ai/                  # Yerel + Gemini/Ollama/OpenAI/OpenRouter AI motoru
│   │   ├── catchup/             # Xtream & M3U Catch-up/Timeshift URL çözücü
│   │   ├── commands/            # Tauri IPC komutları
│   │   ├── db/                  # SQLite şeması, Türkçe arama (tr_norm) ve AI önbellek
│   │   ├── mpv/                 # Doğrudan Rust FFI libmpv oynatma & DVR kontrolcüsü
│   │   ├── parsers/             # M3U/M3U8 & XMLTV (.xml/.xml.gz) ayrıştırıcılar
│   │   └── xtream/              # Xtream Codes API istemcisi (otomatik port/protokol desteği)
│   ├── icons/                   # Çoklu çözünürlüklü uygulama simgeleri
│   └── lib/                     # Windows derlemesi için libmpv-2.dll konumu (README'ye bakın)
├── scripts/                     # Windows geliştirme & paketleme betikleri
└── .github/workflows/build.yml  # Windows & Linux CI/CD derleme hattı
```

---

## Geliştirme & Derleme

### Gereksinimler
- **Ortak:** Node.js `20+`, Rust (`rustup`)
- **Windows:** Visual Studio C++ Build Tools, WebView2 ve `src-tauri/lib/libmpv-2.dll` (bkz. [src-tauri/lib/README.md](src-tauri/lib/README.md))
- **Linux (Ubuntu / Debian):**
  ```bash
  sudo apt update
  sudo apt install -y libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf libmpv-dev
  ```

### Komutlar
```bash
# 1. Frontend bağımlılıklarını kurun
npm install

# 2. Geliştirme modunda çalıştırın
npm run tauri dev

# 3. Rust birim testlerini çalıştırın (M3U, XMLTV, Catch-up, AI, libmpv)
cargo test --manifest-path src-tauri/Cargo.toml

# 4. Üretim derlemesi (Frontend + Gömülü Rust Release)
npm run build
cargo build --release --features custom-protocol --manifest-path src-tauri/Cargo.toml
```

---

<div align="center">
  <sub><strong>Flux IPTV Player</strong> — GPL-3.0 lisanslı bağımsız masaüstü medya oynatıcı (İçerik / Yayın Sağlamaz)</sub>
</div>
