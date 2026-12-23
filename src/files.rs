//! Berkas di Tray: hanya rujukan ke lokasi aslinya, tidak pernah dipindah atau dihapus.

use std::ffi::c_void;
use std::path::Path;

use windows::core::{Error, Result, HSTRING};
use windows::Win32::Foundation::{E_INVALIDARG, HWND};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IDataObject, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Ole::{
    OleFlushClipboard, OleSetClipboard, DROPEFFECT_COPY, DROPEFFECT_LINK,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VIRTUAL_KEY, VK_LBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;

/// Daftar lokasi versi Shell; dibebaskan otomatis.
struct Pidls(Vec<*mut ITEMIDLIST>);

impl Pidls {
    /// Berkas yang sudah tidak ada dilewati.
    fn new(paths: &[&str]) -> Pidls {
        let parse = |p: &&str| unsafe {
            let mut id = std::ptr::null_mut();
            SHParseDisplayName(&HSTRING::from(*p), None, &mut id, 0, None).ok()?;
            Some(id)
        };
        Pidls(paths.iter().filter(|p| is_local(p)).filter_map(parse).collect())
    }

    fn data(&self) -> Result<IDataObject> {
        let ids: Vec<*const ITEMIDLIST> = self.0.iter().map(|p| *p as *const _).collect();
        if ids.is_empty() {
            return Err(Error::new(E_INVALIDARG, "berkas tidak ditemukan"));
        }
        unsafe { SHCreateShellItemArrayFromIDLists(&ids)?.BindToHandler(None, &BHID_DataObject) }
    }
}

impl Drop for Pidls {
    fn drop(&mut self) {
        for p in &self.0 {
            unsafe { CoTaskMemFree(Some(*p as *const c_void)) };
        }
    }
}

fn is_local(path: &str) -> bool {
    Path::new(path).is_absolute() && Path::new(path).exists()
}

/// Seret berkas keluar ke aplikasi lain; kembali setelah tombol mouse dilepas.
/// Hanya menawarkan salin atau tautkan supaya berkas asli tidak ikut pindah.
pub fn drag_out(hwnd: HWND, paths: &[&str]) -> Result<()> {
    // Tombol sudah dilepas: Windows akan langsung menjatuhkan berkas di bawah kursor.
    let held = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(key.0 as i32) } < 0;
    if !held(VK_LBUTTON) && !held(VK_RBUTTON) {
        return Ok(());
    }
    let ids = Pidls::new(paths);
    unsafe { SHDoDragDrop(Some(hwnd), &ids.data()?, None, DROPEFFECT_COPY | DROPEFFECT_LINK)? };
    Ok(())
}

/// Salin berkasnya (bukan teks lokasinya) ke clipboard, siap ditempel.
pub fn copy(paths: &[&str]) -> Result<()> {
    let ids = Pidls::new(paths);
    unsafe {
        OleSetClipboard(&ids.data()?)?;
        OleFlushClipboard()
    }
}

/// Buka folder induknya dengan berkas tersorot.
pub fn reveal(path: &str) -> Result<()> {
    match Pidls::new(&[path]).0.first() {
        Some(id) => unsafe { SHOpenFolderAndSelectItems(*id, None, 0) },
        None => Ok(()),
    }
}

/// Ukuran dalam byte; "d" untuk folder, "-" bila sudah tidak ada.
pub fn stat(path: &str) -> String {
    match std::fs::metadata(path) {
        Ok(m) if m.is_dir() => "d".into(),
        Ok(m) => m.len().to_string(),
        Err(_) => "-".into(),
    }
}

/// Dialog Windows untuk memilih satu folder atau beberapa berkas. Err bila dibatalkan.
pub fn pick(owner: HWND, folder: bool) -> Result<Vec<String>> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let kind = if folder { FOS_PICKFOLDERS } else { FOS_ALLOWMULTISELECT };
        dialog.SetOptions(dialog.GetOptions()? | kind | FOS_FORCEFILESYSTEM)?;
        dialog.Show(Some(owner))?;
        let list = dialog.GetResults()?;
        let mut out = Vec::new();
        for i in 0..list.GetCount()? {
            let raw = list.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
            out.push(raw.to_string().unwrap_or_default());
            CoTaskMemFree(Some(raw.0 as *const c_void));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hanya_berkas_nyata_dengan_lokasi_lengkap() {
        assert!(is_local(r"C:\Windows\notepad.exe"));
        assert!(!is_local("notepad.exe"));
        assert!(!is_local(r"C:\tidak\ada.txt"));
        assert_eq!(stat(r"C:\Windows"), "d");
        assert_eq!(stat(r"C:\tidak\ada.txt"), "-");
    }
}
