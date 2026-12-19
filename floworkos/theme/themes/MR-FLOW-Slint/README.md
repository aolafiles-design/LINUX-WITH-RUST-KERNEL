# MR. FLOW — Spatial Linux Desktop Theme (Slint `=1.19.1` + Rust)

Tema shell desktop spasial `2560x1080` murni **Rust + Slint DSL (`.slint`)** tanpa HTML/JS/WebView dan tanpa GTK/GTK3 (`slint = "=1.19.1"` dengan `backend-winit` + `renderer-femtovg` / opsi `backend-linuxkms`, dan `slint-build = "=1.19.1"`). Palette aksen dan pilihan ikon diambil dari `~/.config/flowork/theme.json` (dengan fallback ke state tema sistem); override tema GTK/CSS Flowork sudah dihapus. Aplikasi GTK yang belum dimigrasikan masih memakai tema default toolkit sebagai jembatan kompatibilitas.

## Full Flowork OS source

The `floworkos/` directory contains the wider Flowork OS source tree, including its ISO builder, kernel configuration and patches, system services, apps, and themes. See [floworkos/BUILDING.md](floworkos/BUILDING.md) for the build workflow and its host requirements.

This source snapshot intentionally excludes local credentials, runtime/model downloads, and generated executables. The complete upstream Linux kernel source is not vendored; the repository contains Flowork's kernel configuration, build tooling, and patches.

## Build dan jalankan di Linux

```bash
# Verifikasi layer visual yang sudah dioptimasi dan disertakan dalam source.
./scripts/setup-assets.sh

# Opsional: regenerasi layer dari direktori aset asli.
# ./scripts/setup-assets.sh /path/to/asst

# Verifikasi dan build source.
cargo fmt -- --check
cargo test
cargo build --release

# Jalankan shell.
./target/release/mr-flow-shell
```

Empat belas layer scene Slint yang sudah dipotong dan diskalakan tersedia di `assets/scene-layers/`. `scripts/setup-assets.sh` memvalidasi aset ini dan menyiapkan layer menu/search/Agent yang masih dipakai dari repositori aset upstream; untuk membuat ulang scene dari PNG asli, berikan direktori sumber ke script. Pipeline memangkas area transparan, mempertahankan padding untuk bayangan, dan mengubah ukuran layer ke kanvas 2560×1080. Aset UI upstream tetap tunduk pada ketentuan penggunaan masing-masing.

Widget performa desktop menampilkan model prosesor, beban CPU, penggunaan RAM, dan GPU sebagai teks tanpa panel/frame di kiri atas. Teks dibuat samar dan menyala saat pointer berada di atasnya. Nilai CPU/RAM diperbarui setiap dua detik; GPU memakai `nvidia-smi` bila tersedia dan fallback `lspci` untuk nama perangkat. Artwork scene dibuat lebih lembut dengan opacity rendah dan lapisan sticker-glow berisi rim indigo pucat serta bayangan difus; hover menambah bloom transparan. Kabel vektor mendapat beberapa lapisan glow bertransisi lambat, tanpa garis inti putih yang keras. Aksen holografik navy-indigo dibuat sebagai gradasi radial transparan yang hanya berada di area scene dan widget. Untuk membuat ulang lapisan glow dari PNG objek yang ada, jalankan `python3 scripts/crop-scene-assets.py --generate-sticker-glows`.

Untuk mengganti objek Games atau Screenshots, jalankan `python3 scripts/crop-scene-assets.py --games "/path/to/Gemini_Generated_Image (1).png"` atau `python3 scripts/crop-scene-assets.py --screenshot /path/to/Gemini_Generated_Image.png`. Perintah khusus ini hanya memperbarui layer yang dipilih dan tidak ditimpa saat layer lain diregenerasi.

Search shell membaca aplikasi terpasang dari direktori `applications` milik XDG (user dan sistem). Ketik nama aplikasi, lalu pilih hasil atau tekan Enter untuk membukanya melalui `gio launch`. Peluncuran berjalan di worker terpisah tanpa pipe stdio agar proses aplikasi yang berjalan lama tidak membekukan event loop shell.

Shell dijalankan termaksimalkan tanpa frame/judul jendela, sehingga tidak punya tombol maximize/minimize atau titlebar yang bisa diseret. Shell tetap menjadi jendela normal di latar: aplikasi yang dibuka kemudian berada di atasnya, tetapi artwork tetap terlihat pada ruang desktop yang tidak tertutup. Shell tidak dipaksa memakai EWMH `BELOW`, karena state itu pada window manager ini menyembunyikannya di bawah desktop hitam. Untuk instalasi otomatis saat login, pasang binary hasil release build ke lokasi pilihan dan konfigurasikan user service systemd yang sesuai dengan desktop Linux Anda.

## Header desktop Slint

Header dirender oleh `ui/components/desktop-header.slint` dengan permukaan kaca buram (frosted) berbentuk kapsul, gradien holografik navy-indigo yang lembut, sudut membulat, outline tipis, dan bloom bayangan lebar. Picom menerapkan dual-kawase backdrop blur strength 20 pada jendela Slint (`mr-flow-shell`); dock lain tetap dikecualikan dari blur. Permukaan mengikuti lebar desktop dengan inset 4 px sementara tinggi panel dan area kerja yang dicadangkan tetap 56 px. Tombol menu dan tujuh kontrol kanan memakai ikon garis; tombol Power berada paling kanan, sementara tombol Open folder menampilkan shortcut umum di Flowork Files. Nama fungsi berbahasa Inggris tampil saat ikon di-hover. Tab menampilkan aplikasi di workspace aktif, menandai jendela aktif, dan menyediakan tombol tutup; klik kanan tab juga menutup jendelanya. Task list membaca jendela lewat `wmctrl`, membatasi label menjadi maksimal 8 karakter (termasuk elipsis), dan memperkecil lebar tombol tab menjadi 120 px.

Panel memakai jendela Slint terpisah bertipe dock dan tingginya selalu 56 px. Tipe dock dan area kerja panel disetel sebelum jendela dipetakan oleh window manager, lalu state always-on-top diperiksa dan dipasang setelahnya. Jendela latar Slint menggunakan tipe EWMH `DESKTOP`, jadi tetap terlihat sebagai desktop namun tidak dapat terangkat menutupi aplikasi normal saat area kosong diklik. Jendela aplikasi normal yang mulai pada y<56 dipindah ke bawah header; daftar tab diperbarui dua kali per detik. Launcher Applications membuka tampilan layar penuh berupa kartu-kartu aplikasi, membaca desktop entry dan ikon asli dari tema ikon aktif; daftar diperbarui setiap kali launcher dibuka, sehingga aplikasi yang dipasang atau dihapus ikut berubah tanpa daftar hardcode. Menu ini dapat dicari dan ditutup dengan Escape atau tombol close.

Kontrol kanan membuka panel Slint kecil terpisah agar header tetap setinggi 56 px. Panel menutup saat pengguna mengklik area lain atau menggeser pointer keluar dari menu/popup selama 450 ms; pointer dapat berpindah dari tombol pemicu ke panel tanpa menutupnya. Launcher aplikasi dan overview workspace juga menutup otomatis setelah pointer berada di header/luar area kontennya selama 450 ms. Semua tombol ikon memiliki tooltip berbahasa Inggris. Power menyediakan shutdown, restart, logout, suspend, dan lock. Menu Screenshot menyediakan pemilihan area atau jendela aplikasi yang sedang terbuka; hasil disimpan sebagai PNG ke `~/Pictures/Screenshots`, disalin ke clipboard, lalu ditampilkan notifikasi. X11 memakai `maim` dan `xclip`; Wayland memakai `slurp`, `grim`, dan `wl-copy` untuk pemilihan area. Network menyediakan toggle Wi-Fi dan membuka NetworkManager Connections. Volume dan mute memakai PipeWire/PulseAudio (`pactl`). Kontrol kontras memakai gamma LUT `xrandr` untuk semua display X11 yang terhubung, dengan titik tengah sebagai gamma netral; ini bukan kontrol kontras hardware monitor. Menu Connector pada header menampilkan status API lokal dan menyediakan pergantian provider, sinkronisasi vault, penghapusan cooldown, serta pintasan ke CLI dan dashboard Connector. Dashboard Connector disajikan oleh service Rust sebagai HTML dan dibuka lewat browser default; tidak lagi memakai UI PyGObject/GTK3 tersendiri. Kontrol indikator/router tray GTK sudah digantikan oleh panel ini. Tombol ikon menyediakan label aksesibilitas untuk pembaca layar tanpa menambah teks visual.

## Workspace desktop

Overview workspace memakai workspace Xfce/EWMH yang sudah ada, bukan desktop virtual simulasi. Penanda sudut cyan berkedip halus di kiri atas menunjukkan hot corner; hover menampilkan label **Workspaces**. Diamkan pointer di pojok kiri atas selama sekitar 600 ms untuk membuka overview; pilih kartu workspace untuk berpindah, atau tekan Escape untuk menutupnya. Overview dan menu masuk dengan animasi fade/slide singkat; perubahan hover/aktif pada kartu dan tab juga dihaluskan. Kartu menandai workspace aktif dan menggambar preview dari posisi serta ukuran jendela yang dilaporkan `wmctrl` (bukan thumbnail screenshot langsung). Jumlah kolom kartu mengikuti lebar layar dan kartu otomatis membungkus ke baris berikutnya; daftar panjang dapat digulir vertikal. Tombol **Add workspace** menambah workspace Xfce baru dan langsung berpindah ke sana tanpa batas jumlah buatan shell.

Shell Slint menampilkan `wallpaper/flowork.jpeg` sebagai layer paling belakang kanvas desktop; file 3034×1280 mengikuti rasio kanvas 2560×1080. Lapisan tint abu-abu transparan meredam saturasi dan menggelapkan wallpaper secara ringan, sementara scene Slint dirender di atasnya agar tetap terbaca. Session runner juga mengatur wallpaper Xfce ke gambar yang sama untuk memastikan fallback konsisten pada sesi yang menjalankan wallpaper manager. Gradasi navy-indigo tidak lagi memenuhi area background; aksen hanya muncul di header dan halo stiker yang mengikuti alpha objek. Opacity objek, widget, serta jalur scene diatur agar tetap terbaca di atas wallpaper. Empat belas PNG transparan terpisah membentuk scene: sepuluh objek Games, Desktop, Applications, Pictures, Audio, Videos, Downloads, Screenshots, Documents, dan Skills; ditambah layer landscape, rute cyan, aksen emas, dan grid wireframe. PNG dipangkas ke batas alpha dengan padding tipis untuk bayangan, lalu diskalakan ke kanvas 2560×1080 agar tidak memuat piksel transparan atau resolusi berlebih. Tiap objek menyala saat di-hover dan membuka folder terkait di Flowork Files saat diklik: Applications membuka `/opt/floworkos/apps`, Games membuka `/opt/floworkos/system/system_promp/promps`, Skills membuka `/opt/floworkos/skills`, Screenshots membuka `Pictures/Screenshots`, sisanya membuka folder bernama sama di home user. Setiap kabel juga memiliki sensor hover sendiri dan menyala individual, bukan sekaligus. Folder tujuan home user dibuat saat sesi dimulai dan builder menanamkan direktori scene beserta `.gitkeep` ke `/etc/skel` dan profil live ISO; direktori Apps, Prompts, dan Skills juga divalidasi sebagai bagian dari source ISO. Menu, search tengah, header, popup workflow, dan Agent panel dirender sebagai elemen Slint.

Jangan menganggap pelepasan header ini sebagai rollback: shell tetap Slint dan migrasi menuju Smithay/Wayland + WGPU berlanjut bertahap. Layer visual scene di bawah tetap dipisah dan aktif; `scene-backdrop.jpeg` tidak dipakai sebagai wallpaper.

## Komponen visual yang dipertahankan di source

- **Menu & Kabel (`ui/components/menu-tree.slint`)**:
  - `btn-1-vocal.png` di-clip `clip-top: 272px` agar node atas tidak ganda dengan `menu-tree.png`.
  - `btn-6-yt-cover.png` dikalibrasi `y-offset: 80px` agar sejajar di slot 6.
  - Setiap kabel sirkuit dan tombol menyala saat mouse berada di atasnya.
  - Delapan node menjalankan tool Python yang sudah ada: Vocal Master, Stem Split, Suno 59s, Title Generator, Background Remover, Suno Cover, 4K Renderer, dan Track Splitter. Pemilih file dan input teks adalah dialog Slint milik shell (tanpa Zenity/GTK); proses berjalan di latar dan hasil/error dilaporkan melalui notifikasi desktop.
- **Chat MR. FLOW (`ui/components/agent-panel.slint`)**: Orb diam total (tanpa gerakan) dan hanya menyala saat kursor di atasnya atau saat ada suara (`voice-active` / `audio-level`).
