//! Musik yang sedang diputar, lewat kontrol media bawaan Windows (Spotify, browser, dll.).
//!
//! Satu utas menunggu kabar dari Windows; tidak ada pengecekan berkala.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

use windows::core::Result;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

pub enum Cmd {
    /// Sesi yang aktif berganti.
    Session,
    /// Lagu, status, atau posisi berubah.
    Changed,
    Toggle,
    Next,
    Prev,
    /// Milidetik dari awal lagu.
    Seek(i64),
}

/// Pemisah antarkolom pesan; tidak muncul dalam judul lagu.
const SEP: char = '\u{1f}';
/// Sampul lebih besar dari ini diabaikan.
const MAX_ART: u32 = 4 << 20;

/// `emit(perintah, isi)` dipanggil dari utas ini: "media" atau "art".
pub fn start(emit: impl Fn(&'static str, String) + Send + 'static) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let events = tx.clone();
    std::thread::spawn(move || {
        // Gagal (mis. Windows N tanpa fitur media): panel musik tetap kosong.
        let _ = run(events, rx, emit);
    });
    tx
}

/// Pendengar sebuah sesi; dilepas saat sesi diganti.
struct Watch {
    session: Session,
    tokens: (i64, i64, i64),
}

impl Watch {
    fn new(session: Session, tx: &Sender<Cmd>) -> Result<Watch> {
        let (a, b, c) = (tx.clone(), tx.clone(), tx.clone());
        let tokens = (
            session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = a.send(Cmd::Changed);
                Ok(())
            }))?,
            session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                let _ = b.send(Cmd::Changed);
                Ok(())
            }))?,
            session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = c.send(Cmd::Changed);
                Ok(())
            }))?,
        );
        Ok(Watch { session, tokens })
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.tokens.0);
        let _ = self.session.RemovePlaybackInfoChanged(self.tokens.1);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.tokens.2);
    }
}

fn run(tx: Sender<Cmd>, rx: Receiver<Cmd>, emit: impl Fn(&'static str, String)) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let manager = Manager::RequestAsync()?.join()?;
    let on_switch = tx.clone();
    manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
        let _ = on_switch.send(Cmd::Session);
        Ok(())
    }))?;
    let _ = tx.send(Cmd::Session);

    let mut watch: Option<Watch> = None;
    let (mut last, mut track) = (String::new(), String::new());
    while let Ok(first) = rx.recv() {
        let mut dirty = false;
        let mut next = Some(first);
        while let Some(cmd) = next {
            let s = watch.as_ref().map(|w| &w.session);
            // Aplikasi musik boleh menolak perintah; statusnya dibaca ulang lewat kejadian.
            let _ = match (cmd, s) {
                (Cmd::Session, _) => {
                    watch = manager.GetCurrentSession().ok().and_then(|s| Watch::new(s, &tx).ok());
                    dirty = true;
                    Ok(true)
                }
                (Cmd::Changed, _) => {
                    dirty = true;
                    Ok(true)
                }
                (Cmd::Toggle, Some(s)) => s.TryTogglePlayPauseAsync().and_then(|o| o.join()),
                (Cmd::Next, Some(s)) => s.TrySkipNextAsync().and_then(|o| o.join()),
                (Cmd::Prev, Some(s)) => s.TrySkipPreviousAsync().and_then(|o| o.join()),
                (Cmd::Seek(ms), Some(s)) => {
                    s.TryChangePlaybackPositionAsync(ms * 10_000).and_then(|o| o.join())
                }
                _ => Ok(false),
            };
            // Kabar datang beruntun saat lagu berganti; gabungkan jadi satu.
            next = rx.recv_timeout(Duration::from_millis(150)).ok();
        }
        if !dirty {
            continue;
        }
        let session = watch.as_ref().map(|w| &w.session);
        let now = session.and_then(|s| describe(s).ok()).unwrap_or_default();
        if now.0 != track {
            track = now.0;
            emit("art", session.and_then(|s| art(s).ok()).unwrap_or_default());
        }
        if now.1 != last {
            last = now.1;
            emit("media", last.clone());
        }
    }
    Ok(())
}

/// (penanda lagu, pesan untuk UI)
fn describe(s: &Session) -> Result<(String, String)> {
    let p = s.TryGetMediaPropertiesAsync()?.join()?;
    let (title, artist) = (p.Title()?.to_string(), p.Artist()?.to_string());
    let info = s.GetPlaybackInfo()?;
    let playing = info.PlaybackStatus()? == Status::Playing;
    let can = info.Controls()?;
    let t = s.GetTimelineProperties()?;
    let ms = |v: windows::Foundation::TimeSpan| v.Duration / 10_000;
    let start = ms(t.StartTime()?);
    // LastUpdatedTime: satuan 100 ns sejak tahun 1601; UI memakai epoch Unix.
    let updated = t.LastUpdatedTime()?.UniversalTime / 10_000 - 11_644_473_600_000;
    let has_art = p.Thumbnail().is_ok();
    let track = format!("{title}{SEP}{artist}{SEP}{has_art}");
    let fields = [
        (playing as u8).to_string(),
        title,
        artist,
        s.SourceAppUserModelId()?.to_string(),
        (ms(t.Position()?) - start).max(0).to_string(),
        (ms(t.EndTime()?) - start).max(0).to_string(),
        updated.max(0).to_string(),
        (can.IsPreviousEnabled()? as u8).to_string(),
        (can.IsNextEnabled()? as u8).to_string(),
        (can.IsPlaybackPositionEnabled()? as u8).to_string(),
    ];
    Ok((track, fields.join(&SEP.to_string())))
}

/// Sampul album sebagai data URL.
fn art(s: &Session) -> Result<String> {
    let stream = s.TryGetMediaPropertiesAsync()?.join()?.Thumbnail()?.OpenReadAsync()?.join()?;
    let size = stream.Size()?.min(u32::MAX as u64) as u32;
    if size == 0 || size > MAX_ART {
        return Ok(String::new());
    }
    let reader = DataReader::CreateDataReader(&stream)?;
    let got = reader.LoadAsync(size)?.join()?;
    let mut bytes = vec![0u8; got as usize];
    reader.ReadBytes(&mut bytes)?;
    // Jenisnya dikenali dari isi, bukan dari label aplikasi musik.
    let kind = match bytes.as_slice() {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [0xff, 0xd8, ..] => "jpeg",
        [b'R', b'I', b'F', b'F', ..] => "webp",
        [b'B', b'M', ..] => "bmp",
        _ => return Ok(String::new()),
    };
    Ok(format!("data:image/{kind};base64,{}", base64(&bytes)))
}

fn base64(data: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            let ch = ABC[(n >> (18 - 6 * i) & 63) as usize] as char;
            out.push(if i <= c.len() { ch } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::base64;

    #[test]
    fn base64_sesuai_rfc4648() {
        for (raw, want) in
            [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")]
        {
            assert_eq!(base64(raw.as_bytes()), want);
        }
    }
}
