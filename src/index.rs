//! Indeks nama berkas di memori dan pencariannya. Tidak menyentuh disk.
//!
//! Induk selalu punya nomor lebih kecil dari anaknya; beberapa langkah di bawah
//! mengandalkan ini agar cukup sekali jalan dari awal ke akhir.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, DefaultHasher, Hash, Hasher};

pub const ROOT: u32 = u32::MAX;
const DIR: u8 = 1;
const DEAD: u8 = 2;
const MAGIC: &[u8; 8] = b"REXIDX01";

#[derive(Default, Clone)]
pub struct Index {
    parent: Vec<u32>,
    start: Vec<u32>,
    len: Vec<u16>,
    flags: Vec<u8>,
    names: Vec<u8>,
    dirs: HashMap<(u32, u64), u32, BuildHasherDefault<DefaultHasher>>,
    dead: usize,
}

/// Nama berkas Windows tidak membedakan huruf besar dan kecil.
fn key(name: &str) -> u64 {
    let mut h = DefaultHasher::new();
    name.to_lowercase().hash(&mut h);
    h.finish()
}

impl Index {
    /// Lepaskan ruang cadangan sisa pengisian.
    pub fn shrink(&mut self) {
        self.parent.shrink_to_fit();
        self.start.shrink_to_fit();
        self.len.shrink_to_fit();
        self.flags.shrink_to_fit();
        self.names.shrink_to_fit();
        self.dirs.shrink_to_fit();
    }

    pub fn count(&self) -> usize {
        self.parent.len() - self.dead
    }

    pub fn dead(&self) -> usize {
        self.dead
    }

    fn name(&self, id: usize) -> &[u8] {
        let s = self.start[id] as usize;
        &self.names[s..s + self.len[id] as usize]
    }

    pub fn is_dir(&self, id: u32) -> bool {
        self.flags[id as usize] & DIR != 0
    }

    /// None bila indeks penuh (nama melebihi 4 GB).
    pub fn add(&mut self, parent: u32, name: &str, dir: bool) -> Option<u32> {
        let id = u32::try_from(self.parent.len()).ok().filter(|i| *i != ROOT)?;
        let start = u32::try_from(self.names.len()).ok()?;
        let len = u16::try_from(name.len()).ok()?;
        self.parent.push(parent);
        self.start.push(start);
        self.len.push(len);
        self.flags.push(if dir { DIR } else { 0 });
        self.names.extend_from_slice(name.as_bytes());
        if dir {
            self.dirs.insert((parent, key(name)), id);
        }
        Some(id)
    }

    /// Tempelkan isi hasil pindai sebuah folder (akarnya entri 0) ke entri `at`.
    pub fn graft(&mut self, at: u32, tree: &Index) {
        let mut map = vec![at; tree.parent.len()];
        for id in 1..tree.parent.len() {
            let name = String::from_utf8_lossy(tree.name(id));
            let parent = map[tree.parent[id] as usize];
            match self.add(parent, &name, tree.flags[id] & DIR != 0) {
                Some(new) => map[id] = new,
                None => return,
            }
        }
    }

    pub fn path(&self, id: u32) -> String {
        let mut buf = Vec::new();
        self.path_into(id, &mut buf);
        String::from_utf8_lossy(&buf).into_owned()
    }

    fn path_into(&self, id: u32, buf: &mut Vec<u8>) {
        let mut chain = [0u32; 128];
        let (mut n, mut at) = (0, id);
        while at != ROOT && n < chain.len() {
            chain[n] = at;
            n += 1;
            at = self.parent[at as usize];
        }
        buf.clear();
        for (i, id) in chain[..n].iter().rev().enumerate() {
            if i > 0 {
                buf.push(b'\\');
            }
            buf.extend_from_slice(self.name(*id as usize));
        }
    }

    /// Nomor folder untuk path seperti `C:\Data`.
    pub fn find_dir(&self, path: &str) -> Option<u32> {
        path.split('\\').filter(|p| !p.is_empty()).try_fold(ROOT, |at, part| {
            let id = *self.dirs.get(&(at, key(part)))?;
            (self.flags[id as usize] & DEAD == 0).then_some(id)
        })
    }

    /// Dari daftar (folder, nama), kembalikan yang sudah ada di indeks beserta nomornya.
    pub fn lookup(&self, wanted: &[(u32, &str)]) -> HashMap<usize, u32> {
        let parents: HashSet<u32> = wanted.iter().map(|w| w.0).collect();
        let keys: HashMap<(u32, u64), usize> =
            wanted.iter().enumerate().map(|(i, w)| ((w.0, key(w.1)), i)).collect();
        let mut found = HashMap::new();
        // Penyaring murah lebih dulu: sebagian besar entri gugur tanpa menghitung hash.
        let mut maybe = [false; 1024];
        parents.iter().for_each(|p| maybe[*p as usize % 1024] = true);
        for id in 0..self.parent.len() {
            let p = self.parent[id];
            if maybe[p as usize % 1024] && self.flags[id] & DEAD == 0 && parents.contains(&p) {
                let name = String::from_utf8_lossy(self.name(id));
                if let Some(i) = keys.get(&(p, key(&name))) {
                    found.insert(*i, id as u32);
                }
            }
        }
        found
    }

    /// Hapus entri beserta seluruh isinya.
    pub fn remove(&mut self, ids: &[u32]) {
        let Some(first) = ids.iter().min() else { return };
        for id in ids {
            self.kill(*id as usize);
        }
        if ids.iter().any(|id| self.is_dir(*id)) {
            for id in *first as usize..self.parent.len() {
                let p = self.parent[id];
                if p != ROOT && self.flags[p as usize] & DEAD != 0 {
                    self.kill(id);
                }
            }
        }
    }

    fn kill(&mut self, id: usize) {
        if self.flags[id] & DEAD == 0 {
            self.flags[id] |= DEAD;
            self.dead += 1;
        }
    }

    /// Salinan tanpa entri yang sudah dihapus.
    pub fn compact(&self) -> Index {
        let mut out = Index::default();
        let mut map = vec![ROOT; self.parent.len()];
        for id in 0..self.parent.len() {
            if self.flags[id] & DEAD == 0 {
                let p = self.parent[id];
                let parent = if p == ROOT { ROOT } else { map[p as usize] };
                let name = String::from_utf8_lossy(self.name(id));
                if let Some(new) = out.add(parent, &name, self.flags[id] & DIR != 0) {
                    map[id] = new;
                }
            }
        }
        out
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let n = self.parent.len();
        let mut out = Vec::with_capacity(24 + n * 7 + self.names.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&(n as u64).to_le_bytes());
        out.extend_from_slice(&(self.names.len() as u64).to_le_bytes());
        self.parent.iter().for_each(|v| out.extend_from_slice(&v.to_le_bytes()));
        self.len.iter().for_each(|v| out.extend_from_slice(&v.to_le_bytes()));
        out.extend_from_slice(&self.flags);
        out.extend_from_slice(&self.names);
        out
    }

    /// None bila berkasnya rusak; pemanggil lalu memindai ulang dari disk.
    pub fn from_bytes(b: &[u8]) -> Option<Index> {
        let word = |at: usize| Some(u64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?) as usize);
        if b.get(..8)? != MAGIC {
            return None;
        }
        let (n, size) = (word(8)?, word(16)?);
        if n > b.len() || b.len() != 24 + n * 7 + size {
            return None;
        }
        let (lens, flags) = (24 + n * 4, 24 + n * 6);
        let names = 24 + n * 7;
        let mut out = Index::default();
        let mut at = 0;
        for i in 0..n {
            let parent = u32::from_le_bytes(b[24 + i * 4..28 + i * 4].try_into().ok()?);
            let len = u16::from_le_bytes(b[lens + i * 2..lens + i * 2 + 2].try_into().ok()?) as usize;
            if (parent != ROOT && parent as usize >= i) || at + len > size {
                return None;
            }
            let name = std::str::from_utf8(&b[names + at..names + at + len]).ok()?;
            out.add(parent, name, b[flags + i] & DIR != 0)?;
            if b[flags + i] & DEAD != 0 {
                out.kill(i);
            }
            at += len;
        }
        Some(out)
    }

    /// (nomor entri terbaik lebih dulu, jumlah seluruh yang cocok)
    pub fn search(&self, query: &Query, limit: usize, threads: usize) -> (Vec<u32>, usize) {
        let n = self.parent.len();
        if query.is_empty() || n == 0 {
            return (Vec::new(), 0);
        }
        let size = n.div_ceil(threads.max(1));
        let parts: Vec<(Vec<(u32, u32)>, usize)> = std::thread::scope(|s| {
            let jobs: Vec<_> = (0..n)
                .step_by(size)
                .map(|from| s.spawn(move || self.scan(query, from..(from + size).min(n), limit)))
                .collect();
            jobs.into_iter().filter_map(|j| j.join().ok()).collect()
        });
        let total = parts.iter().map(|p| p.1).sum();
        let mut best: Vec<(u32, u32)> = parts.into_iter().flat_map(|p| p.0).collect();
        best.sort_unstable();
        best.truncate(limit);
        (best.into_iter().map(|b| b.1).collect(), total)
    }

    fn scan(&self, q: &Query, range: std::ops::Range<usize>, limit: usize) -> (Vec<(u32, u32)>, usize) {
        let mut best: Vec<(u32, u32)> = Vec::new();
        let (mut total, mut path) = (0, Vec::new());
        for id in range {
            let flags = self.flags[id];
            if flags & DEAD != 0 {
                continue;
            }
            let name = self.name(id);
            if !q.terms.iter().all(|t| t.path || find(name, &t.text).is_some() != t.not)
                || !q.kind.accepts(name, flags & DIR != 0)
            {
                continue;
            }
            if q.terms.iter().any(|t| t.path) {
                self.path_into(id as u32, &mut path);
                if !q.terms.iter().all(|t| !t.path || find(&path, &t.text).is_some() != t.not) {
                    continue;
                }
            }
            total += 1;
            best.push((score(name, q), id as u32));
            // Pangkas berkala: hanya yang terbaik yang perlu disimpan.
            if best.len() >= limit * 16 {
                best.select_nth_unstable(limit);
                best.truncate(limit);
            }
        }
        (best, total)
    }
}

/// Makin kecil makin atas: cocok persis, awalan, awal kata, lalu sisanya.
fn score(name: &[u8], q: &Query) -> u32 {
    let place = match q.terms.iter().find(|t| !t.path && !t.not) {
        None => 0,
        Some(t) => match find(name, &t.text) {
            Some(0) if name.len() == t.text.len() || name.get(t.text.len()) == Some(&b'.') => 0,
            Some(0) => 1,
            Some(i) if !name[i - 1].is_ascii_alphanumeric() => 2,
            _ => 3,
        },
    };
    place << 16 | name.len() as u32
}

/// Cari `needle` (sudah huruf kecil) tanpa membedakan huruf besar dan kecil.
fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if !needle.is_ascii() {
        // Huruf beraksen jarang; jalur lambat sudah cukup.
        let low = String::from_utf8_lossy(hay).to_lowercase();
        return low.find(std::str::from_utf8(needle).ok()?).map(|i| i.min(hay.len()));
    }
    let first = *needle.first()?;
    let last = hay.len().checked_sub(needle.len())?;
    (0..=last).find(|&i| {
        hay[i].to_ascii_lowercase() == first
            && hay[i + 1..i + needle.len()].eq_ignore_ascii_case(&needle[1..])
    })
}

struct Term {
    text: Vec<u8>,
    not: bool,
    /// Mengandung garis miring: dicocokkan ke seluruh path.
    path: bool,
}

pub struct Query {
    terms: Vec<Term>,
    kind: Kind,
}

impl Query {
    pub fn new(text: &str, kind: &str) -> Query {
        let terms = text
            .to_lowercase()
            .split_whitespace()
            .filter_map(|w| {
                let (not, w) = w.strip_prefix('!').map_or((false, w), |r| (true, r));
                let path = w.contains(['/', '\\']);
                (!w.is_empty()).then(|| Term { text: w.replace('/', "\\").into_bytes(), not, path })
            })
            .collect();
        Query { terms, kind: Kind::new(kind) }
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }
}

const DOC: &[&str] = &[
    "pdf", "doc", "docx", "docm", "dot", "dotx", "xls", "xlsx", "xlsm", "xlsb", "ppt", "pptx", "ppsx",
    "odt", "ods", "odp", "rtf", "txt", "csv", "md", "epub", "pub", "vsd", "vsdx", "mpp", "one",
];
const IMAGE: &[&str] = &[
    "jpg", "jpeg", "jfif", "png", "gif", "webp", "avif", "bmp", "svg", "heic", "tif", "tiff", "raw",
    "dng", "cr2", "cr3", "nef", "arw", "psd", "ai", "eps", "cdr",
];
const MEDIA: &[&str] = &[
    "mp4", "mkv", "mov", "avi", "webm", "wmv", "m4v", "3gp", "mpg", "mpeg", "mp3", "wav", "m4a",
    "flac", "ogg", "opus", "aac", "wma", "amr",
];
const ARCHIVE: &[&str] = &["zip", "rar", "7z", "tar", "gz", "iso"];
/// Pintasan program, bukan programnya.
const APP: &[&str] = &["lnk", "appref-ms"];

/// Hanya jenis berkas yang dicari orang; DLL, kode, dan berkas sistem tidak didata.
pub fn indexable(name: &str) -> bool {
    [DOC, IMAGE, MEDIA, ARCHIVE, APP].iter().any(|list| has_ext(name.as_bytes(), list))
}

fn has_ext(name: &[u8], list: &[&str]) -> bool {
    let mut parts = name.rsplitn(2, |b| *b == b'.');
    let ext = parts.next().unwrap_or_default();
    parts.next().is_some() && list.iter().any(|e| ext.eq_ignore_ascii_case(e.as_bytes()))
}

enum Kind {
    All,
    Dir,
    Ext(&'static [&'static str]),
}

impl Kind {
    fn new(name: &str) -> Kind {
        match name {
            "dir" => Kind::Dir,
            "doc" => Kind::Ext(DOC),
            "image" => Kind::Ext(IMAGE),
            "media" => Kind::Ext(MEDIA),
            "archive" => Kind::Ext(ARCHIVE),
            "app" => Kind::Ext(APP),
            _ => Kind::All,
        }
    }

    fn accepts(&self, name: &[u8], dir: bool) -> bool {
        match self {
            Kind::All => true,
            Kind::Dir => dir,
            Kind::Ext(list) => !dir && has_ext(name, list),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Index {
        let mut x = Index::default();
        let c = x.add(ROOT, "C:", true).unwrap();
        let kantor = x.add(c, "Kantor", true).unwrap();
        x.add(kantor, "Laporan Akhir.PDF", false);
        x.add(kantor, "laporan draf.pdf", false);
        x.add(kantor, "Résumé.docx", false);
        let win = x.add(c, "Windows", true).unwrap();
        x.add(win, "laporan.pdf", false);
        x
    }

    fn names(x: &Index, q: &str, kind: &str) -> Vec<String> {
        x.search(&Query::new(q, kind), 10, 2).0.into_iter().map(|i| x.path(i)).collect()
    }

    #[test]
    fn sintaks_sama_dengan_mac_everything() {
        let x = sample();
        assert_eq!(names(&x, "laporan pdf", "").len(), 3);
        assert_eq!(names(&x, "LAPORAN !draf !/windows/", ""), [r"C:\Kantor\Laporan Akhir.PDF"]);
        assert_eq!(names(&x, "kantor/laporan", "").len(), 2);
        assert_eq!(names(&x, "résumé", ""), [r"C:\Kantor\Résumé.docx"]);
        assert_eq!(names(&x, "RÉSUMÉ", "doc").len(), 1);
        assert_eq!(names(&x, "a", "dir").len(), 1);
        assert!(names(&x, "   ", "").is_empty());
        assert!(names(&x, "!", "").is_empty());
    }

    #[test]
    fn urutan_dan_jenis() {
        let mut x = sample();
        let c = x.find_dir("C:").unwrap();
        x.add(c, "arsip laporan.pdf", false);
        assert_eq!(names(&x, "laporan", "")[0], r"C:\Windows\laporan.pdf");
        assert_eq!(names(&x, "laporan", "").last().unwrap(), r"C:\arsip laporan.pdf");
        assert!(["a.PDF", "foto.jpeg", "Word.lnk", "b.tar.gz"].iter().all(|n| indexable(n)));
        assert!(!["a.dll", "main.rs", "pdf", "setup.exe", ""].iter().any(|n| indexable(n)));
    }

    #[test]
    fn hapus_folder_beserta_isinya_lalu_padatkan() {
        let mut x = sample();
        let id = x.find_dir(r"c:\KANTOR").unwrap();
        x.remove(&[id]);
        assert_eq!((x.count(), names(&x, "laporan", "").len()), (3, 1));
        assert!(x.find_dir(r"C:\Kantor").is_none());
        let y = x.compact();
        assert_eq!((y.count(), y.dead()), (3, 0));
        assert_eq!(names(&y, "laporan", ""), [r"C:\Windows\laporan.pdf"]);
    }

    #[test]
    fn lookup_menemukan_yang_ada_saja() {
        let x = sample();
        let d = x.find_dir(r"C:\Kantor").unwrap();
        let got = x.lookup(&[(d, "LAPORAN AKHIR.pdf"), (d, "baru.txt")]);
        assert_eq!(got.len(), 1);
        assert_eq!(x.path(got[&0]), r"C:\Kantor\Laporan Akhir.PDF");
    }

    #[test]
    fn simpan_muat_dan_berkas_rusak() {
        let x = sample();
        let mut b = x.to_bytes();
        let y = Index::from_bytes(&b).unwrap();
        assert_eq!(names(&y, "laporan", ""), names(&x, "laporan", ""));
        assert!(Index::from_bytes(&b[..b.len() - 1]).is_none());
        assert!(Index::from_bytes(b"").is_none());
        b[24 + 4] = 9; // induk menunjuk ke entri sesudahnya
        assert!(Index::from_bytes(&b).is_none());
    }
}
