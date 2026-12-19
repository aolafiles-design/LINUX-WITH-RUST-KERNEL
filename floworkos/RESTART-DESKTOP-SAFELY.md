# Restart desktop tanpa menutup VS Code

Gunakan langkah ini untuk memuat ulang shell desktop Slint tanpa menghentikan proses VS Code yang berjalan di sesi yang sama.

## Restart shell dengan aman

Jalankan perintah berikut sebagai user `mrflow`:

```bash
mkdir -p /home/mrflow/.config/systemd/user/mr-flow-slint-shell.service.d
printf '[Service]\nKillMode=process\n' \
  > /home/mrflow/.config/systemd/user/mr-flow-slint-shell.service.d/temporary-safe-restart.conf

systemctl --user daemon-reload
systemctl --user restart mr-flow-slint-shell.service
systemctl --user is-active mr-flow-slint-shell.service
```

`KillMode=process` membuat systemd menghentikan proses utama shell saja saat restart, bukan proses lain yang kebetulan berada di grup layanan yang sama, seperti VS Code. Perintah `is-active` seharusnya menampilkan `active`.

## Pulihkan pengaturan layanan

Setelah shell kembali aktif, hapus override sementara dan muat ulang konfigurasi:

```bash
rm /home/mrflow/.config/systemd/user/mr-flow-slint-shell.service.d/temporary-safe-restart.conf
systemctl --user daemon-reload
systemctl --user show mr-flow-slint-shell.service -p ActiveState -p MainPID -p KillMode
```

Pastikan hasil menunjukkan `ActiveState=active` dan `KillMode=control-group`. VS Code seharusnya tetap terbuka; untuk memeriksa prosesnya:

```bash
pgrep -af '/usr/share/code/code'
```

Jangan menjalankan `systemctl --user stop` untuk shell ketika ingin mempertahankan VS Code. Jika restart gagal sebelum langkah pemulihan, hapus file `temporary-safe-restart.conf` dan jalankan `systemctl --user daemon-reload` setelah memastikan kondisi shell.
