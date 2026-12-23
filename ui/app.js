(() => {
const L = Logic, { MIN, DAY, pad, dayKey } = L;
const $ = s => document.querySelector(s);
const esc = s => String(s ?? '').replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);
const uid = () => Date.now().toString(36) + Math.random().toString(36).slice(2, 6);
const native = (cmd, body = '') => window.chrome.webview.postMessage(`${cmd}\n${body}`);
const reduced = matchMedia('(prefers-reduced-motion: reduce)');

// ---------- Data ----------
const CITIES = {
  'Banda Aceh': [5.55, 95.32, 7], 'Medan': [3.59, 98.67, 7], 'Padang': [-0.95, 100.35, 7], 'Pekanbaru': [0.51, 101.45, 7],
  'Tanjung Pinang': [0.92, 104.45, 7], 'Batam': [1.13, 104.03, 7], 'Jambi': [-1.61, 103.61, 7], 'Bengkulu': [-3.8, 102.26, 7],
  'Palembang': [-2.98, 104.76, 7], 'Pangkal Pinang': [-2.13, 106.11, 7], 'Bandar Lampung': [-5.43, 105.26, 7],
  'Serang': [-6.12, 106.15, 7], 'Jakarta': [-6.2, 106.82, 7], 'Bogor': [-6.6, 106.8, 7], 'Bandung': [-6.91, 107.61, 7],
  'Cirebon': [-6.73, 108.55, 7], 'Semarang': [-6.97, 110.42, 7], 'Surakarta': [-7.57, 110.83, 7], 'Yogyakarta': [-7.8, 110.37, 7],
  'Surabaya': [-7.26, 112.75, 7], 'Malang': [-7.98, 112.63, 7], 'Pontianak': [-0.03, 109.34, 7], 'Palangka Raya': [-2.21, 113.92, 7],
  'Denpasar': [-8.65, 115.22, 8], 'Mataram': [-8.58, 116.12, 8], 'Bima': [-8.46, 118.73, 8], 'Labuan Bajo': [-8.5, 119.89, 8],
  'Waingapu': [-9.66, 120.26, 8], 'Ende': [-8.85, 121.66, 8], 'Maumere': [-8.62, 122.21, 8], 'Kupang': [-10.18, 123.61, 8],
  'Atambua': [-9.11, 124.89, 8], 'Kalabahi': [-8.22, 124.52, 8], 'Banjarmasin': [-3.32, 114.59, 8], 'Samarinda': [-0.5, 117.15, 8],
  'Balikpapan': [-1.24, 116.85, 8], 'Tanjung Selor': [2.84, 117.37, 8], 'Makassar': [-5.15, 119.43, 8], 'Mamuju': [-2.68, 118.89, 8],
  'Palu': [-0.9, 119.87, 8], 'Kendari': [-3.97, 122.51, 8], 'Gorontalo': [0.54, 123.06, 8], 'Manado': [1.49, 124.84, 8],
  'Ambon': [-3.7, 128.18, 9], 'Ternate': [0.79, 127.38, 9], 'Sofifi': [0.74, 127.56, 9], 'Sorong': [-0.88, 131.25, 9],
  'Manokwari': [-0.86, 134.06, 9], 'Nabire': [-3.37, 135.5, 9], 'Wamena': [-4.1, 138.95, 9], 'Jayapura': [-2.53, 140.72, 9], 'Merauke': [-8.49, 140.4, 9],
};
const OWN = 'Koordinat sendiri';
const zone = -new Date().getTimezoneOffset() / 60;
const fresh = () => ({
  todos: [], reminders: [], reminded: [], notes: [], skp: [], logs: [], focus: [], links: [], clips: [], tray: [], last: {},
  pomo: { phase: 'focus', running: false, end: 0, left: 25 * MIN, count: 0, task: '' },
  set: {
    openOn: 'hover', idleText: true, hud: true, hideFull: false, clip: true, sound: true,
    city: { 7: 'Jakarta', 8: 'Kupang', 9: 'Jayapura' }[zone] || 'Jakarta', lat: 0, lon: 0, tz: zone,
    prayer: { lead: 10, fix: 0, on: Object.fromEntries(L.PRAYERS.map(p => [p, true])) },
    pomo: { focus: 25, short: 5, long: 15, every: 4 },
  },
});
// leader: halaman yang memicu pengingat; mata di monitor lain hanya menampilkan.
let S = null, dirty = 0, saveError = '', leader = false;

// Gabungkan dengan nilai bawaan agar data versi lama tetap terbaca.
const merge = (base, got) => {
  for (const k in got) {
    const v = base[k], plain = v && typeof v === 'object' && !Array.isArray(v);
    base[k] = plain && got[k] && typeof got[k] === 'object' ? merge(v, got[k]) : got[k];
  }
  return base;
};
const flush = () => { if (dirty) { clearTimeout(dirty); dirty = 0; native('save', JSON.stringify(S)); } };
const save = (wait = 0) => { if (!dirty) dirty = setTimeout(flush, wait); };
const place = () => {
  const c = CITIES[S.set.city];
  return c ? { lat: c[0], lon: c[1], tz: c[2] } : { lat: S.set.lat, lon: S.set.lon, tz: S.set.tz };
};

// ---------- Bentuk poni ----------
// Rata di tepi atas layar, sudut atas melebar halus, sudut bawah membulat.
// Struktur kurvanya sama untuk semua keadaan, jadi CSS bisa memorfkannya.
const notch = (w, h, f, r) => {
  const a = 480 - w / 2, z = 480 + w / 2, k = .45;
  return `M${a} 0C${a + f * (1 - k)} 0 ${a + f} ${f * k} ${a + f} ${f}L${a + f} ${h - r}` +
    `C${a + f} ${h - r * k} ${a + f + r * k} ${h} ${a + f + r} ${h}L${z - f - r} ${h}` +
    `C${z - f - r * k} ${h} ${z - f} ${h - r * k} ${z - f} ${h - r}L${z - f} ${f}` +
    `C${z - f} ${f * k} ${z - f * (1 - k)} 0 ${z} 0Z`;
};
const SHAPES = {
  idle: notch(138, 20, 6, 9),
  near: notch(150, 24, 7, 11),
  volume: notch(230, 28, 7, 13),
  track: notch(270, 44, 9, 18),
  alert: notch(390, 72, 10, 21),
  open: notch(580, 318, 12, 27),
};
const shapeEls = document.querySelectorAll('.shape');
const drawShape = name => shapeEls.forEach(el => el.style.d = `path("${SHAPES[name]}")`);

// Garis luar untuk area klik, sedikit lebih besar dari bentuk yang terlihat.
const outline = name => {
  const p = document.createElementNS('http://www.w3.org/2000/svg', 'path');
  p.setAttribute('d', SHAPES[name]);
  const len = p.getTotalLength(), pts = Array.from({ length: 72 }, (_, i) => p.getPointAtLength(len * i / 72));
  // Bukan getBBox(): untuk elemen di luar dokumen hasilnya nol.
  const xs = pts.map(q => q.x), ys = pts.map(q => q.y);
  const w = Math.max(...xs) - Math.min(...xs), top = Math.min(...ys), h = Math.max(...ys) - top, my = top + h / 2;
  const out = pts.map(q => [(480 + (q.x - 480) * (1 + 6 / w)).toFixed(1), (my + (q.y - my) * (1 + 6 / h)).toFixed(1)]);
  return out.join();
};

// away: kursor ada di monitor lain, poni digeser keluar layar.
let away = false, areaName = 'near';
const sendArea = name => { areaName = name; native('outline', away && mode !== 'open' ? '' : outline(name)); };
const brief = () => mode === 'idle' || mode === 'volume' || mode === 'track';
let mode = 'idle', near = false, over = false, pinned = false, tab = 'today';
let hoverTimer = 0, leaveTimer = 0, shrinkTimer = 0, blinkTimer = 0;
const alerts = [];

function setMode(next) {
  const size = { idle: 0, volume: 1, track: 1, alert: 2, open: 3 }, grow = size[next] >= size[mode];
  mode = next;
  document.body.dataset.mode = next;
  document.body.classList.remove('blink');
  drawShape(next === 'idle' && near ? 'near' : next);
  $('#panel').inert = next !== 'open';
  clearTimeout(shrinkTimer);
  const area = next === 'idle' ? 'near' : next;
  // Membesar: area klik dilebarkan dulu. Mengecil: tunggu animasi selesai.
  if (grow) sendArea(area);
  else shrinkTimer = setTimeout(() => { sendArea(area); slide(); }, 440);
  scheduleBlink();
}
// Panel yang masih terbuka (disematkan atau sedang diketik) tetap di tempatnya.
function slide() {
  document.body.classList.toggle('away', away && mode !== 'open');
}
let awayTimer = 0;
function onAway(b) {
  away = b === '1';
  clearTimeout(awayTimer);
  slide();
  if (away) awayTimer = setTimeout(() => sendArea(areaName), 220); else sendArea(areaName);
}
let hudTimer = 0;
function showHud(kind, wait) {
  if (away || !S?.set.hud || !brief()) return;
  if (mode !== kind) setMode(kind);
  clearTimeout(hudTimer);
  hudTimer = setTimeout(() => { if (mode === kind) setMode('idle'); }, wait);
}

function open(to) {
  clearTimeout(hoverTimer);
  if (!to && alerts.length && mode !== 'alert') return showAlert();
  if (to) tab = to;
  setMode('open');
  slide();
  render();
  tick();
}
function close() {
  clearTimeout(leaveTimer);
  if (mode === 'idle') return;
  document.activeElement?.blur();
  flush();
  setMode('idle');
  native('alerting', '0');
  native('release');
  tick();
}
const typing = () => document.activeElement?.matches('input:not([type=checkbox],[type=range]),select,textarea');

function onCursor([gx, gy, isNear, isOver]) {
  // Poni tertutup sempit: gerakan mata diperkecil supaya tidak menabrak teks.
  const k = brief() ? .45 : 1;
  $('#look').style.transform = `translate(${gx * k}px,${gy * k}px)`;
  if (near !== !!+isNear) {
    near = !near;
    document.body.classList.toggle('near', near);
    if (mode === 'idle') { document.body.classList.remove('blink'); drawShape(near ? 'near' : 'idle'); }
  }
  if (over === !!+isOver) return;
  over = !over;
  clearTimeout(hoverTimer);
  clearTimeout(leaveTimer);
  if (over && brief() && S?.set.openOn === 'hover') hoverTimer = setTimeout(() => open(), 220);
  if (!over && mode === 'open') leaveSoon();
}
// Selama kolom isian aktif panel tidak menutup sendiri; klik di luar atau Esc menutupnya.
const leaveSoon = () => leaveTimer = setTimeout(() => { if (!over && !pinned && !typing() && mode === 'open') close(); }, 500);

function scheduleBlink() {
  clearTimeout(blinkTimer);
  if (mode !== 'idle' || reduced.matches) return;
  blinkTimer = setTimeout(() => {
    if (mode === 'idle' && !near && !away && !sleepy) {
      document.body.classList.add('blink');
      setTimeout(() => document.body.classList.remove('blink'), 120);
    }
    scheduleBlink();
  }, 14000 + Math.random() * 16000);
}

// ---------- Ekspresi ----------
let happyUntil = 0, sleepy = false;
function updateMood() {
  const mood = Date.now() < happyUntil ? 'happy' : sleepy ? 'sleepy' : S?.pomo.running && S.pomo.phase === 'focus' ? 'focus' : '';
  const lids = $('#lids');
  if (lids.dataset.mood !== mood) lids.dataset.mood = mood;
}
function smile() { happyUntil = Date.now() + 2600; updateMood(); setTimeout(updateMood, 2650); }
function cheer() { smile(); native('relay', 'smile\n'); }

// ---------- Musik dan volume ----------
let M = null, artUrl = '', V = null, dragging = false;
const setCover = el => { el.style.backgroundImage = artUrl ? `url(${artUrl})` : ''; };
function onMedia(b) {
  const was = M;
  M = L.parseMedia(b);
  const fresh = M && M.playing && M.title && (was?.title !== M.title || was?.artist !== M.artist);
  if (fresh) {
    setCover($('#track .cover'));
    $('#track .cover').innerHTML = artUrl ? '' : icon('music');
    put($('#track b'), M.title);
    put($('#track p'), M.artist || M.app);
    showHud('track', 3200);
  }
  if (!S) return;
  if (mode === 'open' && tab === 'music' && !dragging) render(); else live(Date.now());
}
function onVolume(b, hud) {
  const was = V, [level, muted] = b.split(',').map(Number);
  V = b ? { level, muted: !!muted } : null;
  if (!V || (was && was.level === V.level && was.muted === V.muted)) return;
  $('#volume i').style.transform = `scaleX(${V.muted ? 0 : V.level / 100})`;
  put($('#volume span'), V.muted ? 'Bisu' : `${V.level}%`);
  if (hud) showHud('volume', 1600);
  if (mode === 'open' && tab === 'music' && !dragging) render();
}

// ---------- Clipboard dan Tray ----------
const SEP = '\x1f';
// C: riwayat dari jendela utama (hanya di memori). S.clips: yang disematkan (tersimpan).
let C = [], selfDrag = false;
const askStat = () => { if (S.tray.length) native('stat', S.tray.map(x => x.path).join(SEP)); };
function addFiles(paths) {
  for (const path of paths) if (path && !S.tray.some(x => x.path === path)) S.tray.push({ id: uid(), path });
  save();
  askStat();
}

// ---------- Cari berkas ----------
// Q.found: jawaban terakhir dari src/finder.rs. Token membedakan halaman dan urutan ketikan.
const Q = { text: '', kind: '', token: '', found: null, sel: 0, note: '', count: 0, scanning: true, hotkey: false };
const KINDS = [['', 'Semua'], ['doc', 'Dokumen'], ['dir', 'Folder'], ['image', 'Gambar'], ['media', 'Video & audio'], ['archive', 'Arsip'], ['app', 'Aplikasi']];
function ask() {
  Q.sel = 0;
  Q.note = '';
  if (!Q.text.trim()) { Q.token = ''; Q.found = null; return showHits(); }
  Q.token = uid();
  native('find', [Q.token, Q.kind, Q.text].join(SEP));
}
const findNote = () => Q.note || (Q.found && Q.text.trim() ? `${num(Q.found.total)} hasil · ${num(Q.found.ms)} md`
  : Q.scanning ? `Mendata berkas… ${num(Q.count)}` : `${num(Q.count)} berkas dan folder`);
function hitRows() {
  if (!Q.found) return empty(`Ketik sebagian nama berkas.<br><br>
    <b>laporan pdf</b> memuat kedua kata<br><b>laporan !draf</b> tanpa kata “draf”<br><b>kantor/laporan</b> mencocokkan foldernya juga
    ${Q.hotkey ? '<br><br>Buka dari mana saja: <b>Ctrl + Alt + F</b>' : ''}`);
  return Q.found.hits.map((h, i) => `<div class="item hit ${i === Q.sel ? 'sel' : ''}" data-act="hit-open" data-id="${i}" data-path="${esc(h.path)}" draggable="true" title="${esc(h.path)}">
    ${icon(h.dir ? 'folder' : 'file')}<div class="grow"><b>${esc(h.name.replace(/\.lnk$/i, ''))}</b><span class="dim">${esc(h.folder)}</span></div>
    <span class="num dim">${h.dir ? '' : L.fileSize(h.size)}</span><span class="num dim when">${fmtDate(h.at)}</span>
    ${act('hit-reveal', i, 'folder', 'Tampilkan di folder')}${act('hit-tray', i, 'tray', 'Taruh di Tray')}</div>`).join('')
    || empty(Q.scanning ? 'Belum ketemu. Pendataan berkas masih berjalan.' : 'Tidak ada nama berkas yang cocok.');
}
// Hanya daftar yang digambar ulang, supaya kolom ketik tidak kehilangan kursornya.
function showHits() {
  if (mode !== 'open' || tab !== 'search') return;
  put($('#findnote'), findNote());
  const list = $('#hits');
  if (list) { list.innerHTML = hitRows(); list.scrollTop = 0; }
}
function pickHit(step) {
  const rows = document.querySelectorAll('.hit');
  if (!rows.length) return;
  rows[Q.sel]?.classList.remove('sel');
  Q.sel = Math.max(0, Math.min(rows.length - 1, Q.sel + step));
  rows[Q.sel].classList.add('sel');
  rows[Q.sel].scrollIntoView({ block: 'nearest' });
}
function useHit(i, cmd) {
  const h = Q.found?.hits[i];
  if (!h) return;
  native(cmd, h.path);
  if (!pinned) close();
}

// ---------- Pemberitahuan ----------
function chime() {
  if (!S.set.sound) return;
  const ctx = new AudioContext();
  [659, 880].forEach((f, i) => {
    const o = ctx.createOscillator(), g = ctx.createGain(), t = ctx.currentTime + i * .22;
    o.frequency.value = f;
    g.gain.setValueAtTime(0, t);
    g.gain.linearRampToValueAtTime(.16, t + .02);
    g.gain.exponentialRampToValueAtTime(.001, t + .9);
    o.connect(g).connect(ctx.destination);
    o.start(t);
    o.stop(t + 1);
  });
  setTimeout(() => ctx.close(), 1500);
}
let alertTimer = 0;
// Pemberitahuan berupa data biasa agar bisa ditampilkan dan dijawab di monitor mana pun.
const EFFECTS = {
  'reminder.ok': a => { S.reminded.push({ at: Date.now(), text: a.title }); cheer(); },
  'reminder.snooze': a => S.reminders.push({ id: uid(), text: a.title, at: Date.now() + 5 * MIN, repeat: 'none', done: null }),
  'pomo.go': a => { if (!S.pomo.running) setPhase(a.phase, true); },
};
function pushAlert(a) {
  a.id = uid();
  native('relay', 'alert\n' + JSON.stringify(a));
  chime();
  addAlert(a);
}
function addAlert(a) {
  alerts.push(a);
  document.body.classList.add('waiting');
  if (mode === 'open') refresh(); else showAlert();
}
function dropAlert(id) {
  const i = alerts.findIndex(a => a.id === id);
  if (i < 0) return;
  alerts.splice(i, 1);
  document.body.classList.toggle('waiting', alerts.length > 0);
  if (mode === 'open') refresh(); else if (mode === 'alert') showAlert();
}
function showAlert() {
  const a = alerts[0];
  if (!a) return close();
  $('#alerttitle').textContent = a.title;
  $('#alerttext').textContent = a.text;
  $('#alertbtns').innerHTML = alertButtons(a);
  setMode('alert');
  native('alerting', '1');
  clearTimeout(alertTimer);
  // Tidak direspons: mengecil lagi, matanya tetap keemasan sampai dibuka.
  alertTimer = setTimeout(() => { if (mode === 'alert') { if (over) showAlertLater(); else close(); } }, 45000);
}
const showAlertLater = () => { alertTimer = setTimeout(() => mode === 'alert' && close(), 10000); };
const alertButtons = a => a.buttons.map(([label, key], i) =>
  `<button class="btn ${i ? '' : 'main'}" data-act="answer" data-id="${key}">${label}</button>`).join('');
function answer(key) {
  const a = alerts[0];
  EFFECTS[`${a.kind}.${key}`]?.(a);
  save();
  native('relay', 'answered\n' + a.id);
  dropAlert(a.id);
  tick();
}

// ---------- Detak ----------
let last = Date.now(), tickTimer = 0;
function tick() {
  clearTimeout(tickTimer);
  if (!S) return;
  const now = Date.now();
  if (leader) fire(now);
  live(now);
  const everySecond = mode === 'open' || S.pomo.running;
  // Diam: cukup bangun tiap pergantian menit (maks. 20 detik, agar pulih dari mode tidur).
  const wait = everySecond ? 1000 - now % 1000 : Math.min(20000, MIN - now % MIN);
  tickTimer = setTimeout(tick, wait + 5);
}
function fire(now) {
  const P = S.pomo;
  // Setelah komputer tidur, shalat yang lewat lebih dari 5 menit tidak diumumkan lagi.
  for (const a of L.prayerAlerts(Math.max(last, now - 5 * MIN), now, place(), S.set.prayer)) {
    const at = L.clockAt(a.at, place().tz);
    pushAlert({
      title: a.early ? `${a.name} ${S.set.prayer.lead} menit lagi` : `Waktu ${a.name}`,
      text: a.early ? `Masuk pukul ${at}` : `Pukul ${at}, ${S.set.city}`, buttons: [['Baik', 'ok']],
    });
  }
  last = Math.max(last, now);
  for (const r of S.reminders.filter(r => !r.done && r.at <= now)) {
    const text = r.text, was = r.at, next = L.nextRepeat(r.at, r.repeat, now);
    if (next) r.at = next; else r.done = now;
    save();
    pushAlert({
      title: text, text: `Pengingat ${fmtWhen(was)}`, kind: 'reminder', buttons: [['Selesai', 'ok'], ['Tunda 5 menit', 'snooze']],
    });
  }
  if (P.running && P.end <= now) finishPhase();
}

const PHASE = { focus: 'Fokus', short: 'Istirahat', long: 'Istirahat panjang' };
const phaseMs = p => S.set.pomo[p] * MIN;
const pomoLeft = () => S.pomo.running ? Math.max(0, S.pomo.end - Date.now()) : S.pomo.left;
function setPhase(phase, run) {
  Object.assign(S.pomo, { phase, running: run, left: phaseMs(phase), end: Date.now() + phaseMs(phase) });
  save();
}
function finishPhase() {
  const P = S.pomo, was = P.phase;
  if (was === 'focus') { cheer(); P.count++; S.focus.push({ at: P.end, min: S.set.pomo.focus, task: P.task }); }
  const next = L.nextPhase(was, P.count, S.set.pomo.every);
  setPhase(next, false);
  pushAlert({
    title: was === 'focus' ? 'Sesi fokus selesai' : 'Istirahat selesai',
    text: `Berikutnya: ${PHASE[next].toLowerCase()} ${S.set.pomo[next]} menit`,
    kind: 'pomo', phase: next, buttons: [['Mulai', 'go'], ['Nanti', 'ok']],
  });
}

// ---------- Format ----------
const F = o => { const f = new Intl.DateTimeFormat('id-ID', o); return t => f.format(t); };
const fmtLong = F({ weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' });
const fmtShort = F({ weekday: 'short', day: 'numeric' }), fmtDay = F({ day: 'numeric', month: 'short' });
const fmtDate = F({ day: 'numeric', month: 'short', year: 'numeric' });
const fmtDow = F({ weekday: 'short' }), fmtMonth = F({ month: 'long', year: 'numeric' });
const hm = t => { const d = new Date(t); return `${pad(d.getHours())}:${pad(d.getMinutes())}`; };
const ms = v => { const s = Math.ceil(v / 1000); return `${pad(Math.floor(s / 60))}:${pad(s % 60)}`; };
const clock = v => { const s = Math.floor(v / 1000); return `${Math.floor(s / 60)}:${pad(s % 60)}`; };
const fmtWhen = t => dayKey(t) === dayKey(Date.now()) ? hm(t) : `${fmtDay(t)}, ${hm(t)}`;
const until = v => { const m = Math.ceil(v / MIN); return m < 60 ? `${m} menit lagi` : `${Math.floor(m / 60)} jam ${m % 60} menit lagi`; };
const local = t => `${dayKey(t)}T${hm(t)}`;
const num = n => Number(n).toLocaleString('id-ID', { maximumFractionDigits: 2 });

// Hanya menyentuh teks yang berubah tiap detik, tanpa menggambar ulang panel.
const put = (el, text) => { if (el && el.textContent !== text) el.textContent = text; };
function live(now) {
  const P = S.pomo, next = L.nextPrayer(now, place(), S.set.prayer.fix), right = $('#idleright');
  const soon = next.at - now < 30 * MIN;
  put($('#idleleft'), hm(now));
  const playing = M?.playing && !soon && !P.running;
  put(right, playing ? '' : P.running ? ms(pomoLeft()) : soon ? next.name : fmtShort(now));
  right.className = playing ? 'cover' : soon || P.running ? 'hot' : '';
  if (playing) setCover(right); else right.style.backgroundImage = '';
  updateMood();
  document.body.classList.toggle('bare', !S.set.idleText);
  if (mode !== 'open') return;
  const text = {
    time: () => hm(now), sec: () => pad(new Date(now).getSeconds()), pomo: () => ms(pomoLeft()),
    prayer: () => `${next.name} ${L.clockAt(next.at, place().tz)}`, prayerin: () => until(next.at - now),
    mpos: () => clock(M ? L.position(M, now) : 0), mdur: () => clock(M?.dur || 0),
    wib: () => L.clockAt(now, 7), wita: () => L.clockAt(now, 8), wit: () => L.clockAt(now, 9), utc: () => L.clockAt(now, 0),
  };
  const seek = $('[data-seek]');
  if (seek && M && !dragging) seek.value = L.position(M, now);
  document.querySelectorAll('[data-live]').forEach(el => put(el, text[el.dataset.live]()));
}

// ---------- Ikon ----------
const ICON = {
  folder: 'M3 6h6l2 2h10v11H3z',
  music: 'M9 18V6l10-2v12M9 18a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0M19 16a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0', play: 'M8 5v14l11-7z', pause: 'M8 5v14M16 5v14',
  prev: 'M18 6v12l-9-6zM6 6v12', next: 'M6 6v12l9-6zM18 6v12', vol: 'M4 10v4h4l5 4V6L8 10zM16 9a4 4 0 0 1 0 6', mute: 'M4 10v4h4l5 4V6L8 10zM16 10l4 4M20 10l-4 4',
  tray: 'M4 13l3-8h10l3 8v6H4zM4 13h5a3 3 0 0 0 6 0h5', file: 'M6 3h8l4 4v14H6zM14 3v4h4',
  settings: 'M4 7h9M17 7h3M4 17h3M11 17h9M15 5v4M9 15v4',
  pin: 'M9 3h6l-1 7 4 3v2H6v-2l4-3zM12 15v6', del: 'M6 6l12 12M18 6 6 18', star: 'M12 4l2.4 5 5.6.7-4 3.9 1 5.4-5-2.7-5 2.7 1-5.4-4-3.9 5.6-.7z',
  search: 'M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14M16 16l5 5',
  left: 'M14 6l-6 6 6 6', right: 'M10 6l6 6-6 6', log: 'M12 5v14M5 12h14',
};
const icon = n => `<svg class="ic" viewBox="0 0 24 24" aria-hidden="true"><path d="${ICON[n]}"/></svg>`;
const act = (a, id, ic, label, cls = '') => `<button class="x ${cls}" data-act="${a}" data-id="${id}" title="${label}" aria-label="${label}">${icon(ic)}</button>`;
// Menu utama dan tab kecil di dalamnya. Tab terakhir tiap menu diingat di S.last.
const GROUPS = [
  ['cari', 'Cari', [['search']]],
  ['hari', 'Hari ini', [['today']]],
  ['tugas', 'Tugas', [['todo', 'To-Do'], ['reminder', 'Pengingat'], ['notes', 'Catatan']]],
  ['skp', 'SKP', [['skp', 'Rencana & realisasi'], ['recap', 'Rekap mingguan']]],
  ['waktu', 'Waktu', [['clock', 'Jam'], ['calendar', 'Kalender'], ['prayer', 'Shalat'], ['pomo', 'Pomodoro']]],
  ['simpanan', 'Simpanan', [['clips', 'Clipboard'], ['tray', 'Tray'], ['links', 'Pintasan']]],
  ['musik', 'Musik', [['music']]],
];
const groupOf = t => GROUPS.find(([, , tabs]) => tabs.some(([id]) => id === t));
const subTabs = () => {
  const tabs = groupOf(tab)?.[2] || [];
  return tabs.length < 2 ? '' : `<div class="subs">${tabs.map(([id, label]) => `<button data-act="tab" data-id="${id}" class="${id === tab ? 'on' : ''}" aria-pressed="${id === tab}">${label}</button>`).join('')}</div>`;
};
$('#nav').innerHTML = GROUPS.map(([id, label]) => `<button data-act="group" data-id="${id}">${label}</button>`).join('');
$('.tip.left').innerHTML = icon('pin');
$('.tip.right').innerHTML = icon('settings');

// ---------- Panel ----------
const ui = { year: new Date().getFullYear(), logFor: null, note: null, month: null, day: null, week: 0, copied: false, stat: {} };
const byDue = (a, b) => !!a.done - !!b.done || !!b.star - !!a.star || (a.due || '9').localeCompare(b.due || '9') || b.created - a.created;
const line = (label, value, go, cls = '') => go
  ? `<button class="line" data-act="tab" data-id="${go}"><span>${label}</span><span class="num ${cls}">${value}</span></button>`
  : `<div class="line"><span>${label}</span><span class="num ${cls}">${value}</span></div>`;
const todoRow = t => {
  const late = !t.done && t.due && t.due < dayKey(Date.now());
  return `<div class="item ${t.done ? 'done' : ''}"><input type="checkbox" data-act="todo-done" data-id="${t.id}" ${t.done ? 'checked' : ''} aria-label="Selesai">
    <input class="t" value="${esc(t.text)}" data-edit="todos.${t.id}.text" aria-label="Tugas">
    ${t.due ? `<span class="num ${late ? 'bad' : 'dim'}">${late ? 'Lewat ' : ''}${fmtDay(L.fromKey(t.due))}</span>` : ''}
    ${act('todo-star', t.id, 'star', 'Penting', t.star ? 'on' : '')}${act('del-todos', t.id, 'del', 'Hapus')}</div>`;
};
const empty = t => `<p class="empty">${t}</p>`;

const VIEWS = {
  search() {
    return `<div class="row"><input class="grow" id="find" data-find autofocus value="${esc(Q.text)}" placeholder="Cari nama berkas atau folder" aria-label="Cari nama berkas atau folder" spellcheck="false" autocomplete="off">
      <select data-findkind aria-label="Jenis">${KINDS.map(([k, l]) => `<option value="${k}" ${k === Q.kind ? 'selected' : ''}>${l}</option>`).join('')}</select></div>
      <div class="list" id="hits">${hitRows()}</div><span class="dim num" id="findnote">${findNote()}</span>`;
  },
  today() {
    const now = Date.now(), key = dayKey(now), h = new Date(now).getHours();
    const greet = h < 11 ? 'Selamat pagi' : h < 15 ? 'Selamat siang' : h < 18 ? 'Selamat sore' : 'Selamat malam';
    const due = S.todos.filter(t => !t.done && (!t.due || t.due <= key)).sort(byDue);
    const rem = S.reminders.filter(r => !r.done && dayKey(r.at) === key).sort((a, b) => a.at - b.at);
    const mins = S.focus.filter(f => dayKey(f.at) === key).reduce((s, f) => s + f.min, 0);
    return `<div class="cols" style="grid-template-columns:270px 1fr"><div>
      <h3>${greet}</h3><div class="big" data-live="time"></div><p>${fmtLong(now)}</p>
      <div style="margin-top:6px">${line('<span data-live="prayer"></span>', '<span data-live="prayerin"></span>', 'prayer', 'hot')}
      ${line('Fokus hari ini', `${mins} menit`, 'pomo')}
      ${line('Aktivitas SKP dicatat', S.logs.filter(l => dayKey(l.at) === key).length, 'skp')}
      ${line('Tugas selesai', S.todos.filter(t => t.done && dayKey(t.done) === key).length, 'todo')}</div></div>
      <div><h3>Perlu dikerjakan</h3><div class="list">${due.map(todoRow).join('') || empty('Tidak ada tugas untuk hari ini.')}
      ${rem.length ? `<h3 style="margin:12px 0 2px">Pengingat hari ini</h3>${rem.map(r => line(esc(r.text), hm(r.at), 'reminder')).join('')}` : ''}</div></div></div>`;
  },
  skp() {
    const items = S.skp.filter(s => s.year === ui.year), log = items.find(s => s.id === ui.logFor);
    const avg = items.length ? Math.round(items.reduce((n, s) => n + L.skpProgress(s, S.logs).pct, 0) / items.length) : 0;
    const head = `<div class="row">${act('skp-year', -1, 'left', 'Tahun sebelumnya')}<h2 class="num">SKP ${ui.year}</h2>${act('skp-year', 1, 'right', 'Tahun berikutnya')}
      <span class="grow"></span><span class="dim">${items.length ? `Rata-rata capaian ${avg}%` : ''}</span></div>`;
    if (log) {
      const p = L.skpProgress(log, S.logs), rows = S.logs.filter(l => l.skp === log.id).sort((a, b) => b.at - a.at);
      return `<div class="row">${act('skp-log', '', 'left', 'Kembali')}<h2 class="grow" style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${esc(log.title)}</h2>
        <span class="num dim">${num(p.done)} / ${num(log.target)} ${esc(log.unit)}</span></div>
        <form class="row" data-form="log"><input type="date" name="at" value="${dayKey(Date.now())}" required aria-label="Tanggal"><input class="grow" name="note" placeholder="Aktivitas yang dikerjakan" required autofocus>
        <input type="number" name="qty" value="1" min="0" step="any" required aria-label="Jumlah"><button class="btn main">Catat</button></form>
        <div class="list">${rows.map(l => `<div class="item"><span class="num dim" style="width:52px">${fmtDay(l.at)}</span>
        <input class="t" value="${esc(l.note)}" data-edit="logs.${l.id}.note" aria-label="Aktivitas"><span class="num">+${num(l.qty)}</span>${act('del-logs', l.id, 'del', 'Hapus')}</div>`).join('') || empty('Belum ada aktivitas. Catat realisasi pertama di atas.')}</div>`;
    }
    return `${head}<form class="row" data-form="skp"><input class="grow" name="title" placeholder="Rencana hasil kerja" required><input class="grow" name="indicator" placeholder="Indikator (opsional)">
      <input type="number" name="target" placeholder="Target" style="width:80px" min="0.01" step="any" required><input name="unit" placeholder="Satuan" style="width:90px" required><button class="btn main">Tambah</button></form>
      <div class="list">${items.map(s => { const p = L.skpProgress(s, S.logs); return `<div class="skp"><div class="row">
        <div class="item grow" style="border:0;padding:0;min-height:0"><input class="t" value="${esc(s.title)}" data-edit="skp.${s.id}.title" aria-label="Rencana hasil kerja"></div>
        <span class="num dim">${num(p.done)} / ${num(s.target)} ${esc(s.unit)}</span><b class="num" style="width:40px;text-align:right">${p.pct}%</b>
        <button class="btn" data-act="skp-log" data-id="${s.id}">Realisasi</button>${act('del-skp', s.id, 'del', 'Hapus')}</div>
        ${s.indicator ? `<span class="dim" style="padding-left:5px">${esc(s.indicator)}</span>` : ''}<div class="bar"><i style="width:${p.pct}%"></i></div></div>`; }).join('')
        || empty('Belum ada rencana hasil kerja tahun ini.')}</div>`;
  },
  todo() {
    const open = S.todos.filter(t => !t.done).length;
    return `<form class="row" data-form="todo"><input class="grow" name="text" placeholder="Tugas baru" required autofocus><input type="date" name="due" aria-label="Tenggat"><button class="btn main">Tambah</button></form>
      <div class="list">${[...S.todos].sort(byDue).map(todoRow).join('') || empty('Belum ada tugas.')}</div>
      <div class="row dim"><span class="grow">${open} belum selesai</span>${S.todos.some(t => t.done) ? '<span>Tugas selesai tersimpan untuk rekap mingguan</span>' : ''}</div>`;
  },
  reminder() {
    const rep = { none: 'Sekali', daily: 'Harian', workday: 'Hari kerja', weekly: 'Mingguan' };
    const list = S.reminders.filter(r => !r.done).sort((a, b) => a.at - b.at);
    return `<form class="row" data-form="reminder"><input class="grow" name="text" placeholder="Ingatkan saya untuk…" required autofocus>
      <input type="datetime-local" name="at" value="${local(Date.now() + 60 * MIN)}" required aria-label="Waktu">
      <select name="repeat" aria-label="Pengulangan">${Object.entries(rep).map(([k, v]) => `<option value="${k}">${v}</option>`).join('')}</select><button class="btn main">Tambah</button></form>
      <div class="list">${list.map(r => `<div class="item"><span class="num hot" style="width:104px">${fmtWhen(r.at)}</span><input class="t" value="${esc(r.text)}" data-edit="reminders.${r.id}.text" aria-label="Pengingat">
      <span class="dim">${rep[r.repeat]}</span>${act('del-reminders', r.id, 'del', 'Hapus')}</div>`).join('') || empty('Tidak ada pengingat aktif.')}</div>`;
  },
  notes() {
    const list = [...S.notes].sort((a, b) => b.updated - a.updated);
    const cur = S.notes.find(n => n.id === ui.note) || list[0];
    ui.note = cur?.id;
    return `<div class="cols" style="grid-template-columns:200px 1fr"><div><button class="btn" data-act="note-new">${icon('log')}Catatan baru</button>
      <div class="list">${list.map(n => `<button class="line" data-act="note-open" data-id="${n.id}" ${n === cur ? 'style="color:var(--sage)"' : ''}><span>${esc(n.text.trim().split('\n')[0] || 'Catatan kosong')}</span><span class="dim">${fmtDay(n.updated)}</span></button>`).join('')}</div></div>
      <div>${cur ? `<textarea data-note="${cur.id}" placeholder="Tulis di sini. Tersimpan otomatis." aria-label="Isi catatan" autofocus>${esc(cur.text)}</textarea>
      <div class="row"><span class="grow"></span><button class="btn" data-act="del-notes" data-id="${cur.id}">Hapus catatan</button></div>` : empty('Belum ada catatan.')}</div></div>`;
  },
  clock() {
    const z = (n, k) => line(n, `<span data-live="${k}"></span>`);
    return `<div class="cols" style="grid-template-columns:1fr 230px"><div style="align-items:center;justify-content:center;gap:4px"><div class="big" style="font-size:104px"><span data-live="time"></span><span class="dim" style="font-size:40px;margin-left:8px" data-live="sec"></span></div>
      <p style="font-size:15px">${fmtLong(Date.now())}</p></div><div style="gap:0;justify-content:center">${z('WIB', 'wib')}${z('WITA', 'wita')}${z('WIT', 'wit')}${z('UTC', 'utc')}</div></div>`;
  },
  calendar() {
    const today = dayKey(Date.now()), sel = ui.day || today, m = ui.month || (() => { const d = L.fromKey(sel); return new Date(d.getFullYear(), d.getMonth(), 1); })();
    const start = L.weekStart(m), days = Array.from({ length: 42 }, (_, i) => L.addDays(start, i));
    const busy = new Set([...S.todos.filter(t => t.due && !t.done).map(t => t.due), ...S.reminders.filter(r => !r.done).map(r => dayKey(r.at))]);
    const todos = S.todos.filter(t => t.due === sel).sort(byDue), rem = S.reminders.filter(r => !r.done && dayKey(r.at) === sel);
    return `<div class="cols" style="grid-template-columns:310px 1fr"><div><div class="row">${act('month', -1, 'left', 'Bulan sebelumnya')}<h2 class="grow" style="text-align:center">${fmtMonth(m)}</h2>${act('month', 1, 'right', 'Bulan berikutnya')}</div>
      <div class="cal"><h3>Sen</h3><h3>Sel</h3><h3>Rab</h3><h3>Kam</h3><h3>Jum</h3><h3>Sab</h3><h3>Min</h3>
      ${days.map(d => { const k = dayKey(d); return `<button data-act="day" data-id="${k}" class="${d.getMonth() !== m.getMonth() ? 'out' : ''} ${k === today ? 'today' : ''} ${k === sel ? 'sel' : ''} ${busy.has(k) ? 'has' : ''}">${d.getDate()}</button>`; }).join('')}</div></div>
      <div><h2>${fmtLong(L.fromKey(sel))}</h2><form class="row" data-form="todo"><input type="hidden" name="due" value="${sel}"><input class="grow" name="text" placeholder="Tugas pada tanggal ini" required><button class="btn main">Tambah</button></form>
      <div class="list">${rem.map(r => line(esc(r.text), hm(r.at), 'reminder', 'hot')).join('')}${todos.map(todoRow).join('')}${rem.length + todos.length ? '' : empty('Tidak ada agenda.')}</div></div></div>`;
  },
  prayer() {
    const now = Date.now(), p = place(), times = L.prayerTimes(now, p, S.set.prayer.fix), next = L.nextPrayer(now, p, S.set.prayer.fix);
    return `<div class="cols" style="grid-template-columns:270px 1fr"><div><h3>Berikutnya</h3><div class="big" style="font-size:38px" data-live="prayer"></div><p class="hot" data-live="prayerin"></p>
      <label style="margin-top:8px"><h3>Kota</h3><select data-set="city" style="width:100%;margin-top:4px">${[...Object.keys(CITIES).sort(), OWN].map(c => `<option ${c === S.set.city ? 'selected' : ''}>${c}</option>`).join('')}</select></label>
      ${S.set.city === OWN ? `<div class="row"><input type="number" step="any" min="-60" max="60" data-set="lat" value="${S.set.lat}" title="Lintang" aria-label="Lintang" style="width:86px"><input type="number" step="any" min="-180" max="180" data-set="lon" value="${S.set.lon}" title="Bujur" aria-label="Bujur" style="width:86px"><input type="number" step="any" min="-12" max="14" data-set="tz" value="${S.set.tz}" title="Zona UTC+" aria-label="Zona UTC+" style="width:64px"></div>` : ''}
      <label class="row"><span class="grow">Ingatkan lebih awal (menit)</span><input type="number" min="0" max="60" data-set="prayer.lead" value="${S.set.prayer.lead}" title="0 = tidak"></label>
      <label class="row"><span class="grow">Koreksi jadwal (menit)</span><input type="number" min="-10" max="10" data-set="prayer.fix" value="${S.set.prayer.fix}"></label>
      <p class="dim" style="font-size:12px">Kriteria Kemenag; jadwal daerah bisa beda 1–2 menit.</p></div>
      <div><div class="list">${Object.entries(times).map(([n, t]) => { const main = L.PRAYERS.includes(n), on = next.name === n && next.at === t; return `<div class="item"><span class="grow ${on ? 'hot' : main ? '' : 'dim'}">${n}</span>
      <b class="num ${on ? 'hot' : main ? '' : 'dim'}" style="font-size:15px">${L.clockAt(t, p.tz)}</b><span style="width:92px;display:flex;justify-content:flex-end">${main ? `<label class="row dim">Ingatkan<input type="checkbox" data-set="prayer.on.${n}" ${S.set.prayer.on[n] ? 'checked' : ''}></label>` : ''}</span></div>`; }).join('')}</div></div></div>`;
  },
  pomo() {
    const P = S.pomo, c = S.set.pomo, key = dayKey(Date.now()), today = S.focus.filter(f => dayKey(f.at) === key), task = S.todos.filter(t => !t.done).sort(byDue);
    const n = (k, l) => `<div class="line" style="align-items:center"><span>${l}</span><input type="number" min="1" max="${k === 'every' ? 12 : 180}" value="${c[k]}" data-set="pomo.${k}" aria-label="${l}"></div>`;
    return `<div class="cols" style="grid-template-columns:1fr 240px"><div style="align-items:center;justify-content:center"><h3 class="${P.phase === 'focus' ? 'hot' : 'good'}">${PHASE[P.phase]}</h3>
      <div class="big" style="font-size:88px" data-live="pomo"></div>
      <select data-pomotask aria-label="Tugas yang difokuskan" style="width:270px"><option value="">Tanpa tugas khusus</option>${task.map(t => `<option ${t.text === P.task ? 'selected' : ''}>${esc(t.text)}</option>`).join('')}</select>
      <div class="row" style="margin-top:6px"><button class="btn main" data-act="pomo-toggle" style="width:96px">${P.running ? 'Jeda' : P.left < phaseMs(P.phase) ? 'Lanjutkan' : 'Mulai'}</button><button class="btn" data-act="pomo-reset">Ulang</button><button class="btn" data-act="pomo-skip">Lewati</button></div></div>
      <div style="gap:0">${n('focus', 'Fokus (menit)')}${n('short', 'Istirahat (menit)')}${n('long', 'Istirahat panjang')}${n('every', 'Sesi per putaran')}
      ${line('Sesi hari ini', today.length)}${line('Total fokus', `${today.reduce((s, f) => s + f.min, 0)} menit`)}</div></div>`;
  },
  recap() {
    const at = L.addDays(Date.now(), ui.week * 7), r = L.weekRecap(S, at), t = r.total, cell = v => `<td class="${v ? '' : 'dim'}">${v || '–'}</td>`;
    const row = (l, f) => `<tr><td>${l}</td>${r.days.map(d => cell(d[f])).join('')}<td>${t[f]}</td></tr>`;
    return `<div class="row">${act('week', -1, 'left', 'Minggu sebelumnya')}<h2>${range(r)}</h2>${ui.week < 0 ? act('week', 1, 'right', 'Minggu berikutnya') : ''}<span class="grow"></span><button class="btn" data-act="copy">${ui.copied ? 'Tersalin' : 'Salin rekap'}</button></div>
      <table><tr><th></th>${r.days.map(d => `<th>${fmtDow(L.fromKey(d.key))}</th>`).join('')}<th>Total</th></tr>${row('Tugas selesai', 'todos')}${row('Fokus (menit)', 'focus')}${row('Aktivitas SKP', 'logs')}${row('Pengingat', 'reminders')}</table>
      <div class="cols" style="grid-template-columns:1fr 1fr"><div><h3>Aktivitas SKP</h3><div class="list">${r.logs.map(l => line(esc(l.note), `+${num(l.qty)}`)).join('') || '<p class="dim">Belum ada.</p>'}</div></div>
      <div><h3>Tugas selesai</h3><div class="list">${r.todos.map(x => line(esc(x.text), fmtDay(x.done))).join('') || '<p class="dim">Belum ada.</p>'}</div></div></div>`;
  },
  links() {
    const tile = x => `<div class="link"><button data-act="launch" data-id="${x.id}" title="${esc(x.target)}">
      <i>${x.kind === 'web' ? esc(x.name[0].toUpperCase()) : icon('folder')}</i><span>${esc(x.name)}</span></button>${act('del-links', x.id, 'del', 'Hapus')}</div>`;
    const group = (kind, none) => { const list = S.links.filter(x => x.kind === kind).sort(L.byHits); return list.length ? `<div class="links">${list.map(tile).join('')}</div>` : empty(none); };
    return `<form class="row" data-form="link"><input class="grow" name="url" placeholder="Alamat web, mis. youtube.com" required><input name="name" placeholder="Nama (opsional)" style="width:150px"><button class="btn main">Tambah</button>
      <button type="button" class="btn" data-act="pick-folder">${icon('folder')}Tambah folder</button></form>${ui.linkError ? '<p class="bad">Alamat web tidak dikenali.</p>' : ''}
      <div class="cols" style="grid-template-columns:1fr 1fr"><div><h3>Web, tersering di atas</h3><div class="list">${group('web', 'Belum ada web.')}</div></div>
      <div><h3>Folder, tersering di atas</h3><div class="list">${group('folder', 'Belum ada folder.')}</div></div></div>`;
  },
  music() {
    const key = (cmd, ic, label, on, cls = '') => `<button class="key ${cls}" data-act="media" data-id="${cmd}" title="${label}" aria-label="${label}" ${on ? '' : 'disabled'}>${icon(ic)}</button>`;
    const volume = V ? `<div class="row"><button class="x" data-act="mute" title="Bisukan" aria-label="Bisukan">${icon(V.muted ? 'mute' : 'vol')}</button>
      <input type="range" min="0" max="100" value="${V.muted ? 0 : V.level}" data-volume aria-label="Volume"><span class="num dim" style="width:36px;text-align:right">${V.muted ? 'Bisu' : V.level + '%'}</span></div>` : '';
    if (!M) return `<div class="card player"><i class="cover">${icon('music')}</i><div><h2>Tidak ada musik</h2><p class="dim">Putar lagu atau video di Spotify, browser, atau aplikasi lain. Kontrolnya muncul di sini.</p>${volume}</div></div>`;
    return `<div class="card player"><i class="cover" ${artUrl ? `style="background-image:url(${artUrl})"` : ''}>${artUrl ? '' : icon('music')}</i><div><span class="dim">${esc(M.app)}</span><h2>${esc(M.title || 'Tanpa judul')}</h2><p class="dim">${esc(M.artist)}</p>
      ${M.dur > 0 ? `<div class="row num dim"><span data-live="mpos"></span><input type="range" min="0" max="${M.dur}" step="1000" value="${L.position(M, Date.now())}" data-seek ${M.seek ? '' : 'disabled'} aria-label="Posisi lagu"><span data-live="mdur"></span></div>` : ''}
      <div class="row keys">${key('prev', 'prev', 'Sebelumnya', M.prev)}${key('toggle', M.playing ? 'pause' : 'play', M.playing ? 'Jeda' : 'Putar', true, 'play')}${key('next', 'next', 'Berikutnya', M.next)}</div>${volume}</div></div>`;
  },
  clips() {
    const pins = S.clips, texts = new Set(pins.map(p => p.text)), rest = C.filter(x => !texts.has(x.text));
    const card = (x, i, pinned) => { const kind = L.clipKind(x.text), color = kind === 'Warna' && CSS.supports('color', x.text.trim()); return `<div class="clip">
      <div class="row"><span class="grow dim">${kind}</span>${act(pinned ? 'clip-unpin' : 'clip-pin', i, 'pin', pinned ? 'Lepas sematan' : 'Sematkan', pinned ? 'on' : '')}${pinned ? '' : act('clip-del', i, 'del', 'Hapus')}</div>
      <button data-act="clip-copy" data-id="${pinned ? 'p' : 'h'}${i}" title="Klik untuk menyalin">${color ? `<i style="background:${esc(x.text.trim())}"></i>` : ''}<span class="${kind === 'Kode' ? 'code' : ''}">${esc(x.text.trim().slice(0, 300))}</span></button></div>`; };
    const cards = [...pins.map((x, i) => card(x, i, true)), ...rest.map(x => card(x, C.indexOf(x), false))].join('');
    return `<div class="row"><span class="dim grow">${ui.clipNote || (rest.length ? `${rest.length} salinan terakhir` : '')}</span>${rest.length ? '<button class="btn" data-act="clip-clear">Hapus riwayat</button>' : ''}</div>
      <div class="list">${cards ? `<div class="clips">${cards}</div>` : empty(S.set.clip ? 'Teks yang Anda salin muncul di sini dan hilang saat aplikasi ditutup. Sematkan yang ingin disimpan.' : 'Riwayat clipboard dimatikan di Setelan.')}</div>`;
  },
  tray() {
    const rows = S.tray.map(x => { const size = ui.stat[x.path], gone = size === '-'; return `<div class="item file ${gone ? 'gone' : ''}" ${gone ? '' : 'draggable="true"'} data-file="${x.id}" title="${esc(x.path)}">
      ${icon(size === 'd' ? 'folder' : 'file')}<span class="grow">${esc(L.baseName(x.path))}</span><span class="num ${gone ? 'bad' : 'dim'}">${gone ? 'Tidak ditemukan' : size ? L.fileSize(size) : ''}</span>
      ${gone ? '' : act('tray-reveal', x.id, 'folder', 'Tampilkan di folder')}${act('del-tray', x.id, 'del', 'Keluarkan dari Tray')}</div>`; }).join('');
    const live = S.tray.filter(x => ui.stat[x.path] !== '-').length;
    return `<div class="row"><span class="dim grow">${ui.trayNote || (S.tray.length ? 'Seret ke aplikasi lain untuk memakainya' : '')}</span><button class="btn" data-act="tray-pick">Pilih berkas</button></div>
      <div class="list">${rows || empty('Jatuhkan berkas ke poni untuk menaruhnya di sini. Berkas asli tidak dipindahkan.')}</div>
      ${S.tray.length ? `<div class="row"><div class="btn main grow" ${live ? 'draggable="true"' : ''} data-file="*">Seret semua (${live})</div><button class="btn" data-act="tray-copy">Salin berkas</button><button class="btn" data-act="tray-clear">Kosongkan</button></div>` : ''}`;
  },
  settings() {
    const s = S.set, check = (l, k, v) => `<label class="set"><span>${l}</span><input type="checkbox" data-set="${k}" ${v ? 'checked' : ''}></label>`;
    return `<h2>Setelan</h2>${saveError ? `<p class="bad">Data gagal disimpan: ${esc(saveError)}</p>` : ''}<div class="list">
      <label class="set"><span>Buka island saat</span><select data-set="openOn"><option value="hover" ${s.openOn === 'hover' ? 'selected' : ''}>Diarahkan atau diklik</option><option value="click" ${s.openOn === 'click' ? 'selected' : ''}>Diklik saja</option></select></label>
      ${check('Tampilkan jam dan info saat tertutup', 'idleText', s.idleText)}${check('Sembunyikan saat ada aplikasi layar penuh', 'hideFull', s.hideFull)}${check('Munculkan bar volume dan lagu baru', 'hud', s.hud)}${check('Simpan riwayat clipboard selama aplikasi berjalan', 'clip', s.clip)}${check('Bunyi pengingat', 'sound', s.sound)}
      <label class="set"><span>Jalankan saat Windows dimulai</span><input type="checkbox" data-autostart ${ui.autostart ? 'checked' : ''}></label>
      <div class="set"><span>Tutup aplikasi</span><button class="btn" data-act="quit">Keluar</button></div></div>`;
  },
};
const range = r => `${fmtDay(L.fromKey(r.days[0].key))} – ${fmtDay(L.fromKey(r.days[6].key))}`;

// Gambar ulang karena perubahan dari luar, tanpa mengganggu ketikan yang sedang berjalan.
const refresh = () => { if (typing()) setTimeout(refresh, 1500); else render(); };

function render(focus = false) {
  if (mode !== 'open') return;
  const view = $('#view'), scroll = view.querySelector('.list')?.scrollTop || 0, same = view.dataset.tab === tab;
  document.querySelectorAll('#nav button').forEach(b => b.classList.toggle('on', b.dataset.id === groupOf(tab)?.[0]));
  $('.tip.right').classList.toggle('on', tab === 'settings');
  $('.tip.left').classList.toggle('on', pinned);
  $('.tip.left').setAttribute('aria-pressed', pinned);
  const a = alerts[0];
  view.innerHTML = (a ? `<div class="row"><b class="hot">${esc(a.title)}</b><span class="dim grow">${esc(a.text)}</span>${alertButtons(a)}</div>` : '') + subTabs() + VIEWS[tab]();
  if (same) { const l = view.querySelector('.list'); if (l) l.scrollTop = scroll; }
  else { view.dataset.tab = tab; view.style.animation = 'none'; view.offsetWidth; view.style.animation = ''; }
  if (focus) view.querySelector('[autofocus]')?.focus();
  live(Date.now());
}

// ---------- Aksi ----------
const find = (list, id) => S[list].find(x => x.id === id);
const ACTIONS = {
  group(id) {
    const tabs = GROUPS.find(x => x[0] === id)[2], last = S.last[id];
    ACTIONS.tab(tabs.some(t => t[0] === last) ? last : tabs[0][0]);
  },
  tab(id) {
    const group = groupOf(id)?.[0];
    if (group && S.last[group] !== id) { S.last[group] = id; save(); }
    tab = id; ui.clipNote = ui.trayNote = ''; if (id === 'tray') askStat(); ui.logFor = null; ui.copied = ui.linkError = false; render(id === 'search');
  },
  pin() { pinned = !pinned; render(); if (!pinned && !over) leaveSoon(); },
  answer,
  quit: () => native('askquit'),
  media: cmd => native('media', cmd),
  mute: () => native('mute'),
  launch(id) { const x = find('links', id); x.hits++; save(); native('launch', x.target); if (!pinned) close(); },
  'pick-folder': () => native('pick', 'folder'),
  'clip-copy'(id) {
    const x = (id[0] === 'p' ? S.clips : C)[+id.slice(1)];
    if (!x) return;
    native('copy', x.text);
    ui.clipNote = 'Tersalin, tinggal tempel';
    render();
  },
  'clip-pin'(i) { const x = C[i]; if (x) { S.clips.unshift({ id: uid(), text: x.text }); save(); render(); } },
  'clip-unpin'(i) { S.clips.splice(+i, 1); save(); render(); },
  'clip-del'(i) { if (C[i]) native('clipdel', C[i].text); },
  'clip-clear': () => native('clipclear'),
  'hit-open': i => useHit(+i, 'openfile'),
  'hit-reveal': i => useHit(+i, 'reveal'),
  'hit-tray'(i) { addFiles([Q.found.hits[+i].path]); Q.note = 'Ditaruh di Tray'; put($('#findnote'), findNote()); },
  'tray-pick': () => native('pick', 'files'),
  'tray-reveal'(id) { native('reveal', find('tray', id).path); if (!pinned) close(); },
  'tray-copy'() { native('copyfiles', S.tray.map(x => x.path).join(SEP)); },
  'tray-clear'() { S.tray = []; save(); render(); },
  'todo-done'(id) { const t = find('todos', id); t.done = t.done ? null : Date.now(); if (t.done) cheer(); save(); render(); },
  'todo-star'(id) { const t = find('todos', id); t.star = !t.star; save(); render(); },
  'skp-year'(n) { ui.year += +n; render(); },
  'skp-log'(id) { ui.logFor = id; render(true); },
  'note-new'() { const n = { id: uid(), text: '', updated: Date.now() }; S.notes.push(n); ui.note = n.id; save(); render(true); },
  'note-open'(id) { ui.note = id; render(true); },
  month(n) { const d = ui.month || L.fromKey(ui.day || dayKey(Date.now())); ui.month = new Date(d.getFullYear(), d.getMonth() + +n, 1); render(); },
  day(k) { ui.day = k; ui.month = null; render(); },
  week(n) { ui.week += +n; ui.copied = false; render(); },
  copy() {
    const r = L.weekRecap(S, L.addDays(Date.now(), ui.week * 7)), t = r.total, box = document.createElement('textarea');
    const skpName = l => find('skp', l.skp)?.title || '';
    box.value = [`Rekap ${range(r)}`, `Tugas selesai: ${t.todos}`, `Fokus: ${t.focus} menit`, `Aktivitas SKP: ${t.logs}`, `Pengingat selesai: ${t.reminders}`, '',
      'Aktivitas SKP:', ...r.logs.map(l => `- ${fmtDay(l.at)}: ${l.note} (+${num(l.qty)}) [${skpName(l)}]`), '', 'Tugas selesai:', ...r.todos.map(x => `- ${x.text}`)].join('\n');
    document.body.append(box);
    box.select();
    ui.copied = document.execCommand('copy');
    box.remove();
    render();
  },
  'pomo-toggle'() {
    const P = S.pomo;
    if (P.running) { P.left = pomoLeft(); P.running = false; } else { P.end = Date.now() + P.left; P.running = true; }
    save(); render(); tick();
  },
  'pomo-reset'() { setPhase(S.pomo.phase, false); render(); },
  'pomo-skip'() { setPhase(L.nextPhase(S.pomo.phase, S.pomo.count, S.set.pomo.every), false); render(); },
};
// Hapus perlu klik kedua dalam 3 detik.
function remove(list, id, btn) {
  if (!btn.dataset.sure) {
    btn.dataset.sure = 1;
    btn.textContent = 'Hapus?';
    btn.className = 'btn bad';
    return setTimeout(() => { if (btn.isConnected) render(); }, 3000);
  }
  S[list] = S[list].filter(x => x.id !== id);
  if (list === 'skp') S.logs = S.logs.filter(l => l.skp !== id);
  save(); render();
}
function addLink(kind, target, name) {
  if (!S.links.some(x => x.target === target)) S.links.push({ id: uid(), kind, target, name, hits: 0 });
}
const FORMS = {
  todo: f => S.todos.push({ id: uid(), text: f.text, due: f.due, star: false, done: null, created: Date.now() }),
  reminder: f => S.reminders.push({ id: uid(), text: f.text, at: new Date(f.at).getTime(), repeat: f.repeat, done: null }),
  skp: f => S.skp.push({ id: uid(), title: f.title, indicator: f.indicator, target: +f.target, unit: f.unit, year: ui.year }),
  link(f) {
    const url = L.webUrl(f.url);
    ui.linkError = !url;
    if (url) addLink('web', url, f.name || new URL(url).hostname.replace(/^www\./, ''));
  },
  log: f => { S.logs.push({ id: uid(), skp: ui.logFor, note: f.note, qty: +f.qty, at: L.fromKey(f.at).getTime() + 12 * 60 * MIN }); cheer(); },
};

document.addEventListener('click', e => {
  const b = e.target.closest('[data-act]');
  if (b) {
    const { act: a, id } = b.dataset;
    if (a.startsWith('del-')) remove(a.slice(4), id, b); else ACTIONS[a](id);
  } else if (brief()) open();
});
document.addEventListener('submit', e => {
  e.preventDefault();
  const f = Object.fromEntries([...new FormData(e.target)].map(([k, v]) => [k, v.trim()]));
  const first = e.target.querySelector('input:required:not([type=date],[type=number])');
  if (first && !f[first.name]) return first.focus();
  FORMS[e.target.dataset.form](f);
  save(); render();
  $(`form[data-form=${e.target.dataset.form}] input:required:not([type=date],[type=number])`)?.focus();
  tick();
});
// Selama penggeser ditarik, panel tidak digambar ulang di bawah jari pengguna.
document.addEventListener('pointerdown', e => { dragging = e.target.matches('input[type=range]'); });
document.addEventListener('pointerup', () => { dragging = false; });
document.addEventListener('input', e => {
  if ('volume' in e.target.dataset) native('volume', e.target.value);
  if ('find' in e.target.dataset) { Q.text = e.target.value; return ask(); }
  const id = e.target.dataset.note;
  if (id) { Object.assign(find('notes', id), { text: e.target.value, updated: Date.now() }); save(250); }
});
document.addEventListener('change', e => {
  const el = e.target, d = el.dataset;
  if (d.edit) {
    const [list, id, key] = d.edit.split('.'), v = el.value.trim(), row = find(list, id);
    if (v) row[key] = v; else el.value = row[key];
    return save();
  }
  if ('findkind' in d) { Q.kind = el.value; ask(); return $('#find').focus(); }
  if ('seek' in d) return native('media', `seek ${Math.round(el.value)}`);
  if ('pomotask' in d) { S.pomo.task = el.value; return save(); }
  if ('autostart' in d) return native('autostart', el.checked ? '1' : '0');
  if (!d.set) return;
  const keys = d.set.split('.'), key = keys.pop(), at = keys.reduce((o, k) => o[k], S.set);
  let v = el.type === 'checkbox' ? el.checked : el.value;
  if (el.type === 'number' || el.type === 'range') {
    if (el.value === '' || !el.checkValidity()) { el.value = at[key]; return; }
    v = +v;
  }
  const untouched = d.set.startsWith('pomo.') && !S.pomo.running && S.pomo.left === phaseMs(S.pomo.phase);
  at[key] = v;
  if (untouched) S.pomo.left = phaseMs(S.pomo.phase);
  if (d.set === 'hideFull') native('hidefull', v ? '1' : '0');
  if (d.set === 'clip') native('clipwatch', v ? '1' : '0');
  save(); render();
});
// Menyeret berkas ke poni membuka Tray; melepasnya menaruh berkas di sana.
const hasFiles = e => !selfDrag && e.dataTransfer?.types.includes('Files');
// Hanya kelas CSS: menggambar ulang di tengah seretan menghilangkan target jatuhnya.
const setDropping = v => document.body.classList.toggle('dropping', v);
document.addEventListener('dragenter', e => {
  if (!S || !hasFiles(e)) return;
  setDropping(true);
  clearTimeout(hoverTimer);
  if (mode !== 'open') { open('tray'); askStat(); } else if (tab !== 'tray') ACTIONS.tab('tray');
});
document.addEventListener('dragover', e => { e.preventDefault(); if (e.dataTransfer) e.dataTransfer.dropEffect = hasFiles(e) ? 'copy' : 'none'; });
document.addEventListener('dragleave', e => { if (!e.relatedTarget) setDropping(false); });
document.addEventListener('drop', e => {
  e.preventDefault();
  if (S && hasFiles(e)) window.chrome.webview.postMessageWithAdditionalObjects('drop\n', [...e.dataTransfer.files]);
  setDropping(false);
});
// Seret keluar ditangani Windows, supaya berkasnya diterima Explorer dan aplikasi lain.
document.addEventListener('dragstart', e => {
  e.preventDefault();
  const path = e.target.closest?.('[data-path]')?.dataset.path;
  if (path) { selfDrag = true; return native('dragout', path); }
  const id = e.target.closest?.('[data-file]')?.dataset.file;
  if (!id) return;
  selfDrag = true;
  native('dragout', S.tray.filter(x => (id === '*' || x.id === id) && ui.stat[x.path] !== '-').map(x => x.path).join(SEP));
});
document.addEventListener('keydown', e => {
  const finding = e.target.id === 'find';
  if (e.key === 'Escape') { if (typing() && !finding) document.activeElement.blur(); else close(); }
  if (!finding || e.isComposing) return;
  const step = { ArrowDown: 1, ArrowUp: -1, PageDown: 6, PageUp: -6 }[e.key];
  if (step) { e.preventDefault(); pickHit(step); }
  if (e.key === 'Enter') useHit(Q.sel, e.ctrlKey ? 'reveal' : 'openfile');
});

// ---------- Pesan dari jendela ----------
const ON = {
  cur: b => onCursor(b.split(',')),
  open(to) {
    if (to || mode !== 'open') open(to);
    if (to === 'search') $('#find').select();
  },
  found(b) {
    const f = L.parseFound(b);
    if (f.token !== Q.token) return;
    Q.found = f;
    showHits();
  },
  index(b) {
    const was = Q.scanning, [count, scanning] = b.split(',').map(Number);
    Q.count = count;
    Q.scanning = !!scanning;
    if (mode !== 'open' || tab !== 'search') return;
    if (was && !scanning && Q.text.trim()) ask(); else put($('#findnote'), findNote());
  },
  hotkey: b => { Q.hotkey = b === '1'; },
  blur: () => { if (mode === 'open' && !pinned && !over) close(); },
  autostart: b => { ui.autostart = b === '1'; if (tab === 'settings') render(); },
  savefail: b => { saveError = b; tab = 'settings'; open('settings'); },
  quit: () => { flush(); native('exit'); },
  away: onAway,
  smile,
  sleepy: b => { sleepy = b === '1'; updateMood(); },
  art: b => { artUrl = b; },
  media: onMedia,
  volume: b => onVolume(b, false),
  volumehud: b => onVolume(b, true),
  clips: b => { C = L.parseClips(b); if (mode === 'open' && tab === 'clips') render(); },
  copyfail: () => { ui.clipNote = 'Gagal menyalin, coba lagi'; render(); },
  dropped(b) { addFiles(b.split(SEP)); if (mode !== 'open' || tab !== 'tray') open('tray'); else render(); },
  copiedfiles(b) { ui.trayNote = b ? `Gagal menyalin: ${esc(b)}` : 'Berkas tersalin, tinggal tempel'; render(); },
  dropfail(b) { ui.trayNote = `Berkas gagal diterima: ${esc(b)}`; render(); },
  dragdone: () => { selfDrag = false; },
  stat(b) { for (const row of b.split('\x1e')) { const [path, size] = row.split(SEP); ui.stat[path] = size; } if (tab === 'tray') refresh(); },
  folder(b) {
    addLink('folder', b, b.split('\\').filter(Boolean).pop() || b);
    save();
    open('links');
  },
  leader: b => { leader = b === '1'; },
  alert: b => addAlert(JSON.parse(b)),
  answered: dropAlert,
  sync(b) {
    if (!S) return;
    S = merge(fresh(), JSON.parse(b));
    native('clipwatch', S.set.clip ? '1' : '0');
    native('hidefull', S.set.hideFull ? '1' : '0');
    if (mode === 'open' && !typing()) render();
    tick();
  },
  data(b) {
    let got = {};
    if (b) try { got = JSON.parse(b); } catch { native('corrupt'); }
    S = merge(fresh(), got);
    native('clipwatch', S.set.clip ? '1' : '0');
    native('hidefull', S.set.hideFull ? '1' : '0');
    tick();
  },
};
window.chrome.webview.addEventListener('message', e => {
  const i = e.data.indexOf('\n');
  ON[e.data.slice(0, i)]?.(e.data.slice(i + 1));
});
drawShape('idle');
sendArea('near');
scheduleBlink();
native('ready');
})();
