//! Menanam ikon ke exe dengan menulis berkas .res sendiri, tanpa rc.exe/windres.
use std::{env, fs, path::Path};

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;

fn resource(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes()); // ukuran header
    for v in [0xffff, kind, 0xffff, id] {
        out.extend(v.to_le_bytes());
    }
    out.extend([0; 4]); // DataVersion
    out.extend(0x1030u16.to_le_bytes()); // MOVEABLE | PURE | DISCARDABLE
    out.extend([0; 10]); // bahasa, versi, karakteristik
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
}

fn main() {
    println!("cargo:rerun-if-changed=assets/logo.ico");
    println!("cargo:rerun-if-changed=build.rs");
    let ico = fs::read("assets/logo.ico").expect("assets/logo.ico");
    let count = u16::from_le_bytes([ico[4], ico[5]]);

    let mut res = Vec::new();
    // Entri kosong wajib di awal berkas .res 32-bit.
    res.extend([0, 0, 0, 0, 32, 0, 0, 0, 0xff, 0xff, 0, 0, 0xff, 0xff, 0, 0]);
    res.extend([0; 16]);

    let mut group = ico[..6].to_vec();
    for i in 0..count {
        let e = &ico[6 + 16 * i as usize..][..16];
        let word = |at: usize| u32::from_le_bytes(e[at..at + 4].try_into().unwrap()) as usize;
        let id = i + 1;
        resource(&mut res, RT_ICON, id, &ico[word(12)..][..word(8)]);
        group.extend(&e[..12]);
        group.extend(id.to_le_bytes());
    }
    resource(&mut res, RT_GROUP_ICON, 1, &group);

    let path = Path::new(&env::var("OUT_DIR").unwrap()).join("logo.res");
    fs::write(&path, res).unwrap();
    println!("cargo:rustc-link-arg-bins={}", path.display());
}
