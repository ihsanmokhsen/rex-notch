// Logika murni tanpa DOM; diuji oleh tests/logic.test.js.
const Logic = (() => {
  const MIN = 60000, DAY = 86400000;
  const pad = n => String(n).padStart(2, '0');

  // ---------- Tanggal (zona waktu komputer) ----------
  const dayKey = t => { const d = new Date(t); return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`; };
  const fromKey = k => { const [y, m, d] = k.split('-').map(Number); return new Date(y, m - 1, d); };
  const addDays = (t, n) => { const d = new Date(t); d.setDate(d.getDate() + n); return d; };
  const weekStart = t => { const d = new Date(t); d.setHours(0, 0, 0, 0); return addDays(d, -((d.getDay() + 6) % 7)); };

  // ---------- Waktu shalat ----------
  // Kriteria Kemenag RI: Subuh 20°, Isya 18°, Ashar bayangan 1x (Syafi'i), ihtiyat 2 menit.
  const rad = Math.PI / 180;
  const sin = d => Math.sin(d * rad), cos = d => Math.cos(d * rad), tan = d => Math.tan(d * rad);
  const mod = (a, n) => ((a % n) + n) % n;

  function sun(t) {
    const D = t / DAY + 2440587.5 - 2451545;
    const g = 357.529 + 0.98560028 * D, q = mod(280.459 + 0.98564736 * D, 360);
    const L = q + 1.915 * sin(g) + 0.02 * sin(2 * g), e = 23.439 - 3.6e-7 * D;
    const ra = Math.atan2(cos(e) * sin(L), cos(L)) / rad;
    return { decl: Math.asin(sin(e) * sin(L)) / rad, eqt: (mod(q - ra + 180, 360) - 180) / 15 };
  }

  const PRAYERS = ['Subuh', 'Dzuhur', 'Ashar', 'Maghrib', 'Isya'];

  // place: {lat, lon, tz} (tz dalam jam). Mengembalikan instan (ms) untuk hari
  // kalender setempat yang memuat t. fix: koreksi menit dari pengguna.
  function prayerTimes(t, place, fix = 0) {
    const { lat, lon, tz } = place;
    const midnight = Math.floor((t + tz * 3600000) / DAY) * DAY - tz * 3600000;
    const at = (guess, angle, side) => {
      let h = guess;
      for (let i = 0; i < 3; i++) {
        const s = sun(midnight + h * 3600000);
        const noon = 12 + tz - lon / 15 - s.eqt;
        if (!side) { h = noon; continue; }
        const alt = angle === 'ashar' ? Math.atan(1 / (1 + tan(Math.abs(lat - s.decl)))) / rad : -angle;
        h = noon + side * Math.acos((sin(alt) - sin(lat) * sin(s.decl)) / (cos(lat) * cos(s.decl))) / rad / 15;
      }
      return midnight + h * 3600000;
    };
    const up = v => Math.ceil(v / MIN) * MIN + (2 + fix) * MIN;
    const subuh = up(at(5, 20, -1));
    return {
      Imsak: subuh - 10 * MIN, Subuh: subuh,
      Terbit: Math.floor(at(6, 0.833, -1) / MIN) * MIN - (2 - fix) * MIN,
      Dzuhur: up(at(12, 0, 0)), Ashar: up(at(15, 'ashar', 1)),
      Maghrib: up(at(18, 0.833, 1)), Isya: up(at(19, 18, 1)),
    };
  }

  function nextPrayer(now, place, fix) {
    for (const t of [now, now + DAY]) {
      const times = prayerTimes(t, place, fix);
      const name = PRAYERS.find(n => times[n] > now);
      if (name) return { name, at: times[name] };
    }
  }

  // Jam di zona kota, bukan zona komputer.
  const clockAt = (t, tz) => { const d = new Date(t + tz * 3600000); return `${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}`; };

  // Semua pemberitahuan shalat dalam rentang (from, to].
  function prayerAlerts(from, to, place, set) {
    const out = [];
    for (const t of new Set([from, to, to + set.lead * MIN])) {
      const times = prayerTimes(t, place, set.fix);
      for (const name of PRAYERS) {
        if (!set.on[name]) continue;
        const at = times[name], early = at - set.lead * MIN;
        if (at > from && at <= to) out.push({ name, at, early: false });
        if (set.lead > 0 && early > from && early <= to) out.push({ name, at, early: true });
      }
    }
    return out.filter((a, i) => out.findIndex(b => b.name === a.name && b.at === a.at && b.early === a.early) === i);
  }

  // ---------- Pengingat ----------
  function nextRepeat(at, repeat, now) {
    if (repeat === 'none') return null;
    let d = new Date(at);
    do d = addDays(d, repeat === 'weekly' ? 7 : 1);
    while (d <= now || (repeat === 'workday' && (d.getDay() === 0 || d.getDay() === 6)));
    return d.getTime();
  }

  // ---------- SKP ----------
  function skpProgress(item, logs) {
    const done = logs.filter(l => l.skp === item.id).reduce((s, l) => s + l.qty, 0);
    return { done, pct: item.target > 0 ? Math.min(100, Math.round(done / item.target * 100)) : 0 };
  }

  // ---------- Pintasan ----------
  // Alamat ketikan pengguna -> URL http(s), atau null kalau bukan alamat web.
  function webUrl(text) {
    const s = text.trim();
    if (!s || /\s/.test(s)) return null;
    try {
      const u = new URL(/^[a-z][a-z0-9+.-]*:\/\//i.test(s) ? s : 'https://' + s);
      return /^https?:$/.test(u.protocol) && (u.hostname.includes('.') || u.hostname === 'localhost') ? u.href : null;
    } catch { return null; }
  }
  const byHits = (a, b) => b.hits - a.hits || a.name.localeCompare(b.name);

  // ---------- Musik ----------
  // Pesan dari src/media.rs, kolom dipisah \x1f.
  function parseMedia(text) {
    if (!text) return null;
    const [playing, title, artist, app, pos, dur, at, prev, next, seek] = text.split('\x1f');
    return { playing: playing === '1', title, artist, app: appName(app), pos: +pos, dur: +dur, at: +at, prev: prev === '1', next: next === '1', seek: seek === '1' };
  }
  const position = (m, now) => Math.min(m.dur, m.playing && m.at ? m.pos + Math.max(0, now - m.at) : m.pos);
  const APPS = { msedge: 'Microsoft Edge', chrome: 'Chrome', firefox: 'Firefox', '308046b0af4a39cb': 'Firefox', spotify: 'Spotify', 'microsoft.zunemusic': 'Media Player' };
  function appName(id) {
    const key = id.toLowerCase(), hit = Object.keys(APPS).find(k => key.includes(k));
    return hit ? APPS[hit] : id.split('!').pop().replace(/\.exe$/i, '').split('\\').pop();
  }

  // ---------- Clipboard dan Tray ----------
  // Pesan dari src/clip.rs: butir dipisah \x1e, waktu dan teks dipisah \x1f.
  const parseClips = text => text ? text.split('\x1e').map(r => { const i = r.indexOf('\x1f'); return { at: +r.slice(0, i), text: r.slice(i + 1) }; }) : [];
  function clipKind(text) {
    const s = text.trim();
    if (/^#([0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$/i.test(s) || /^(rgb|hsl)a?\([\d\s.,%/deg-]+\)$/i.test(s)) return 'Warna';
    if (/^https?:\/\/\S+$/i.test(s)) return 'Tautan';
    if (/^[\w.+-]+@[\w-]+\.[\w.-]+$/.test(s)) return 'Email';
    if (/[;{}]\s*(\n|$)|=>|<\/\w+>|^\s*(const|let|var|def|function|import|SELECT|npm|git)\s/m.test(s)) return 'Kode';
    return 'Teks';
  }
  // Pesan dari src/finder.rs: kepala lalu satu baris per berkas, dipisah \x1e.
  function parseFound(text) {
    const [head, ...rows] = text.split('\x1e'), [token, total, ms] = head.split('\x1f');
    return { token, total: +total, ms: +ms, hits: rows.map(r => {
      const [path, size, at] = r.split('\x1f'), cut = path.lastIndexOf('\\');
      return { path, name: path.slice(cut + 1), folder: path.slice(0, cut), dir: size === 'd', size, at: +at };
    }) };
  }
  const baseName = p => p.split(/[\\/]/).filter(Boolean).pop() || p;
  function fileSize(v) {
    if (v === 'd') return 'Folder';
    let n = +v, i = 0;
    while (n >= 1024 && i < 4) { n /= 1024; i++; }
    return `${n.toLocaleString('id-ID', { maximumFractionDigits: i ? 1 : 0 })} ${['B', 'KB', 'MB', 'GB', 'TB'][i]}`;
  }

  // ---------- Pomodoro ----------
  function nextPhase(phase, count, every) {
    if (phase !== 'focus') return 'focus';
    return count > 0 && count % every === 0 ? 'long' : 'short';
  }

  // ---------- Rekap ----------
  function weekRecap(state, t) {
    const start = weekStart(t);
    const days = Array.from({ length: 7 }, (_, i) => ({ key: dayKey(addDays(start, i)), todos: 0, focus: 0, logs: 0, reminders: 0 }));
    const by = Object.fromEntries(days.map(d => [d.key, d]));
    const add = (when, field, n = 1) => { const d = when && by[dayKey(when)]; if (d) d[field] += n; return !!d; };
    const todos = state.todos.filter(x => add(x.done, 'todos'));
    const logs = state.logs.filter(x => add(x.at, 'logs'));
    state.focus.forEach(x => add(x.at, 'focus', x.min));
    state.reminded.forEach(x => add(x.at, 'reminders'));
    const sum = f => days.reduce((s, d) => s + d[f], 0);
    return { days, todos, logs, total: { todos: sum('todos'), focus: sum('focus'), logs: sum('logs'), reminders: sum('reminders') } };
  }

  return { MIN, DAY, PRAYERS, pad, dayKey, fromKey, addDays, weekStart, prayerTimes, nextPrayer, clockAt, prayerAlerts, nextRepeat, skpProgress, nextPhase, weekRecap, webUrl, byHits, parseMedia, position, parseClips, clipKind, parseFound, baseName, fileSize };
})();
if (typeof module !== 'undefined') module.exports = Logic;
