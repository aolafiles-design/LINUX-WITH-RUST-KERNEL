# MR. FLOW — Spatial Linux Desktop Theme (Slint `=1.19.1` + Rust)

Tema shell desktop spasial `2560x1080` murni **Rust + Slint DSL (`.slint`)** tanpa HTML/JS/WebView dan tanpa GTK/GTK3 (`slint = "=1.19.1"` dengan `backend-winit` + `renderer-femtovg` / opsi `backend-linuxkms`, dan `slint-build = "=1.19.1"`). Palette aksen diambil dari `~/.config/flowork/theme.json`; override tema GTK/CSS Flowork sudah dihapus. Aplikasi GTK yang belum dimigrasikan masih memakai tema default toolkit sebagai jembatan kompatibilitas.

## Full Flowork OS source

The `floworkos/` directory contains the wider Flowork OS source tree, including its ISO builder, kernel configuration and patches, system services, apps, and themes. See [floworkos/BUILDING.md](floworkos/BUILDING.md) for the build workflow and its host requirements.

This source snapshot intentionally excludes local credentials, runtime/model downloads, and generated executables. The complete upstream Linux kernel source is not vendored; the repository contains Flowork's kernel configuration, build tooling, and patches.

## Build dan jalankan di Linux

```bash
# Ambil layer visual dari repositori aset upstream sebelum build.
./scripts/setup-assets.sh

# Verifikasi dan build source.
cargo fmt -- --check
cargo test
cargo build --release

# Jalankan shell.
./target/release/mr-flow-shell
```

Layer visual tidak disertakan dalam repository ini. `scripts/setup-assets.sh` mengambilnya dari repositori `aolafiles-design/asset` dan `aolafiles-design/aiagnt`; periksa ketentuan penggunaan upstream sebelum menggunakan atau mendistribusikan aset tersebut.

Search shell membaca aplikasi terpasang dari direktori `applications` milik XDG (user dan sistem). Ketik nama aplikasi, lalu pilih hasil atau tekan Enter untuk membukanya melalui `gio launch`. Peluncuran berjalan di worker terpisah tanpa pipe stdio agar proses aplikasi yang berjalan lama tidak membekukan event loop shell.

Shell dijalankan termaksimalkan tanpa frame/judul jendela, sehingga tidak punya tombol maximize/minimize atau titlebar yang bisa diseret. Shell tetap menjadi jendela normal di latar: aplikasi yang dibuka kemudian berada di atasnya, tetapi artwork tetap terlihat pada ruang desktop yang tidak tertutup. Shell tidak dipaksa memakai EWMH `BELOW`, karena state itu pada window manager ini menyembunyikannya di bawah desktop hitam. Untuk instalasi otomatis saat login, pasang binary hasil release build ke lokasi pilihan dan konfigurasikan user service systemd yang sesuai dengan desktop Linux Anda.

## Header desktop Slint

Header baru dirender oleh `ui/components/desktop-header.slint` sepenuhnya dengan elemen dan bentuk Slint; header tidak memakai gambar. Bilah header membentang penuh pada tepi atas tanpa sudut membulat dan mengikuti resolusi desktop. Tombol menu dan enam kontrol kanan memakai ikon garis; nama fungsi berbahasa Inggris tampil saat ikon di-hover. Tab menampilkan aplikasi di workspace aktif, menandai jendela aktif, dan menyediakan tombol tutup; klik kanan tab juga menutup jendelanya. Task list membaca jendela lewat `wmctrl`.

Panel memakai jendela Slint terpisah bertipe dock dan tingginya selalu 56 px. Tipe dock dan area kerja panel disetel sebelum jendela dipetakan oleh window manager, lalu state always-on-top diperiksa dan dipasang setelahnya. Jendela latar Slint menggunakan tipe EWMH `DESKTOP`, jadi tetap terlihat sebagai desktop namun tidak dapat terangkat menutupi aplikasi normal saat area kosong diklik. Jendela aplikasi normal yang mulai pada y<56 dipindah ke bawah header; daftar tab diperbarui dua kali per detik. Launcher Applications membuka tampilan layar penuh berupa kartu-kartu aplikasi, membaca desktop entry dan ikon asli dari tema ikon aktif; daftar diperbarui setiap kali launcher dibuka, sehingga aplikasi yang dipasang atau dihapus ikut berubah tanpa daftar hardcode. Menu ini dapat dicari dan ditutup dengan Escape atau tombol close.

Kontrol kanan membuka panel Slint kecil terpisah agar header tetap setinggi 56 px. Panel menutup saat pengguna mengklik area lain atau menggeser pointer keluar dari menu/popup selama 450 ms; pointer dapat berpindah dari tombol pemicu ke panel tanpa menutupnya. Launcher aplikasi dan overview workspace juga menutup otomatis setelah pointer berada di header/luar area kontennya selama 450 ms. Semua tombol ikon memiliki tooltip berbahasa Inggris. Power menyediakan shutdown, restart, logout, suspend, dan lock. Menu Screenshot menyediakan pemilihan area atau jendela aplikasi yang sedang terbuka; hasil disimpan sebagai PNG ke `~/Pictures/Screenshots`, disalin ke clipboard, lalu ditampilkan notifikasi. X11 memakai `maim` dan `xclip`; Wayland memakai `slurp`, `grim`, dan `wl-copy` untuk pemilihan area. Network menyediakan toggle Wi-Fi dan membuka NetworkManager Connections. Volume dan mute memakai PipeWire/PulseAudio (`pactl`). Kontrol kontras memakai gamma LUT `xrandr` untuk semua display X11 yang terhubung, dengan titik tengah sebagai gamma netral; ini bukan kontrol kontras hardware monitor. Panel Router menampilkan status API lokal dan menyediakan pergantian provider, sinkronisasi vault, penghapusan cooldown, serta pintasan ke CLI dan dashboard Router. Dashboard Router mandiri masih memakai GTK3/PyGObject, dan OpenScreen memakai Wry/WebKitGTK; keduanya belum dimigrasikan karena shell Slint belum menggantikan seluruh fungsi masing-masing. Kontrol indikator/router tray GTK sudah digantikan oleh panel ini. Tombol ikon menyediakan label aksesibilitas untuk pembaca layar tanpa menambah teks visual.

## Workspace desktop

Overview workspace memakai workspace Xfce/EWMH yang sudah ada, bukan desktop virtual simulasi. Penanda sudut cyan berkedip halus di kiri atas menunjukkan hot corner; hover menampilkan label **Workspaces**. Diamkan pointer di pojok kiri atas selama sekitar 600 ms untuk membuka overview; pilih kartu workspace untuk berpindah, atau tekan Escape untuk menutupnya. Overview dan menu masuk dengan animasi fade/slide singkat; perubahan hover/aktif pada kartu dan tab juga dihaluskan. Kartu menandai workspace aktif dan menggambar preview dari posisi serta ukuran jendela yang dilaporkan `wmctrl` (bukan thumbnail screenshot langsung). Jumlah kolom kartu mengikuti lebar layar dan kartu otomatis membungkus ke baris berikutnya; daftar panjang dapat digulir vertikal. Tombol **Add workspace** menambah workspace Xfce baru dan langsung berpindah ke sana tanpa batas jumlah buatan shell.

Latar wallpaper adalah warna solid navy gelap `Theme.bg-deep` (`#0c1e30`) dari kode, dipilih untuk menyatu dengan aksen cyan scene tanpa terlihat hitam polos. Detail 3D di atasnya memakai PNG transparan terpisah per layer dari repo `aolafiles-design/asset`; setiap PNG dipangkas pada batas transparan agar bukan bitmap wallpaper satu layar penuh. Grid, terrain, kubus, pad, dan trails tetap terpisah. Delapan kabel cahaya tengah digambar sebagai path Slint terpisah dan bereaksi pada hover. Menu, search tengah, header, dan Agent panel dirender sebagai elemen Slint.

Jangan menganggap pelepasan header ini sebagai rollback: shell tetap Slint dan migrasi menuju Smithay/Wayland + WGPU berlanjut bertahap. Layer visual scene di bawah tetap dipisah dan aktif; `scene-backdrop.jpeg` tidak dipakai sebagai wallpaper.

## Komponen visual yang dipertahankan di source

- **Menu & Kabel (`ui/components/menu-tree.slint`)**:
  - `btn-1-vocal.png` di-clip `clip-top: 272px` agar node atas tidak ganda dengan `menu-tree.png`.
  - `btn-6-yt-cover.png` dikalibrasi `y-offset: 80px` agar sejajar di slot 6.
  - Setiap kabel sirkuit dan tombol menyala saat mouse berada di atasnya.
- **Chat MR. FLOW (`ui/components/agent-panel.slint`)**: Orb diam total (tanpa gerakan) dan hanya menyala saat kursor di atasnya atau saat ada suara (`voice-active` / `audio-level`).
