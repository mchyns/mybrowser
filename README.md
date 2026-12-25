# MyBrowser

**[Download MyBrowser v0.7.0 untuk Windows (mybrowser-setup.exe)](https://github.com/mchyns/mybrowser/releases/latest/download/mybrowser-setup.exe)** · [Lihat semua Releases](https://github.com/mchyns/mybrowser/releases/latest)

Installer GUI mandiri 1 file (~6,8 MB) tanpa perlu Admin/UAC, dengan pilihan lokasi instalasi.

## Cara Install (untuk Windows 10/11)

1. Klik tombol/link **[Download MyBrowser (mybrowser-setup.exe)](https://github.com/mchyns/mybrowser/releases/latest/download/mybrowser-setup.exe)** di atas (atau buka halaman [Releases](https://github.com/mchyns/mybrowser/releases/latest)).
2. Jalankan `mybrowser-setup.exe`, pilih folder instalasi (opsional lewat tombol **Ubah...**), atur pilihan shortcut, lalu klik **Pasang Sekarang**.
   - Bila Windows SmartScreen menampilkan peringatan karena file hasil build lokal belum di-code-sign, pilih **More info -> Run anyway**.
   - MyBrowser membutuhkan **Microsoft Edge WebView2 Runtime** (sudah bawaan di mayoritas Windows 10/11; installer otomatis mengecek dan menyediakan tombol **Unduh WebView2** bila belum ada).
3. Selesai! Aplikasi terpasang di folder pilihan (default `%LOCALAPPDATA%\Programs\MyBrowser\`) lengkap dengan:
   - Shortcut **Start Menu** dan **Desktop**
   - Akses cepat **`Win+R` -> `mybrowser`**
   - Registrasi browser default di **Settings -> Apps -> Default apps**
   - Uninstaller bersih lewat **Settings -> Apps -> Installed apps**

---

## Fitur Utama

- **Cepat & ringan** berbasis Rust + **Microsoft Edge WebView2** (`tao`, `wry`, `webview2-com`) dengan single shared `WebContext`, standby tab baru instan, dan mode hemat memori untuk tab tidak aktif.
- **Perisai Privasi (Shields)** menggunakan **`adblock-rust`**:
  - Auto-unduh & cache snapshot biner `engine.dat` untuk 6 paket filter/scriptlet (EasyList, EasyPrivacy, uBlock Origin filters & quick-fixes, Brave specific, Brave resources).
  - Pembersihan metadata iklan YouTube (`adPlacements`, `playerAds`, `adSlots`), fast-path streaming video agar mulai lebih cepat, hapus parameter pelacak URL, cosmetic CSS, dan opsi upgrade HTTPS.
- **Ekstensi MV3 & Chrome Web Store**:
  - Tombol ikon puzzle di toolbar ala Chrome/Brave (dikelompokkan berdasarkan izin akses situs, pin/unpin ke toolbar, buka popup ekstensi langsung).
  - Pasang otomatis dari **Chrome Web Store** (tombol pil **`+ Pasang`** di toolbar saat membuka halaman ekstensi, atau tempel URL/ID di `mybrowser://extensions`), dukung CRX2/CRX3, tombol **Perbarui**, dan muat folder unpacked.
- **Sidebar kanan global**: selalu aktif di semua situs dengan pintasan Bookmark, Riwayat, Unduhan, Ekstensi, Pengaturan, plus tombol **`+`** untuk menyematkan situs aktif ke sidebar.
- **Tab hover card**: menampilkan judul, domain, dan penggunaan RAM asli proses renderer per tab (dengan guard kursor Win32 agar tidak muncul acak).
- **Multi-profil & akun Google**: layar picker ala Chrome (`mybrowser://profiles`), buat profil instan (`Profile 1`, `Profile 2`, dst.), sinkronisasi otomatis nama dan avatar akun Google, serta bisa membuka beberapa profil berbeda bersamaan dalam jendela terpisah (sementara duplikat profil yang sama dicegah).
- **Produktivitas tab**: Vertical Tabs (panel kiri bisa diciutkan jadi ikon) & tab horizontal, Tab Search cepat (`Ctrl+Shift+A`), drag reorder tab, tarik keluar menjadi jendela terpisah lalu gabungkan lagi tanpa reload, Tab Groups (6 warna, ringkas jadi ikon bila > 3 tab), Split View, Sleeping Tabs, indikator mute audio, Command Palette (`Ctrl+K`), Workspaces, dan tutup tab duplikat otomatis.
- **Kontrol Media & Volume per tab**: ikon nada otomatis muncul saat ada tab memutar audio/video dengan tombol Putar/Jeda, Bisu/Suara, dan slider volume individual `0%–100%` (mis. kecilkan suara YouTube sambil rapat di Google Meet).
- **Sidebar kanan global**: Bookmark, Riwayat, Unduhan, Ekstensi, **Daftar Baca (Reading List)**, **Catatan Cepat** auto-save lokal per profil, plus tombol **`+`** untuk menyematkan situs aktif.
- **Alat bawaan**: Reader Mode (`Alt+R`), Screenshot halaman (`Ctrl+Shift+S`), Picture-in-Picture, Print/Save PDF (`Ctrl+P`), Translate cepat (`Alt+T`), Find in Page (`Ctrl+F`), **Zoom tersimpan per website**, **Manajer Cookie per situs**, **Auto-Update 1-klik** (unduh + pasang + buka ulang otomatis sambil menjaga folder instalasi custom), Password Vault terenkripsi DPAPI (`mybrowser://passwords`) + generator sandi, dialog Save As & notifikasi selesai unduhan, manajemen izin situs, dan impor/ekspor bookmark HTML.
- **DNS Aman (DNS-over-HTTPS)**: pilihan Default sistem, Cloudflare (`1.1.1.1`), Google (`8.8.8.8`), Quad9 (`9.9.9.9`), OpenDNS, AdGuard DNS, atau URL DoH kustom HTTPS (`EBWebView\Local State`).
- **Tema & pencarian**: default ikut sistem (Light/Dark) yang disinkronkan ke situs web lewat `SetPreferredColorScheme`; mesin pencari default **Google** dengan pilihan **Brave Search** dan **DuckDuckGo**.

## Pintasan Keyboard

| Pintasan | Aksi |
| :--- | :--- |
| `Ctrl+T` / `Ctrl+W` | Tab baru / tutup tab |
| `Ctrl+Shift+T` | Buka kembali tab tertutup |
| `Ctrl+Shift+A` | Cari tab cepat (terbuka & baru ditutup) |
| `Ctrl+Shift+N` | Tab privat (incognito) baru |
| `Ctrl+Shift+B` | Tampilkan / sembunyikan bilah bookmark |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Pindah tab berikutnya / sebelumnya |
| `Ctrl+1..9` | Lompat ke tab tertentu |
| `Ctrl+L` | Fokus ke omnibox |
| `Ctrl+R` / `F5` | Muat ulang halaman |
| `Alt+Left` / `Alt+Right` | Kembali / maju |
| `Ctrl+D` | Tambah atau lepas bookmark |
| `Ctrl+H` / `Ctrl+J` | Buka Riwayat / Unduhan |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Perbesar / perkecil / reset zoom |
| `F11` / `F12` | Layar penuh / buka DevTools |
| `Esc` | Tutup popover / popup ekstensi / keluar layar penuh |

## Halaman Internal

- `mybrowser://newtab`
- `mybrowser://bookmarks`
- `mybrowser://history`
- `mybrowser://downloads`
- `mybrowser://extensions`
- `mybrowser://settings`
- `mybrowser://profiles`
- `mybrowser://workspaces`
- `mybrowser://passwords`
- `mybrowser://reader`

## Build dari Source

Prasyarat: toolchain Rust `x86_64-pc-windows-gnullvm` (LLVM-MinGW `clang`, `ld.lld`, `windres`).

```powershell
cargo test
cargo build --release

# Salin WebView2Loader.dll (x64) ke samping target\release\mybrowser.exe
$loader = Get-ChildItem -Path target\release -Recurse -Filter 'WebView2Loader.dll' |
  Where-Object { $_.FullName -match 'x64' } |
  Select-Object -First 1
Copy-Item $loader.FullName -Destination target\release\WebView2Loader.dll -Force

# Bangun installer mandiri mybrowser-setup.exe
cargo build --release --manifest-path installer\Cargo.toml
Copy-Item -Force installer\target\release\mybrowser-setup.exe dist\mybrowser-setup.exe
```

Data pengguna disimpan atomik (JSON) di `%LOCALAPPDATA%\mybrowser\` (`settings.json`, `bookmarks.json`, `history.json`, `downloads.json`, `session.json`, `favicons.json`, `extensions.json`, `extensions\`, `shields_cache\`, `profile\`).
