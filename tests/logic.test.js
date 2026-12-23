const test = require('node:test');
const assert = require('node:assert');
const L = require('../ui/logic.js');

const kupang = { lat: -10.178, lon: 123.607, tz: 8 };
const jakarta = { lat: -6.2, lon: 106.8167, tz: 7 };
const at = (y, m, d, h = 0, i = 0) => new Date(y, m - 1, d, h, i).getTime();

test('urutan waktu shalat benar sepanjang tahun', () => {
  for (const place of [kupang, jakarta, { lat: 5.55, lon: 95.32, tz: 7 }, { lat: -2.53, lon: 140.72, tz: 9 }]) {
    for (let d = 0; d < 366; d++) {
      const p = L.prayerTimes(Date.UTC(2026, 0, 1, 4) + d * L.DAY, place);
      const v = Object.values(p);
      assert.ok(v.every(Number.isFinite));
      assert.deepEqual(v, [...v].sort((a, b) => a - b));
      assert.ok(p.Isya - p.Imsak < L.DAY);
    }
  }
});

test('setelah Isya, berikutnya Subuh esok hari', () => {
  const p = L.prayerTimes(Date.UTC(2026, 11, 23, 4), kupang);
  const n = L.nextPrayer(p.Isya, kupang);
  assert.equal(n.name, 'Subuh');
  assert.ok(n.at > p.Isya && n.at - p.Isya < 12 * 3600000);
});

test('pemberitahuan shalat tepat sekali, termasuk pengingat awal', () => {
  const set = { lead: 10, fix: 0, on: { Subuh: true, Dzuhur: true, Ashar: false, Maghrib: true, Isya: true } };
  const start = Date.UTC(2026, 11, 22, 16);
  const seen = [];
  for (let t = start; t < start + L.DAY; t += 20000) seen.push(...L.prayerAlerts(t, t + 20000, kupang, set));
  assert.equal(seen.length, 8);
  assert.ok(!seen.some(a => a.name === 'Ashar'));
});

test('pengulangan pengingat melewati akhir pekan dan yang terlewat', () => {
  const fri = at(2026, 12, 25, 8);
  assert.equal(L.nextRepeat(fri, 'workday', fri), at(2026, 12, 28, 8));
  assert.equal(L.nextRepeat(fri, 'daily', at(2026, 12, 30, 9)), at(2026, 12, 31, 8));
  assert.equal(L.nextRepeat(fri, 'weekly', fri), at(2027, 1, 1, 8));
  assert.equal(L.nextRepeat(fri, 'none', fri), null);
});

test('minggu dimulai Senin', () => {
  assert.equal(L.dayKey(L.weekStart(at(2026, 12, 27, 23))), '2026-12-21');
  assert.equal(L.dayKey(L.weekStart(at(2026, 12, 21))), '2026-12-21');
});

test('progres SKP dan fase pomodoro', () => {
  const logs = [{ skp: 'a', qty: 3 }, { skp: 'a', qty: 2 }, { skp: 'b', qty: 9 }];
  assert.deepEqual(L.skpProgress({ id: 'a', target: 20 }, logs), { done: 5, pct: 25 });
  assert.equal(L.skpProgress({ id: 'b', target: 4 }, logs).pct, 100);
  assert.equal(L.nextPhase('focus', 3, 4), 'short');
  assert.equal(L.nextPhase('focus', 4, 4), 'long');
  assert.equal(L.nextPhase('long', 4, 4), 'focus');
});

test('rekap hanya menghitung minggu yang dipilih', () => {
  const s = {
    todos: [{ done: at(2026, 12, 23, 9) }, { done: at(2026, 12, 20, 9) }, { done: null }],
    logs: [{ at: at(2026, 12, 21) }], focus: [{ at: at(2026, 12, 27, 23, 59), min: 25 }], reminded: [],
  };
  const r = L.weekRecap(s, at(2026, 12, 23));
  assert.deepEqual(r.total, { todos: 1, focus: 25, logs: 1, reminders: 0 });
  assert.equal(r.days[6].focus, 25);
});

test('pintasan hanya menerima alamat web dan diurutkan dari yang tersering', () => {
  assert.equal(L.webUrl('youtube.com'), 'https://youtube.com/');
  assert.equal(L.webUrl('http://localhost:8000/a'), 'http://localhost:8000/a');
  for (const bad of ['', 'dua kata', 'file:///C:/x.exe', 'javascript:alert(1)', 'halo']) assert.equal(L.webUrl(bad), null);
  const s = [{ name: 'b', hits: 1 }, { name: 'a', hits: 1 }, { name: 'c', hits: 5 }].sort(L.byHits);
  assert.equal(s.map(x => x.name).join(''), 'cab');
});

test('pesan musik dibaca dan posisinya berjalan hanya saat diputar', () => {
  const msg = p => [p, 'Judul', 'Artis', 'SpotifyAB.SpotifyMusic_x!Spotify', 1000, 5000, 100000, 1, 1, 0].join('\x1f');
  const m = L.parseMedia(msg(1));
  assert.equal(m.app, 'Spotify');
  assert.equal(L.position(m, 102000), 3000);
  assert.equal(L.position(m, 999999), 5000);
  assert.equal(L.position(L.parseMedia(msg(0)), 102000), 1000);
  assert.equal(L.parseMedia(''), null);
});

test('clipboard dibaca utuh dan jenisnya dikenali', () => {
  assert.deepEqual(L.parseClips('5\x1fa\nb\x1e4\x1fc'), [{ at: 5, text: 'a\nb' }, { at: 4, text: 'c' }]);
  assert.deepEqual(L.parseClips(''), []);
  const kinds = { '#FF9F0A': 'Warna', 'rgb(1, 2, 3)': 'Warna', 'https://a.id/x?y=1': 'Tautan', 'a@b.id': 'Email', 'const a = 1;': 'Kode', 'npm run dev': 'Kode', 'Rapat jam 9; bawa laptop': 'Teks', '#rapat': 'Teks' };
  for (const [text, kind] of Object.entries(kinds)) assert.equal(L.clipKind(text), kind, text);
});

test('nama dan ukuran berkas', () => {
  assert.equal(L.baseName('D:\\Data\\lap oran.pdf'), 'lap oran.pdf');
  assert.equal(L.fileSize('d'), 'Folder');
  assert.equal(L.fileSize('532'), '532 B');
  assert.equal(L.fileSize('2411725'), '2,3 MB');
});

test('hasil pencarian berkas', () => {
  const f = L.parseFound('t1\x1f42\x1f3.5\x1eC:\\A\\b.pdf\x1f900\x1f1000\x1eC:\\A\x1fd\x1f0');
  assert.deepEqual([f.token, f.total, f.ms, f.hits.length], ['t1', 42, 3.5, 2]);
  assert.deepEqual(f.hits[0], { path: 'C:\\A\\b.pdf', name: 'b.pdf', folder: 'C:\\A', dir: false, size: '900', at: 1000 });
  assert.equal(f.hits[1].dir, true);
  assert.equal(L.parseFound('t\x1f0\x1f0.1').hits.length, 0);
});
