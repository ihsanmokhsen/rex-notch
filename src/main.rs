//! Rex Notch: satu poni bermata di tengah atas tiap monitor; UI-nya (ui/) dirender WebView2.
//!
//! Tiap monitor punya jendela dan halaman sendiri. Halaman pertama adalah pemimpin:
//! hanya ia yang memicu pengingat. Simpanan satu halaman diteruskan ke yang lain.
//!
//! Pembagian tugas: Rust mengurus jendela, posisi kursor, berkas data, tray, dan
//! autostart. JavaScript mengurus tampilan dan seluruh logika fitur.
//!
//! Aturan peminjaman: `APP` tidak boleh sedang dipinjam saat memanggil API yang
//! bisa memompa pesan (WebView2, SetForegroundWindow, ShowWindow, DestroyWindow).
#![windows_subsystem = "windows"]

mod clip;
mod files;
mod finder;
mod gaze;
mod index;
mod volume;

use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Instant;

use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::core::{w, Interface, Result, BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Dwm::*, Gdi::*};
use windows::Win32::System::{
    Com::*,
    DataExchange::AddClipboardFormatListener,
    Ole::OleInitialize,
    LibraryLoader::GetModuleHandleW, Registry::*, SystemInformation::GetTickCount,
    Threading::CreateMutexW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetLastInputInfo, RegisterHotKey, LASTINPUTINFO, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
};
use windows::Win32::UI::{HiDpi::*, Shell::*, WindowsAndMessaging::*};

use gaze::{Gaze, Tuck};

const PAGE: &str = concat!(
    "<!doctype html><html lang=id><meta charset=utf-8><style>",
    include_str!("../ui/style.css"),
    "</style>",
    include_str!("../ui/body.html"),
    "<script>",
    include_str!("../ui/logic.js"),
    "</script><script>",
    include_str!("../ui/app.js"),
    "</script></html>"
);

/// Jendela tersembunyi pemilik timer, tray, dan perubahan monitor.
const CLASS: PCWSTR = w!("RexNotch");
const VIEW_CLASS: PCWSTR = w!("RexNotchView");
/// Ukuran panggung dalam piksel CSS; sama dengan viewBox SVG di ui/body.html.
const STAGE_W: f64 = 960.0;
const STAGE_H: f64 = 500.0;

const T_CURSOR: usize = 1;
const T_FULLSCREEN: usize = 2;
const T_QUIT: usize = 3;
const T_MONITORS: usize = 4;
const T_CLIP: usize = 5;
/// Kursor dibaca tiap ~40 ms saat bergerak, melambat saat diam.
const POLL_FAST: u32 = 40;
const POLL_SLOW: u32 = 120;
const POLL_HIDDEN: u32 = 1000;
const STILL_TICKS: u32 = 30;

const WM_TRAY: u32 = WM_APP + 1;
const WM_OPEN: u32 = WM_APP + 2;
/// wparam = 1 untuk folder, 0 untuk berkas; lparam = jendela mata yang meminta.
const WM_PICK: u32 = WM_APP + 3;
/// Dari utas lain: lparam = Box<(perintah, isi)>.
const WM_TEXT: u32 = WM_APP + 4;
/// wparam = 1 bila perangkat suara berganti, 0 bila volumenya berubah.
const WM_VOLUME: u32 = WM_APP + 5;
/// lparam = Box<(jendela, lokasi berkas)>.
const WM_DRAG: u32 = WM_APP + 6;
/// Pemisah daftar lokasi berkas dalam pesan.
const SEP: char = '\u{1f}';
/// Mata mengantuk setelah komputer tidak disentuh selama ini.
const SLEEPY_AFTER_MS: u32 = 5 * 60 * 1000;
const MENU_OPEN: usize = 1;
const MENU_QUIT: usize = 2;

const BROWSER_ARGS: &str = concat!(
    // Pengingat harus tepat waktu walau island sedang disembunyikan.
    "--disable-background-timer-throttling --disable-renderer-backgrounding ",
    // Bunyi pengingat diputar tanpa klik lebih dulu.
    "--autoplay-policy=no-user-gesture-required ",
    "--disable-features=CalculateNativeWinOcclusion,Translate,msEdgeShoppingUI,msWebOOUI,msPdfOOUI"
);

/// Satu mata di satu monitor.
#[derive(Default)]
struct View {
    hwnd: HWND,
    ctl: Option<ICoreWebView2Controller>,
    web: Option<ICoreWebView2>,
    /// Garis luar poni dalam piksel CSS; di luar ini klik tembus ke bawah.
    outline: Vec<(f64, f64)>,
    monitor: RECT,
    origin: (i32, i32),
    scale: f64,
    gaze: Option<Gaze>,
    /// Aplikasi layar penuh yang sedang menutupi monitor ini.
    full: HWND,
    /// Disembunyikan karena ada aplikasi layar penuh di monitor ini.
    hidden: bool,
    /// Pengingat sedang tampil: tetap terlihat walau layar penuh.
    alerting: bool,
    /// Kursor sedang di monitor lain; halaman menggeser poninya keluar.
    away: Option<bool>,
    tuck: Tuck,
    /// Terakhir dikabarkan ke halaman: sedang menyingkir.
    tucked: Option<bool>,
    /// Sudah menyimpan dan siap ditutup.
    done: bool,
}

#[derive(Default)]
struct App {
    hwnd: HWND,
    env: Option<ICoreWebView2Environment>,
    /// Urut dari monitor utama; yang pertama adalah pemimpin.
    views: Vec<View>,
    /// Setelan: menyingkir selama ada jendela di belakang poni.
    auto_tuck: bool,
    /// Setelan: sembunyi saat ada aplikasi layar penuh.
    hide_full: bool,
    cursor: (i32, i32),
    still: u32,
    poll: u32,
    /// Jendela aktif pada detak sebelumnya.
    front: HWND,
    /// Jendela terakhir yang aktif sebelum island, untuk mengembalikan fokus.
    previous: HWND,
    volume: Option<volume::Volume>,
    sleepy: bool,
    finder: Option<finder::Finder>,
    /// Ctrl+Alt+F berhasil dipesan (tidak dipakai aplikasi lain).
    hotkey: bool,
    clips: clip::History,
    /// Riwayat clipboard dinyalakan di Setelan.
    clip_on: bool,
}

impl App {
    fn view(&mut self, hwnd: HWND) -> Option<&mut View> {
        self.views.iter_mut().find(|v| v.hwnd == hwnd)
    }
}

/// Jendela utama, untuk dikabari dari utas lain.
static MAIN: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static APP: RefCell<App> = RefCell::new(App::default());
}

fn app<R>(f: impl FnOnce(&mut App) -> R) -> R {
    APP.with(|a| f(&mut a.borrow_mut()))
}

/// Data disimpan di samping exe agar mudah dicadangkan dan dipindahkan.
fn data_dir() -> PathBuf {
    let mut dir = std::env::current_exe().unwrap_or_default();
    dir.pop();
    dir.join("data")
}

fn data_file() -> PathBuf {
    data_dir().join("rex-notch.json")
}

fn save(text: &str) -> std::io::Result<()> {
    // Tulis ke berkas sementara dulu supaya data lama utuh kalau listrik padam.
    let tmp = data_dir().join("rex-notch.tmp");
    std::fs::create_dir_all(data_dir())?;
    let mut f = std::fs::File::create(&tmp)?;
    std::io::Write::write_all(&mut f, text.as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, data_file())
}

fn send(hwnd: HWND, cmd: &str, body: &str) {
    if let Some(web) = app(|a| a.view(hwnd).and_then(|v| v.web.clone())) {
        unsafe {
            let _ = web.PostWebMessageAsString(&HSTRING::from(format!("{cmd}\n{body}")));
        }
    }
}

fn send_all(except: Option<HWND>, cmd: &str, body: &str) {
    for hwnd in app(|a| a.views.iter().map(|v| v.hwnd).collect::<Vec<_>>()) {
        if Some(hwnd) != except {
            send(hwnd, cmd, body);
        }
    }
}

fn fatal(text: &str) -> ! {
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), w!("Rex Notch"), MB_ICONERROR);
    }
    std::process::exit(1)
}

// ---------- Jendela ----------

/// Semua monitor, yang utama lebih dulu.
fn monitors() -> Vec<(RECT, f64)> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        (*(out.0 as *mut Vec<HMONITOR>)).push(m);
        BOOL(1)
    }
    let mut found: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut found as isize));
    }
    let mut list: Vec<(bool, RECT, f64)> = found
        .into_iter()
        .filter_map(|m| unsafe {
            let mut info =
                MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let (mut dpi, mut y) = (96, 96);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dpi, &mut y);
            GetMonitorInfoW(m, &mut info)
                .as_bool()
                .then_some((info.dwFlags & 1 == 0, info.rcMonitor, dpi as f64 / 96.0))
        })
        .collect();
    list.sort_by_key(|&(other, r, _)| (other, r.left, r.top));
    list.into_iter().map(|(_, r, s)| (r, s)).collect()
}

/// Samakan jumlah mata dengan jumlah monitor, lalu tempatkan ulang semuanya.
fn sync_monitors() {
    let list = monitors();
    // Kosong sesaat ketika layar dicabut atau komputer bangun: tunggu kabar berikutnya.
    if list.is_empty() || app(|a| a.env.is_none()) {
        return;
    }
    let extra = app(|a| {
        let keep = list.len().min(a.views.len());
        a.views.split_off(keep)
    });
    for v in extra {
        unsafe {
            if let Some(ctl) = v.ctl {
                let _ = ctl.Close();
            }
            let _ = DestroyWindow(v.hwnd);
        }
    }
    for (i, (monitor, scale)) in list.into_iter().enumerate() {
        let known = app(|a| a.views.get(i).map(|v| v.hwnd));
        let hwnd = match known {
            Some(h) => h,
            None => match create_view() {
                Ok(h) => h,
                Err(e) => fatal(&format!("Jendela gagal dibuat: {}", e.message())),
            },
        };
        app(|a| {
            if let Some(v) = a.view(hwnd) {
                v.monitor = monitor;
                v.scale = scale;
            }
        });
        layout(hwnd);
        if known.is_none() {
            load_page(hwnd);
        }
    }
}

/// Tempatkan jendela di tengah atas monitornya, lalu samakan ukuran WebView.
fn layout(hwnd: HWND) {
    let Some((x, y, w, h, ctl)) = app(|a| {
        let v = a.view(hwnd)?;
        let (w, h) = ((STAGE_W * v.scale).round() as i32, (STAGE_H * v.scale).round() as i32);
        let x = v.monitor.left + (v.monitor.right - v.monitor.left - w) / 2;
        v.origin = (x, v.monitor.top);
        Some((x, v.monitor.top, w, h, v.ctl.clone()))
    }) else {
        return;
    };
    unsafe {
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
        if let Some(ctl) = ctl {
            let _ = ctl.SetBounds(RECT { left: 0, top: 0, right: w, bottom: h });
        }
    }
    apply_outline(hwnd);
}

/// Batasi jendela ke garis luar poni, sehingga area lain tetap bisa diklik.
fn apply_outline(hwnd: HWND) {
    let points: Vec<POINT> = app(|a| {
        let Some(v) = a.view(hwnd) else { return Vec::new() };
        let px = |n: f64| (n * v.scale).round() as i32;
        v.outline.iter().map(|&(x, y)| POINT { x: px(x), y: px(y) }).collect()
    });
    unsafe {
        // Tanpa garis luar (poni sedang di monitor lain) seluruh jendela tembus klik.
        let rgn = if points.len() > 2 {
            CreatePolygonRgn(&points, WINDING)
        } else {
            CreateRectRgn(0, 0, 0, 0)
        };
        SetWindowRgn(hwnd, Some(rgn), true);
    }
}

fn set_poll(ms: u32) {
    let hwnd = app(|a| (std::mem::replace(&mut a.poll, ms) != ms).then_some(a.hwnd));
    if let Some(hwnd) = hwnd {
        unsafe { SetTimer(Some(hwnd), T_CURSOR, ms, None) };
    }
}

fn poll_cursor() {
    let mut p = POINT::default();
    let fg = unsafe {
        // Gagal saat layar terkunci; coba lagi pada detak berikutnya.
        if GetCursorPos(&mut p).is_err() {
            return set_poll(POLL_HIDDEN);
        }
        GetForegroundWindow()
    };
    if app(|a| std::mem::replace(&mut a.front, fg) != fg) {
        check_covered();
    }
    let (next, moved, poll) = app(|a| {
        if !fg.is_invalid() && fg != a.hwnd && a.view(fg).is_none() {
            a.previous = fg;
        }
        a.still = if a.cursor == (p.x, p.y) { a.still.saturating_add(1) } else { 0 };
        a.cursor = (p.x, p.y);
        let (mut next, mut moved) = (Vec::new(), Vec::new());
        for v in a.views.iter_mut().filter(|v| v.web.is_some() && !v.hidden) {
            let x = (p.x - v.origin.0) as f64 / v.scale;
            let y = (p.y - v.origin.1) as f64 / v.scale;
            let m = &v.monitor;
            let here = (m.left..m.right).contains(&p.x) && (m.top..m.bottom).contains(&p.y);
            if v.away.replace(!here) != Some(!here) {
                moved.push((v.hwnd, "away", !here));
            }
            let over = gaze::inside(&v.outline, x, y);
            let tucked = v.tuck.update(here.then_some((x - STAGE_W / 2.0, y)), over, Instant::now());
            if v.tucked.replace(tucked) != Some(tucked) {
                moved.push((v.hwnd, "tuck", tucked));
            }
            // Mata di monitor yang tidak dipakai cukup bergerak kasar.
            let step = if here && !tucked { 1.0 } else { 4.0 };
            let g = gaze::look(x - STAGE_W / 2.0, y, step, over);
            // Kirim hanya kalau tatapan benar-benar berubah.
            if v.gaze.replace(g) != Some(g) {
                next.push((v.hwnd, g));
            }
        }
        let poll = match (a.views.iter().all(|v| v.hidden), a.still > STILL_TICKS) {
            (true, _) => POLL_HIDDEN,
            (_, true) => POLL_SLOW,
            _ => POLL_FAST,
        };
        (next, moved, poll)
    });
    for (hwnd, what, on) in moved {
        send(hwnd, what, if on { "1" } else { "0" });
    }
    for (hwnd, g) in next {
        send(hwnd, "cur", &g.to_string());
    }
    set_poll(poll);
}

/// Jendela ini menutupi seluruh monitor, termasuk taskbar.
fn covers(hwnd: HWND, m: &RECT) -> bool {
    let mut r = RECT::default();
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || GetWindowRect(hwnd, &mut r).is_err() {
            return false;
        }
        // Jendela biasa yang dimaksimalkan juga selebar layar bila taskbar disembunyikan otomatis.
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let maximized = IsZoomed(hwnd).as_bool() && style & WS_CAPTION.0 == WS_CAPTION.0;
        !maximized && r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}

/// Desktop, menu Start, dan Alt+Tab: selebar layar, tetapi bukan aplikasi layar penuh.
fn is_shell(hwnd: HWND) -> bool {
    let mut name = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut name) } as usize;
    let name = String::from_utf16_lossy(&name[..len]);
    name.is_empty()
        || ["Progman", "WorkerW", "Windows.UI.Core.CoreWindow", "XamlExplorerHostIslandWindow"]
            .contains(&name.as_str())
}

/// Bila diminta di Setelan, sembunyikan poni di monitor yang sedang menampilkan aplikasi layar
/// penuh. Dinilai per monitor: jendela yang aktif di monitor lain tidak mengubah apa pun.
fn check_fullscreen() {
    let (fg, mon) = unsafe {
        let fg = GetForegroundWindow();
        let mut info =
            MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(fg, MONITOR_DEFAULTTOPRIMARY), &mut info);
        (fg, info.rcMonitor)
    };
    let shell = is_shell(fg);
    let changes = app(|a| {
        let mut out = Vec::new();
        let wanted = a.hide_full;
        for v in a.views.iter_mut().filter(|v| v.web.is_some()) {
            if !shell && mon == v.monitor {
                v.full = if covers(fg, &v.monitor) { fg } else { HWND::default() };
            } else if !covers(v.full, &v.monitor) {
                v.full = HWND::default();
            }
            let hide = wanted && !v.full.is_invalid() && !v.alerting;
            if hide != v.hidden {
                v.hidden = hide;
                out.push((v.hwnd, hide));
            }
        }
        out
    });
    for (hwnd, hide) in changes {
        unsafe {
            let _ = ShowWindow(hwnd, if hide { SW_HIDE } else { SW_SHOWNOACTIVATE });
            if !hide {
                let keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, keep);
                set_poll(POLL_FAST);
            }
        }
    }
}

/// Catat monitor mana yang bagian poninya sedang ditempati jendela lain.
fn check_covered() {
    let spots = app(|a| {
        let on = a.auto_tuck;
        let spot = |v: &View| {
            let mid = (v.monitor.left + v.monitor.right) / 2;
            let (w, h) = ((75.0 * v.scale) as i32, (20.0 * v.scale) as i32);
            RECT { left: mid - w, right: mid + w, top: v.monitor.top, bottom: v.monitor.top + h }
        };
        a.views.iter().map(|v| on.then(|| spot(v))).collect::<Vec<_>>()
    });
    let mut covered = vec![false; spots.len()];
    unsafe {
        let mut next = GetTopWindow(None);
        while let Ok(hwnd) = next {
            let mut r = RECT::default();
            if is_window_in_use(hwnd) && GetWindowRect(hwnd, &mut r).is_ok() {
                for (c, s) in covered.iter_mut().zip(&spots) {
                    *c |= s.is_some_and(|s| {
                        r.left < s.right && r.right > s.left && r.top < s.bottom && r.bottom > s.top
                    });
                }
            }
            next = GetWindow(hwnd, GW_HWNDNEXT);
        }
    }
    app(|a| a.views.iter_mut().zip(covered).for_each(|(v, c)| v.tuck.covered = c));
}

/// Jendela aplikasi yang benar-benar tampak; bukan bagian Windows, tooltip, atau milik kita.
unsafe fn is_window_in_use(hwnd: HWND) -> bool {
    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return false;
    }
    if GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 {
        return false;
    }
    // Aplikasi yang dibekukan dan desktop virtual lain: ada, tetapi tidak terlihat.
    let mut cloaked = 0u32;
    let size = size_of::<u32>() as u32;
    let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size);
    cloaked == 0 && !is_shell(hwnd)
}

/// Buka panel di monitor tempat kursor berada.
fn open_panel(tab: &str) {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    let Some((hwnd, ctl)) = app(|a| {
        let first = a.views.first()?.hwnd;
        let here = |m: &RECT| (m.left..m.right).contains(&p.x) && (m.top..m.bottom).contains(&p.y);
        let hwnd = a.views.iter().find(|v| here(&v.monitor)).map_or(first, |v| v.hwnd);
        let v = a.view(hwnd)?;
        // Dipanggil dengan sengaja: tampil walau ada aplikasi layar penuh.
        v.alerting = true;
        Some((v.hwnd, v.ctl.clone()))
    }) else {
        return;
    };
    check_fullscreen();
    send(hwnd, "open", tab);
    unsafe {
        let _ = SetForegroundWindow(hwnd);
        if let Some(ctl) = ctl {
            let _ = ctl.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }
    }
}

/// Beri kesempatan UI menyimpan ketikan terakhir; paksa keluar setelah 1 detik.
fn quit() {
    let hwnd = app(|a| a.hwnd);
    unsafe { SetTimer(Some(hwnd), T_QUIT, 1000, None) };
    send_all(None, "quit", "");
}

// ---------- Autostart ----------

const RUN_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");

fn autostart_on() -> bool {
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, w!("RexNotch"), RRF_RT_REG_SZ, None, None, None)
            .is_ok()
    }
}

fn set_autostart(on: bool) {
    unsafe {
        if on {
            let exe = std::env::current_exe().unwrap_or_default();
            let cmd: Vec<u16> =
                format!("\"{}\"", exe.display()).encode_utf16().chain([0]).collect();
            let _ = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                w!("RexNotch"),
                REG_SZ.0,
                Some(cmd.as_ptr() as *const c_void),
                (cmd.len() * 2) as u32,
            );
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, w!("RexNotch"));
        }
    }
    send_all(None, "autostart", if autostart_on() { "1" } else { "0" });
}

// ---------- Tray ----------

fn tray_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        ..Default::default()
    };
    for (slot, c) in d.szTip.iter_mut().zip("Rex Notch".encode_utf16()) {
        *slot = c;
    }
    d
}

fn add_tray(hwnd: HWND) {
    unsafe {
        let mut d = tray_data(hwnd);
        d.hIcon = make_icon();
        let _ = Shell_NotifyIconW(NIM_ADD, &d);
        let _ = DestroyIcon(d.hIcon);
    }
}

/// Logo yang ditanam build.rs, dalam ukuran ikon tray layar ini.
unsafe fn make_icon() -> HICON {
    let (w, h) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
    let module = GetModuleHandleW(None).unwrap_or_default();
    // Angka 1 adalah nomor sumber daya, bukan alamat (MAKEINTRESOURCE).
    let logo = PCWSTR(1 as *const u16);
    LoadImageW(Some(module.into()), logo, IMAGE_ICON, w, h, LR_DEFAULTCOLOR)
        .map_or(HICON::default(), |i| HICON(i.0))
}

fn tray_menu(hwnd: HWND) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(menu, MF_STRING, MENU_OPEN, w!("Buka"));
        let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT, w!("Keluar"));
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // Tanpa ini menu tidak menutup saat diklik di luar.
        let _ = SetForegroundWindow(hwnd);
        let pick = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY, p.x, p.y, None, hwnd, None);
        let _ = DestroyMenu(menu);
        match pick.0 as usize {
            MENU_OPEN => open_panel(""),
            MENU_QUIT => quit(),
            _ => {}
        }
    }
}

// ---------- Volume dan rasa kantuk ----------

fn post_main(msg: u32, wp: usize, lp: isize) -> bool {
    let hwnd = HWND(MAIN.load(Ordering::Relaxed) as *mut c_void);
    unsafe { PostMessageW(Some(hwnd), msg, WPARAM(wp), LPARAM(lp)).is_ok() }
}

/// Teruskan pesan untuk UI dari utas mana pun.
fn post_text(cmd: &'static str, body: String) {
    let raw = Box::into_raw(Box::new((cmd, body)));
    if !post_main(WM_TEXT, 0, raw as isize) {
        // Jendela sudah ditutup: ambil kembali supaya tidak bocor.
        drop(unsafe { Box::from_raw(raw) });
    }
}

fn start_sound() {
    let volume = volume::Volume::new(
        |_, _| {
            post_main(WM_VOLUME, 0, 0);
        },
        || {
            post_main(WM_VOLUME, 1, 0);
        },
    );
    app(|a| a.volume = volume.ok());
}

fn volume_text() -> String {
    match app(|a| a.volume.as_ref().and_then(|v| v.get())) {
        Some((level, muted)) => format!("{},{}", (level * 100.0).round(), muted as u8),
        None => String::new(),
    }
}

fn check_sleepy() {
    let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    let sleepy = unsafe {
        GetLastInputInfo(&mut info).as_bool()
            && GetTickCount().wrapping_sub(info.dwTime) > SLEEPY_AFTER_MS
    };
    if app(|a| std::mem::replace(&mut a.sleepy, sleepy) != sleepy) {
        send_all(None, "sleepy", if sleepy { "1" } else { "0" });
    }
}

// ---------- Pintasan ----------

/// Hanya alamat web dan folder yang ada; bukan program atau perintah.
fn may_launch(target: &str) -> bool {
    let lower = target.to_ascii_lowercase();
    lower.starts_with("https://")
        || lower.starts_with("http://")
        || (std::path::Path::new(target).is_absolute() && std::path::Path::new(target).is_dir())
}

fn launch(target: &str) {
    if may_launch(target) {
        unsafe {
            ShellExecuteW(None, w!("open"), &HSTRING::from(target), None, None, SW_SHOWNORMAL);
        }
    } else {
        unsafe {
            let text = HSTRING::from(format!("Folder tidak ditemukan:\n{target}"));
            MessageBoxW(None, &text, w!("Rex Notch"), MB_ICONWARNING | MB_TOPMOST);
        }
    }
}

// ---------- Clipboard ----------

fn send_clips() {
    let text = app(|a| a.clips.message());
    send_all(None, "clips", &text);
}

fn read_clipboard() {
    let hwnd = app(|a| a.hwnd);
    if !app(|a| a.clip_on) {
        return;
    }
    match clip::read(hwnd) {
        clip::Read::Text(t) => {
            app(|a| a.clips.add(t));
            send_clips();
        }
        clip::Read::Busy => unsafe {
            SetTimer(Some(hwnd), T_CLIP, 60, None);
        },
        clip::Read::Skip => {}
    }
}

// ---------- Pesan dari UI ----------

fn on_message(hwnd: HWND, text: &str) {
    let (cmd, body) = text.split_once('\n').unwrap_or((text, ""));
    match cmd {
        "ready" => {
            // Halaman baru belum tahu posisi kursor: kirim ulang pada detak berikutnya.
            app(|a| a.view(hwnd).map(|v| (v.away, v.tucked, v.gaze) = (None, None, None)));
            let leader = app(|a| a.views.first().is_some_and(|v| v.hwnd == hwnd));
            send(hwnd, "leader", if leader { "1" } else { "0" });
            send(hwnd, "autostart", if autostart_on() { "1" } else { "0" });
            send(hwnd, "volume", &volume_text());
            let state = app(|a| a.finder.as_ref().map(|f| f.state())).unwrap_or_default();
            send(hwnd, "index", &state);
            send(hwnd, "hotkey", if app(|a| a.hotkey) { "1" } else { "0" });
            send(hwnd, "clips", &app(|a| a.clips.message()));
            match std::fs::read_to_string(data_file()) {
                Ok(t) => send(hwnd, "data", &t),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => send(hwnd, "data", ""),
                // Jangan mulai kosong: simpanan berikutnya akan menimpa data asli.
                Err(e) => fatal(&format!("Data tidak bisa dibaca:\n{}\n\n{e}", data_file().display())),
            }
        }
        "save" => {
            if let Err(e) = save(body) {
                send(hwnd, "savefail", &e.to_string());
            }
            send_all(Some(hwnd), "sync", body);
        }
        "corrupt" => {
            let _ = std::fs::rename(data_file(), data_dir().join("rex-notch.rusak.json"));
        }
        // Diteruskan apa adanya ke mata di monitor lain.
        "relay" => {
            let (cmd, body) = body.split_once('\n').unwrap_or((body, ""));
            send_all(Some(hwnd), cmd, body);
        }
        "outline" => {
            let n: Vec<f64> = body.split(',').filter_map(|v| v.parse().ok()).collect();
            app(|a| {
                if let Some(v) = a.view(hwnd) {
                    v.outline = n.chunks_exact(2).map(|c| (c[0], c[1])).collect();
                }
            });
            apply_outline(hwnd);
        }
        "alerting" => {
            app(|a| {
                if let Some(v) = a.view(hwnd) {
                    v.alerting = body == "1";
                }
            });
            check_fullscreen();
        }
        "release" => {
            // Panel tertutup: kembalikan fokus ke aplikasi sebelumnya.
            let prev = app(|a| a.previous);
            unsafe {
                if GetForegroundWindow() == hwnd && IsWindow(Some(prev)).as_bool() {
                    let _ = SetForegroundWindow(prev);
                }
            }
        }
        // Dialog tidak boleh dibuka di dalam callback WebView2; tunda lewat antrean pesan.
        "pick" => {
            post_main(WM_PICK, (body == "folder") as usize, hwnd.0 as isize);
        }
        "dragout" => {
            let raw = Box::into_raw(Box::new((hwnd, body.to_string())));
            post_main(WM_DRAG, 0, raw as isize);
        }
        "copyfiles" => {
            let done = files::copy(&body.split(SEP).collect::<Vec<_>>());
            send(hwnd, "copiedfiles", &done.map_or_else(|e| e.message(), |()| String::new()));
        }
        "reveal" => {
            let _ = files::reveal(body);
        }
        "stat" => {
            let row = |p| format!("{p}{SEP}{}", files::stat(p));
            let rows: Vec<String> = body.split(SEP).map(row).collect();
            send(hwnd, "stat", &rows.join("\u{1e}"));
        }
        "copy" => {
            if let Err(e) = clip::write(app(|a| a.hwnd), body) {
                send(hwnd, "copyfail", &e.message());
            }
        }
        "clipdel" => {
            app(|a| a.clips.remove(body));
            send_clips();
        }
        "clipclear" => {
            app(|a| a.clips.clear());
            send_clips();
        }
        "clipwatch" => {
            let on = body == "1";
            if app(|a| std::mem::replace(&mut a.clip_on, on)) && !on {
                app(|a| a.clips.clear());
                send_clips();
            }
        }
        "find" => {
            // token \x1f jenis \x1f teks
            let mut p = body.splitn(3, SEP).map(str::to_string);
            if let (Some(token), Some(kind), Some(text)) = (p.next(), p.next(), p.next()) {
                app(|a| a.finder.as_ref().map(|f| f.ask(finder::Ask { token, kind, text })));
            }
        }
        // Berkas yang dipilih pengguna dari hasil pencarian, termasuk program.
        "openfile" => {
            if std::path::Path::new(body).is_absolute() {
                unsafe {
                    ShellExecuteW(None, None, &HSTRING::from(body), None, None, SW_SHOWNORMAL);
                }
            }
        }
        "hidefull" => {
            app(|a| a.hide_full = body == "1");
            check_fullscreen();
        }
        "autotuck" => {
            app(|a| a.auto_tuck = body == "1");
            check_covered();
        }
        "launch" => launch(body),
        "autostart" => set_autostart(body == "1"),
        "askquit" => quit(),
        "exit" => {
            let (main, all) = app(|a| {
                if let Some(v) = a.view(hwnd) {
                    v.done = true;
                }
                (a.hwnd, a.views.iter().all(|v| v.done))
            });
            if all {
                unsafe {
                    let _ = DestroyWindow(main);
                }
            }
        }
        _ => {}
    }
}

// ---------- WebView2 ----------

fn dropped_paths(args: &ICoreWebView2WebMessageReceivedEventArgs) -> Result<Vec<String>> {
    let mut out = Vec::new();
    unsafe {
        let list = args.cast::<ICoreWebView2WebMessageReceivedEventArgs2>()?.AdditionalObjects()?;
        let mut count = 0;
        list.Count(&mut count)?;
        for i in 0..count {
            if let Ok(file) = list.GetValueAtIndex(i)?.cast::<ICoreWebView2File>() {
                let mut raw = PWSTR::null();
                file.Path(&mut raw)?;
                out.push(raw.to_string().unwrap_or_default());
                CoTaskMemFree(Some(raw.0 as *const c_void));
            }
        }
    }
    Ok(out)
}

fn setup_webview(hwnd: HWND, ctl: ICoreWebView2Controller) -> Result<()> {
    unsafe {
        let web = ctl.CoreWebView2()?;
        ctl.cast::<ICoreWebView2Controller2>()?
            .SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 0, R: 0, G: 0, B: 0 })?;
        let s = web.Settings()?;
        s.SetAreDefaultContextMenusEnabled(false)?;
        s.SetAreDevToolsEnabled(false)?;
        s.SetIsStatusBarEnabled(false)?;
        s.SetIsZoomControlEnabled(false)?;
        if let Ok(s) = s.cast::<ICoreWebView2Settings3>() {
            // Ctrl+R dan sejenisnya tidak berguna di sini.
            s.SetAreBrowserAcceleratorKeysEnabled(false)?;
        }
        let mut token = 0;
        web.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut raw = PWSTR::null();
                    args.TryGetWebMessageAsString(&mut raw)?;
                    let text = raw.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(raw.0 as *const c_void));
                    // Berkas yang dijatuhkan ke poni datang sebagai objek tambahan.
                    if text.starts_with("drop\n") {
                        match dropped_paths(&args) {
                            Ok(p) => send(hwnd, "dropped", &p.join(&SEP.to_string())),
                            Err(e) => send(hwnd, "dropfail", &e.message()),
                        }
                    } else {
                        on_message(hwnd, &text);
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        // Monitor dicabut selagi halaman disiapkan: buang saja.
        let alive = app(|a| {
            a.view(hwnd).map(|v| {
                v.web = Some(web.clone());
                v.ctl = Some(ctl.clone());
            })
        });
        if alive.is_none() {
            return ctl.Close();
        }
        layout(hwnd);
        web.NavigateToString(&HSTRING::from(PAGE))?;
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        // Dibuat saat jendela masih tersembunyi, jadi harus dinyatakan terlihat.
        ctl.SetIsVisible(false)?;
        ctl.SetIsVisible(true)?;
        set_poll(POLL_FAST);
    }
    Ok(())
}

fn load_page(hwnd: HWND) {
    let done = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |hr, ctl| {
        let ready = hr
            .and_then(|()| ctl.ok_or_else(|| E_FAIL.into()))
            .and_then(|ctl| setup_webview(hwnd, ctl));
        if let Err(e) = ready {
            if app(|a| a.view(hwnd).is_some()) {
                fatal(&format!("Tampilan gagal dimuat: {}", e.message()));
            }
        }
        Ok(())
    }));
    let Some(env) = app(|a| a.env.clone()) else { return };
    if let Err(e) = unsafe { env.CreateCoreWebView2Controller(hwnd, &done) } {
        fatal(&format!("WebView2 gagal dimulai: {}", e.message()));
    }
}

fn create_environment() -> Result<()> {
    let options = CoreWebView2EnvironmentOptions::default();
    unsafe { options.set_additional_browser_arguments(BROWSER_ARGS.into()) };
    let options: ICoreWebView2EnvironmentOptions = options.into();
    let on_env = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(|hr, env| {
        match hr.and_then(|()| env.ok_or_else(|| E_FAIL.into())) {
            Ok(env) => app(|a| a.env = Some(env)),
            Err(e) => fatal(&format!("WebView2 gagal dimulai: {}", e.message())),
        }
        sync_monitors();
        Ok(())
    }));
    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            &HSTRING::from(data_dir().join("webview").as_os_str()),
            &options,
            &on_env,
        )
    }
}

extern "system" fn view_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ACTIVATE if wp.0 & 0xffff == WA_INACTIVE as usize => send(hwnd, "blur", ""),
        // Ukuran diatur sendiri oleh layout().
        WM_DPICHANGED => {}
        WM_CLOSE => quit(),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => match wp.0 {
            T_CURSOR => poll_cursor(),
            T_FULLSCREEN => {
                check_fullscreen();
                check_covered();
                check_sleepy();
            }
            T_CLIP => {
                let _ = unsafe { KillTimer(Some(hwnd), T_CLIP) };
                read_clipboard();
            }
            T_MONITORS => {
                let _ = unsafe { KillTimer(Some(hwnd), T_MONITORS) };
                sync_monitors();
            }
            _ => unsafe {
                let _ = DestroyWindow(hwnd);
            },
        },
        // Windows mengirim beberapa kabar beruntun; tunggu sampai susunannya tenang.
        WM_DISPLAYCHANGE | WM_DPICHANGED => unsafe {
            SetTimer(Some(hwnd), T_MONITORS, 700, None);
        },
        WM_TRAY => match lp.0 as u32 {
            WM_LBUTTONUP => open_panel(""),
            WM_RBUTTONUP => tray_menu(hwnd),
            _ => {}
        },
        WM_OPEN => open_panel(""),
        WM_TEXT => {
            let (cmd, body) = *unsafe { Box::from_raw(lp.0 as *mut (&'static str, String)) };
            send_all(None, cmd, &body);
        }
        WM_DRAG => {
            let (view, body) = *unsafe { Box::from_raw(lp.0 as *mut (HWND, String)) };
            let _ = files::drag_out(view, &body.split(SEP).collect::<Vec<_>>());
            send(view, "dragdone", "");
        }
        WM_HOTKEY => open_panel("search"),
        WM_CLIPBOARDUPDATE => read_clipboard(),
        WM_VOLUME => {
            if wp.0 == 1 {
                app(|a| a.volume.as_mut().map(|v| v.rebind()));
            }
            // Pergantian perangkat memperbarui angka saja, tanpa memunculkan bar.
            send_all(None, if wp.0 == 1 { "volume" } else { "volumehud" }, &volume_text());
        }
        WM_PICK => {
            let view = HWND(lp.0 as *mut c_void);
            // Err = dibatalkan pengguna.
            let folder = wp.0 == 1;
            if let Ok(paths) = files::pick(view, folder) {
                send(view, if folder { "folder" } else { "dropped" }, &paths.join(&SEP.to_string()));
            }
        }
        WM_CLOSE => quit(),
        WM_DESTROY => unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &tray_data(hwnd));
            if let Some(f) = app(|a| a.finder.take()) {
                f.save();
            }
            PostQuitMessage(0);
        },
        _ => {
            // Explorer dimulai ulang: ikon tray harus dipasang lagi.
            if msg == unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) } {
                add_tray(hwnd);
            }
            return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
        }
    }
    LRESULT(0)
}

fn register(class: PCWSTR, proc: WNDPROC) -> Result<HINSTANCE> {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: proc,
            hInstance: inst,
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        });
        Ok(inst)
    }
}

fn create_window() -> Result<()> {
    unsafe {
        let inst = register(CLASS, Some(wndproc))?;
        register(VIEW_CLASS, Some(view_proc))?;
        let (title, tool) = (w!("Rex Notch"), WS_EX_TOOLWINDOW);
        let hwnd =
            CreateWindowExW(tool, CLASS, title, WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None)?;
        app(|a| a.hwnd = hwnd);
        MAIN.store(hwnd.0 as isize, Ordering::Relaxed);
        start_sound();
        let _ = AddClipboardFormatListener(hwnd);
        let keys = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
        let hotkey = RegisterHotKey(Some(hwnd), 1, keys, b'F' as u32).is_ok();
        let finder = finder::Finder::start(data_dir().join("index.bin"), post_text);
        app(|a| (a.hotkey, a.finder) = (hotkey, Some(finder)));
        add_tray(hwnd);
        SetTimer(Some(hwnd), T_FULLSCREEN, 1500, None);
    }
    Ok(())
}

fn create_view() -> Result<HWND> {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
            VIEW_CLASS,
            w!("Rex Notch"),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(inst),
            None,
        )?;
        // Wilayah blur kosong = latar jendela benar-benar transparan.
        let none = CreateRectRgn(0, 0, -1, -1);
        let blur = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
            fEnable: BOOL(1),
            hRgnBlur: none,
            fTransitionOnMaximized: BOOL(0),
        };
        let _ = DwmEnableBlurBehindWindow(hwnd, &blur);
        let _ = DeleteObject(none.into());
        app(|a| a.views.push(View { hwnd, scale: 1.0, ..Default::default() }));
        Ok(hwnd)
    }
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Seperti CoInitialize, ditambah seret-lepas dan clipboard.
        let _ = OleInitialize(None);
        // Satu instans saja: peluncuran kedua cukup membuka yang sudah jalan.
        let _mutex = CreateMutexW(None, false, w!("Local\\RexNotch"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(other) = FindWindowW(CLASS, None) {
                let _ = PostMessageW(Some(other), WM_OPEN, WPARAM(0), LPARAM(0));
            }
            return;
        }
    }
    if let Err(e) = create_window().and_then(|()| create_environment()) {
        fatal(&format!(
            "Rex Notch gagal dibuka: {}\n\nPastikan WebView2 Runtime terpasang.",
            e.message()
        ));
    }
    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::may_launch;

    #[test]
    fn pintasan_tidak_menjalankan_program() {
        assert!(may_launch("https://example.com/"));
        assert!(may_launch(r"C:\Windows"));
        assert!(!may_launch(r"C:\Windows\notepad.exe"));
        assert!(!may_launch("calc.exe"));
        assert!(!may_launch("ms-settings:display"));
    }
}
