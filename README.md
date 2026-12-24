# Rex Notch

Dynamic island untuk Windows: poni di tengah atas setiap monitor dengan sepasang mata yang mengikuti kursor. Diarahkan atau diklik, poni membuka panel dengan enam menu: Cari berkas, Hari ini (kegiatan hari ini dan besok beserta jamnya), Tugas (To-Do, Catatan), SKP (kegiatan yang dicentang selesai tercatat otomatis, dengan rekap mingguannya), Waktu (Jam, Kalender, Shalat, Pomodoro), dan Simpanan (Clipboard, Tray, Pintasan).

- Bangun: `.\build.ps1` (Rust, plus `rustup component add llvm-tools` untuk toolchain GNU)
- Pasang: `.\install.ps1` ke `%LOCALAPPDATA%\Programs\RexNotch`
- Data: `data\rex-notch.json` di samping exe; salin berkas ini untuk cadangan

| Berkas | Isi |
| --- | --- |
| `src/main.rs` | Jendela per monitor, kursor, data, tray, autostart |
| `src/gaze.rs` | Arah tatapan dan area klik |
| `src/volume.rs` | Pemantau volume Windows |
| `src/clip.rs`, `src/files.rs` | Riwayat clipboard (hanya di memori) dan berkas di Tray |
| `src/index.rs`, `src/finder.rs` | Indeks nama berkas di memori, pemantau perubahan disk, dan pencarian |
| `build.rs`, `assets/logo.ico` | Logo yang ditanam ke exe |
| `ui/logic.js` | Waktu shalat, jam kegiatan, rekap (tanpa DOM, diuji) |
| `ui/app.js` | Panel dan interaksi |

Selama ada jendela di belakangnya (misalnya browser yang dimaksimalkan), poni menyingkir. Tahan kursor sebentar di tepi atas tengah layar untuk memanggilnya; bisa dimatikan di Setelan.

Pencarian (Ctrl+Alt+F) hanya mencocokkan nama, bukan isi. Spasi berarti DAN, `!kata` mengecualikan, `/` mencocokkan seluruh path. Yang didata hanya folder, dokumen, gambar, video, audio, arsip, dan pintasan aplikasi; folder sistem dilewati (daftarnya di `src/index.rs` dan `system_dir` di `src/finder.rs`). Indeks disimpan di `data\index.bin` dan boleh dihapus; akan dibuat ulang.

Waktu shalat dihitung di komputer (Subuh 20°, Isya 18°, ihtiyat 2 menit), tanpa internet.


Lisensi: [MIT](LICENSE)
