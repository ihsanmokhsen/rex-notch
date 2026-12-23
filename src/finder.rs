//! Mengisi dan menjaga indeks dari disk, lalu menjawab pencarian dari UI.
//!
//! Utas: satu pemantau per drive, satu pembaru indeks, satu penjawab pencarian.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant, UNIX_EPOCH};

use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST,
};

use crate::index::{indexable, Index, Query, ROOT};

const LIMIT: usize = 60;
const SEP: char = '\u{1f}';
const ROW: char = '\u{1e}';
/// Perubahan dikumpulkan selama ini sebelum indeks diperbarui.
const BATCH: Duration = Duration::from_millis(1000);
const RESCAN_GAP: Duration = Duration::from_secs(600);
const SAVE_EVERY: Duration = Duration::from_secs(1800);
const SCAN_THREADS: usize = 4;

type Shared = Arc<RwLock<Index>>;

pub struct Ask {
    /// Dikembalikan apa adanya agar halaman mengenali jawabannya.
    pub token: String,
    pub kind: String,
    pub text: String,
}

pub struct Finder {
    asks: Sender<Ask>,
    index: Shared,
    file: PathBuf,
    scanning: Arc<AtomicBool>,
    /// Indeks di memori sudah lengkap, jadi layak disimpan.
    complete: Arc<AtomicBool>,
}

enum Change {
    Path(String),
    /// Terlalu banyak perubahan sekaligus sehingga sebagian hilang.
    Lost,
}

impl Finder {
    /// `emit(perintah, isi)`: "found" untuk jawaban, "index" untuk keadaan indeks.
    pub fn start(file: PathBuf, emit: impl Fn(&'static str, String) + Send + Sync + 'static) -> Finder {
        let emit = Arc::new(emit);
        let (asks, inbox) = channel();
        let f = Finder {
            asks,
            index: Shared::default(),
            file,
            scanning: Arc::default(),
            complete: Arc::default(),
        };
        let (index, out) = (f.index.clone(), emit.clone());
        std::thread::spawn(move || answer(inbox, index, &*out));
        let (index, file) = (f.index.clone(), f.file.clone());
        let (scanning, complete) = (f.scanning.clone(), f.complete.clone());
        std::thread::spawn(move || {
            maintain(index, file, &scanning, &complete, &*emit);
        });
        f
    }

    pub fn ask(&self, ask: Ask) {
        let _ = self.asks.send(ask);
    }

    pub fn state(&self) -> String {
        let n = self.index.read().map_or(0, |x| x.count());
        format!("{n},{}", self.scanning.load(Ordering::Relaxed) as u8)
    }

    pub fn save(&self) {
        if self.complete.load(Ordering::Relaxed) {
            save(&self.index, &self.file);
        }
    }
}

fn save(index: &Shared, file: &Path) {
    let Ok(bytes) = index.read().map(|x| x.to_bytes()) else { return };
    let tmp = file.with_extension("tmp");
    if std::fs::write(&tmp, bytes).is_ok() {
        let _ = std::fs::rename(&tmp, file);
    }
}

// ---------- Menjawab pencarian ----------

fn answer(inbox: Receiver<Ask>, index: Shared, emit: &dyn Fn(&'static str, String)) {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    while let Ok(mut ask) = inbox.recv() {
        // Pengguna mengetik lebih cepat dari jawaban: cukup jawab yang terbaru.
        while let Ok(newer) = inbox.try_recv() {
            ask = newer;
        }
        let query = Query::new(&ask.text, &ask.kind);
        let begin = Instant::now();
        let Ok(x) = index.read() else { return };
        let (ids, total) = x.search(&query, LIMIT, threads);
        let hits: Vec<(String, bool)> = ids.into_iter().map(|i| (x.path(i), x.is_dir(i))).collect();
        drop(x);
        let ms = begin.elapsed().as_secs_f64() * 1000.0;
        let rows = hits.into_iter().filter_map(|(path, dir)| {
            // Ukuran dan tanggal dibaca hanya untuk hasil yang tampil.
            let m = std::fs::metadata(&path).ok()?;
            let at = m.modified().ok()?.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
            let size = if dir { "d".into() } else { m.len().to_string() };
            Some(format!("{ROW}{path}{SEP}{size}{SEP}{at}"))
        });
        let rows: String = rows.collect();
        emit("found", format!("{}{SEP}{total}{SEP}{ms:.1}{rows}", ask.token));
    }
}

// ---------- Menjaga indeks ----------

fn maintain(
    index: Shared,
    file: PathBuf,
    scanning: &AtomicBool,
    complete: &AtomicBool,
    emit: &(dyn Fn(&'static str, String) + Sync),
) {
    calm();
    // Indeks tersimpan langsung bisa dipakai selagi disk dipindai ulang.
    if let Some(old) = std::fs::read(&file).ok().and_then(|b| Index::from_bytes(&b)) {
        if let Ok(mut x) = index.write() {
            *x = old;
        }
    }
    let drives = fixed_drives();
    // Pemantau dinyalakan sebelum memindai supaya perubahan di sela-selanya tidak lolos.
    let (tx, changes) = channel();
    for d in &drives {
        let (d, tx) = (d.clone(), tx.clone());
        std::thread::spawn(move || watch(&d, &tx));
    }
    let rescan = || {
        scanning.store(true, Ordering::Relaxed);
        let old = index.read().map_or(0, |x| x.count());
        emit("index", format!("{old},1"));
        let fresh = scan(&drives, |n| {
            if old == 0 {
                emit("index", format!("{n},1"));
            }
        });
        let count = fresh.count();
        if let Ok(mut x) = index.write() {
            *x = fresh;
        }
        scanning.store(false, Ordering::Relaxed);
        complete.store(true, Ordering::Relaxed);
        save(&index, &file);
        emit("index", format!("{count},0"));
    };
    rescan();

    let (mut scanned, mut saved, mut lost, mut dirty) = (Instant::now(), Instant::now(), false, false);
    loop {
        let mut paths = BTreeSet::new();
        let mut take = |c: Change| match c {
            Change::Path(p) => {
                paths.insert(p);
            }
            Change::Lost => lost = true,
        };
        match changes.recv_timeout(SAVE_EVERY) {
            Ok(c) => take(c),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        std::thread::sleep(BATCH);
        changes.try_iter().for_each(&mut take);
        if lost && scanned.elapsed() > RESCAN_GAP {
            rescan();
            (scanned, lost) = (Instant::now(), false);
        } else if !paths.is_empty() {
            dirty |= apply(&index, &paths);
        }
        if dirty && saved.elapsed() > SAVE_EVERY {
            save(&index, &file);
            (saved, dirty) = (Instant::now(), false);
        }
    }
}

/// Samakan indeks dengan keadaan disk untuk path yang berubah.
fn apply(index: &Shared, paths: &BTreeSet<String>) -> bool {
    let mut changed = false;
    // Urut naik: folder baru selalu ditambahkan sebelum isinya.
    let Ok(x) = index.read() else { return false };
    let split: Vec<(&String, u32, &str)> = paths
        .iter()
        .filter_map(|p| {
            let (dir, name) = p.rsplit_once('\\')?;
            Some((p, x.find_dir(dir)?, name))
        })
        .collect();
    let names: Vec<(u32, &str)> = split.iter().map(|s| (s.1, s.2)).collect();
    let known = x.lookup(&names);
    drop(x);

    let (mut gone, mut fresh) = (Vec::new(), Vec::new());
    for (i, (path, _, name)) in split.iter().enumerate() {
        let meta = std::fs::symlink_metadata(path);
        match (known.get(&i), meta) {
            (Some(id), Err(_)) => gone.push(*id),
            (None, Ok(m)) => {
                let folder = &path[..path.len() - name.len() - 1];
                if wanted(folder, name, m.is_dir(), start_menus()) {
                    fresh.push((*path, m.is_dir()));
                }
            }
            _ => {}
        }
    }
    // Folder baru dipindai di luar kunci; isinya bisa banyak (hasil ekstrak, pindahan).
    let trees: Vec<(&String, bool, Index)> = fresh
        .into_iter()
        .map(|(p, dir)| (p, dir, if dir { scan(std::slice::from_ref(p), |_| ()) } else { Index::default() }))
        .collect();
    let Ok(mut x) = index.write() else { return false };
    if !gone.is_empty() {
        x.remove(&gone);
        changed = true;
    }
    for (path, dir, tree) in trees {
        let Some((folder, name)) = path.rsplit_once('\\') else { continue };
        let Some(parent) = x.find_dir(folder) else { continue };
        // Sudah ikut terbawa saat folder induknya dipindai.
        if x.find_dir(path).is_some() {
            continue;
        }
        if let Some(id) = x.add(parent, name, dir) {
            x.graft(id, &tree);
            changed = true;
        }
    }
    if x.dead() > 50_000 {
        let small = x.compact();
        *x = small;
    }
    changed
}

/// Folder sistem, data program, dan paket kode. `top`: langsung di bawah huruf drive.
fn system_dir(name: &str, top: bool) -> bool {
    const TOP: [&str; 6] =
        ["Windows", "Program Files", "Program Files (x86)", "ProgramData", "Recovery", "PerfLogs"];
    const ANY: [&str; 5] =
        ["AppData", "System Volume Information", "node_modules", "__pycache__", "venv"];
    let is = |list: &[&str]| list.iter().any(|s| s.eq_ignore_ascii_case(name));
    name.starts_with(['.', '$']) || is(&ANY) || (top && is(&TOP))
}

/// Folder pintasan program (huruf kecil), satu-satunya yang didata di dalam folder sistem.
fn start_menus() -> &'static [String] {
    static MENUS: OnceLock<Vec<String>> = OnceLock::new();
    MENUS.get_or_init(|| {
        let at = |v| std::env::var(v).ok();
        let menu = |p: String| format!("{p}\\Microsoft\\Windows\\Start Menu").to_lowercase();
        [at("ProgramData"), at("APPDATA")].into_iter().flatten().map(menu).collect()
    })
}

/// Apakah `name` di dalam `folder` (yang sudah didata) perlu didata.
fn wanted(folder: &str, name: &str, dir: bool, menus: &[String]) -> bool {
    let leads = |path: &str| {
        menus.iter().any(|m| m.strip_prefix(path).is_some_and(|r| r.is_empty() || r.starts_with('\\')))
    };
    if !dir {
        // Folder yang hanya dilewati menuju Start Menu tidak didata isinya.
        return indexable(name) && !(leads(&folder.to_lowercase()) && inside_system(folder));
    }
    if leads(&format!("{folder}\\{name}").to_lowercase()) {
        return true;
    }
    let passing = menus.iter().any(|m| m.starts_with(&format!("{}\\", folder.to_lowercase())));
    !(passing && inside_system(folder)) && !system_dir(name, !folder.contains('\\'))
}

fn inside_system(folder: &str) -> bool {
    folder.split('\\').enumerate().any(|(i, part)| system_dir(part, i == 1))
}

fn calm() {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
    }
}

fn fixed_drives() -> Vec<String> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask >> i & 1 == 1)
        .map(|i| format!("{}:", (b'A' + i) as char))
        // DRIVE_FIXED: bukan flash disk, jaringan, atau CD.
        .filter(|d| unsafe { GetDriveTypeW(&HSTRING::from(format!("{d}\\"))) } == 3)
        .collect()
}

/// Folder yang menunggu dibaca, dan jumlah utas yang masih bekerja.
struct Queue {
    todo: Vec<(u32, String)>,
    busy: usize,
}

/// Pindai beberapa akar sekaligus. Akar berupa drive ("C:") atau folder.
fn scan(roots: &[String], progress: impl Fn(usize) + Sync) -> Index {
    let mut index = Index::default();
    let todo =
        roots.iter().filter_map(|r| Some((index.add(ROOT, r, true)?, r.clone()))).collect();
    let index = Mutex::new(index);
    let queue = Mutex::new(Queue { todo, busy: 0 });
    let wake = Condvar::new();
    let last = Mutex::new(Instant::now());
    std::thread::scope(|s| {
        for _ in 0..SCAN_THREADS {
            s.spawn(|| {
                calm();
                loop {
                    let Ok(mut q) = queue.lock() else { return };
                    let (id, path) = loop {
                        if let Some(next) = q.todo.pop() {
                            break next;
                        }
                        if q.busy == 0 {
                            wake.notify_all();
                            return;
                        }
                        let Ok(again) = wake.wait(q) else { return };
                        q = again;
                    };
                    q.busy += 1;
                    drop(q);
                    let list = read_folder(&path);
                    let mut found = Vec::new();
                    if let Ok(mut x) = index.lock() {
                        for (name, dir) in list {
                            if let (Some(child), true) = (x.add(id, &name, dir), dir) {
                                found.push((child, format!("{path}\\{name}")));
                            }
                        }
                        if let Ok(mut t) = last.try_lock() {
                            if t.elapsed() > Duration::from_millis(700) {
                                *t = Instant::now();
                                progress(x.count());
                            }
                        }
                    }
                    if let Ok(mut q) = queue.lock() {
                        q.busy -= 1;
                        q.todo.append(&mut found);
                        wake.notify_all();
                    }
                }
            });
        }
    });
    let mut index = index.into_inner().unwrap_or_default();
    index.shrink();
    index
}

/// Isi folder: (nama, apakah folder yang perlu dimasuki). Folder terlarang dianggap kosong.
fn read_folder(path: &str) -> Vec<(String, bool)> {
    let Ok(list) = std::fs::read_dir(format!("{path}\\")) else { return Vec::new() };
    list.flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            // Tautan dan junction tidak dimasuki: isinya sudah terindeks di tempat asli.
            let dir = e.file_type().is_ok_and(|t| t.is_dir());
            wanted(path, &name, dir, start_menus()).then_some((name, dir))
        })
        .collect()
}

/// Kirim setiap perubahan nama di sebuah drive, tanpa hak administrator.
fn watch(drive: &str, tx: &Sender<Change>) {
    let open = unsafe {
        CreateFileW(
            &HSTRING::from(format!("{drive}\\")),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    };
    let Ok(handle) = open else { return };
    // u32 agar rata 4 byte seperti yang diminta Windows.
    let mut buf = vec![0u32; 16 * 1024];
    let mut seen = HashSet::new();
    while let Ok(size) = unsafe { next_changes(handle, &mut buf) } {
        if size == 0 {
            if tx.send(Change::Lost).is_err() {
                break;
            }
            continue;
        }
        seen.clear();
        let bytes: Vec<u8> = buf[..(size as usize).div_ceil(4)].iter().flat_map(|w| w.to_le_bytes()).collect();
        let word = |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize;
        // FILE_NOTIFY_INFORMATION: jarak ke entri berikut, jenis, panjang nama, nama UTF-16.
        let mut at = 0;
        while at + 12 <= bytes.len() {
            let (next, len) = (word(at), word(at + 8));
            let Some(raw) = bytes.get(at + 12..at + 12 + len) else { break };
            let wide: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            seen.insert(String::from_utf16_lossy(&wide));
            if next == 0 {
                break;
            }
            at += next;
        }
        if seen.drain().any(|p| tx.send(Change::Path(format!("{drive}\\{p}"))).is_err()) {
            break;
        }
    }
    let _ = unsafe { CloseHandle(handle) };
}

unsafe fn next_changes(handle: HANDLE, buf: &mut [u32]) -> windows::core::Result<u32> {
    let mut size = 0;
    let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME;
    let bytes = std::mem::size_of_val(buf) as u32;
    ReadDirectoryChangesW(handle, buf.as_mut_ptr().cast(), bytes, true, what, Some(&mut size), None, None)?;
    Ok(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_sistem_dilewati_kecuali_start_menu() {
        let menus = [r"c:\programdata\microsoft\windows\start menu".to_string()];
        let ok = |folder, name, dir| wanted(folder, name, dir, &menus);
        assert!(ok(r"C:", "Kantor", true) && ok(r"C:\Kantor", "Windows", true));
        assert!(ok(r"C:\Kantor", "a.pdf", false) && !ok(r"C:\Kantor", "a.dll", false));
        for (folder, name) in [("C:", "Windows"), (r"C:\Users\A", "AppData"), (r"D:\web", "node_modules"), (r"D:\web", ".git")] {
            assert!(!ok(folder, name, true), "{name}");
        }
        assert!(ok("C:", "ProgramData", true) && ok(r"C:\ProgramData", "Microsoft", true));
        assert!(!ok(r"C:\ProgramData", "Lain", true) && !ok(r"C:\ProgramData", "a.pdf", false));
        let menu = r"C:\ProgramData\Microsoft\Windows\Start Menu";
        assert!(ok(menu, "Programs", true) && ok(&format!(r"{menu}\Programs"), "Word.lnk", false));
    }

    #[test]
    fn mengikuti_perubahan_di_disk() {
        let root = std::env::temp_dir().join(format!("rex-notch-uji-{}", std::process::id()));
        std::fs::create_dir_all(root.join("a\\b")).unwrap();
        std::fs::write(root.join("a\\b\\satu.txt"), "").unwrap();
        let top = root.to_string_lossy().into_owned();
        // Akar uji berupa satu nama tanpa garis miring, seperti huruf drive.
        let find = |x: &Shared, q: &str| x.read().unwrap().search(&Query::new(q, ""), 9, 1).1;
        let mut x = Index::default();
        let mut at = ROOT;
        for part in top.split('\\') {
            at = x.add(at, part, true).unwrap();
        }
        x.graft(at, &scan(&[top.clone()], |_| ()));
        let x: Shared = Arc::new(RwLock::new(x));
        assert_eq!(find(&x, "satu.txt"), 1);

        // Folder dipindah: isinya ikut, yang lama hilang.
        std::fs::rename(root.join("a"), root.join("c")).unwrap();
        std::fs::write(root.join("dua.txt"), "").unwrap();
        let paths = ["a", "c", "dua.txt", "sementara.tmp"].map(|p| format!("{top}\\{p}"));
        assert!(apply(&x, &paths.into_iter().collect()));
        assert_eq!((find(&x, "satu.txt"), find(&x, "dua.txt"), find(&x, "sementara")), (1, 1, 0));
        assert_eq!((find(&x, "c/b/satu"), find(&x, "a/b/satu")), (1, 0));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
