//! Riwayat teks clipboard. Hanya di memori: hilang saat aplikasi ditutup.

use std::time::{SystemTime, UNIX_EPOCH};

use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::CF_UNICODETEXT;

const MAX_ITEMS: usize = 30;
/// Teks lebih panjang dari ini (satuan UTF-16) tidak dicatat.
const MAX_LEN: usize = 100_000;

/// Dipasang aplikasi (terutama pengelola kata sandi) agar salinannya tidak dicatat.
const SECRET: [PCWSTR; 2] =
    [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("Clipboard Viewer Ignore")];
/// Berisi DWORD 0 bila tidak boleh masuk riwayat.
const HISTORY: PCWSTR = w!("CanIncludeInClipboardHistory");

pub enum Read {
    Text(String),
    /// Bukan teks, rahasia, atau terlalu panjang.
    Skip,
    /// Clipboard sedang dipakai aplikasi lain; coba lagi sebentar.
    Busy,
}

/// Menutup clipboard di semua jalur keluar.
struct Open;

impl Open {
    fn new(hwnd: HWND) -> Result<Open> {
        unsafe { OpenClipboard(Some(hwnd))? };
        Ok(Open)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

pub fn read(hwnd: HWND) -> Read {
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT.0 as u32).is_err() {
            return Read::Skip;
        }
        if SECRET.iter().any(|f| IsClipboardFormatAvailable(RegisterClipboardFormatW(*f)).is_ok()) {
            return Read::Skip;
        }
        let Ok(_open) = Open::new(hwnd) else { return Read::Busy };
        let history = RegisterClipboardFormatW(HISTORY);
        if IsClipboardFormatAvailable(history).is_ok() && bytes(history).is_none_or(|b| b.iter().take(4).all(|x| *x == 0)) {
            return Read::Skip;
        }
        let Some(raw) = bytes(CF_UNICODETEXT.0 as u32) else { return Read::Skip };
        let wide: Vec<u16> = raw
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|c| *c != 0)
            .take(MAX_LEN + 1)
            .collect();
        if wide.len() > MAX_LEN {
            return Read::Skip;
        }
        let text = String::from_utf16_lossy(&wide);
        if text.trim().is_empty() {
            Read::Skip
        } else {
            Read::Text(text)
        }
    }
}

/// Isi sebuah format; clipboard harus sudah terbuka.
unsafe fn bytes(format: u32) -> Option<Vec<u8>> {
    let mem = HGLOBAL(GetClipboardData(format).ok()?.0);
    let ptr = GlobalLock(mem) as *const u8;
    if ptr.is_null() {
        return None;
    }
    let out = std::slice::from_raw_parts(ptr, GlobalSize(mem)).to_vec();
    let _ = GlobalUnlock(mem);
    Some(out)
}

pub fn write(hwnd: HWND, text: &str) -> Result<()> {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        let _open = Open::new(hwnd)?;
        EmptyClipboard()?;
        let mem = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2)?;
        let ptr = GlobalLock(mem) as *mut u16;
        if !ptr.is_null() {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
            let _ = GlobalUnlock(mem);
        }
        // Berhasil: memori menjadi milik Windows. Gagal: harus dibebaskan sendiri.
        if let Err(e) = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(mem.0))) {
            let _ = GlobalFree(Some(mem));
            return Err(e);
        }
    }
    Ok(())
}

#[derive(Default)]
pub struct History {
    /// Terbaru lebih dulu: (waktu Unix dalam ms, teks).
    items: Vec<(u128, String)>,
}

impl History {
    pub fn add(&mut self, text: String) {
        self.remove(&text);
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
        self.items.insert(0, (now, text));
        self.items.truncate(MAX_ITEMS);
    }

    pub fn remove(&mut self, text: &str) {
        self.items.retain(|(_, t)| t != text);
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Pesan untuk UI: butir dipisah \x1e, waktu dan teks dipisah \x1f.
    pub fn message(&self) -> String {
        let clean = |t: &str| t.replace(['\u{1e}', '\u{1f}'], " ");
        let rows: Vec<String> =
            self.items.iter().map(|(at, t)| format!("{at}\u{1f}{}", clean(t))).collect();
        rows.join("\u{1e}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn riwayat_tanpa_kembar_dan_terbatas() {
        let mut h = History::default();
        for i in 0..40 {
            h.add(format!("t{i}"));
        }
        assert_eq!(h.items.len(), MAX_ITEMS);
        h.add("t20".into());
        assert_eq!(h.items[0].1, "t20");
        assert_eq!(h.items.iter().filter(|x| x.1 == "t20").count(), 1);
        h.remove("t20");
        assert!(!h.message().contains("t20"));
    }
}
