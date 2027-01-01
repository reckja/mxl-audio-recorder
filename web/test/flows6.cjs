// Punkt 29: NMOS-Eingaenge ohne feste Spurbreite (Verbunden mit, Format und Name folgen dem Sender)
const { chromium } = require('playwright');
const path = require('path');
const URL_INDEX = 'file://' + path.resolve(__dirname, '..', 'dist', 'index.html');
const fs = require('fs'); const cp = require('child_process');
const OUT = path.resolve(__dirname, '..', 'screenshots') + '/';
const TMP = '/tmp/arec-test-' + process.pid; fs.mkdirSync(TMP, { recursive: true });
let fails = 0; const errs = []; const reqs = [];
const ok = (name, cond, info = '') => { if (!cond) fails++; console.log((cond ? 'PASS ' : 'FAIL ') + name + (info !== '' ? '  ' + info : '')); };
const URL = URL_INDEX;

async function open(b, opts = {}) {
  const ctx = opts.ctx ?? await b.newContext({ viewport: { width: 1600, height: 900 }, acceptDownloads: true });
  const p = await ctx.newPage();
  p.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') errs.push(m.type() + ': ' + m.text()); });
  p.on('pageerror', (e) => errs.push('pageerror: ' + e.message));
  p.on('request', (r) => { if (!r.url().startsWith('file:') && !r.url().startsWith('data:') && !r.url().startsWith('blob:')) reqs.push(r.url()); });
  if (opts.clock) { await p.clock.install({ time: 0 }); await p.clock.resume(); }
  await p.goto(URL); await p.waitForTimeout(500);
  return p;
}
const H = (p) => ({
  sleep: (ms) => p.waitForTimeout(ms),
  clip: (label) => p.locator(`[data-slot=timeline-clip][data-label="${label}"]`).first(),
  head: (label) => p.locator(`[data-slot=timeline-clip][data-label="${label}"] [data-slot=timeline-clip-header]`).first(),
  nclips: () => p.locator('[data-slot=timeline-clip]').count(),
  sel: async () => (await p.locator('[data-selinfo]').textContent()).trim(),
  toast: async () => (await p.locator('.toast').first().textContent({ timeout: 400 }).catch(() => '')) || '',
  hdr: (id) => p.locator(`[data-track-id="${id}"]`),
  scrollV: (y) => p.evaluate((y) => { document.querySelector('[data-slot=timeline-viewport]').scrollTop = y; }, y),
  menu: async () => { await p.locator('.iconbtn[aria-haspopup=menu]').click(); },
  closeMenu: async () => { await p.mouse.click(700, 520); },
});
async function drag(p, from, dx, dy, steps = 10) {
  const bb = await from.boundingBox(); const x = bb.x + Math.min(40, bb.width / 2), y = bb.y + bb.height / 2;
  await p.mouse.move(x, y); await p.mouse.down();
  for (let i = 1; i <= steps; i++) await p.mouse.move(x + (dx * i) / steps, y + (dy * i) / steps);
  await p.mouse.up(); await p.waitForTimeout(200);
}


const rec = (p) => p.locator('.tbtn.recbtn');
const stop = (p) => p.locator('.tbtn[title^="Stop"]').click();
const chip = (p, id) => p.locator(`[data-conn="${id}"]`);
const chipTxt = async (p, id) => ((await chip(p, id).textContent()) || '').trim();
const connect = async (p, id, opt) => { await chip(p, id).click(); await p.waitForTimeout(120); await p.locator(`[data-conn-opt="${opt}"]`).click(); await p.waitForTimeout(150); };
const fmtOf = async (p, id) => ((await p.locator(`[data-track-id="${id}"] [data-fmt-badge]`).textContent()) || '').trim();
const nameOf = async (p, id) => ((await p.locator(`[data-track-id="${id}"] .tname`).textContent()) || '').trim();
const createTrack = async (p, name, sender) => {
  const before = await p.evaluate(() => [...document.querySelectorAll('[data-conn]')].map((e) => e.dataset.conn));
  await p.locator('[data-create=track]').click();
  await p.locator('[data-create-name]').fill(name);
  if (sender) await p.locator('[data-create-sender]').selectOption(sender);
  await p.locator('[data-create-ok]').click(); await p.waitForTimeout(250);
  const after = await p.evaluate(() => [...document.querySelectorAll('[data-conn]')].map((e) => e.dataset.conn));
  return after.find((x) => !before.includes(x));
};

(async () => {
  const b = await chromium.launch();

  // ---- A Anlegen: neuer Eingang, nichts verbunden, Verbindung setzt Format und Namen
  { const p = await open(b); const h = H(p);
    ok('A demo tracks start connected (18 chips, none unconnected)', (await p.locator('[data-conn]').count()) === 18 && (await p.locator('[data-conn-state=none]').count()) === 0);
    await p.locator('[data-create=track]').click(); await h.sleep(150);
    ok('A create dialog announces a new receiver (no fixed slot)', /neuer Empfänger/.test(await p.locator('[data-create-input]').textContent()), await p.locator('[data-create-input]').textContent());
    ok('A create dialog offers a sender choice, default not connected', (await p.locator('[data-create-sender]').inputValue()) === '');
    await p.locator('[data-create-name]').fill('Spur 19');
    await p.locator('[data-create-sender]').selectOption('snd-sur');
    ok('A choosing a sender locks the format select to the sender format', (await p.locator('[data-create-format]').isDisabled()) && (await p.locator('[data-create-format]').inputValue()) === '5.1');
    await p.locator('[data-create-ok]').click(); await h.sleep(250);
    const id = await p.evaluate(() => [...document.querySelectorAll('[data-conn]')].map((e) => e.dataset.conn).find((x) => !/^t-(mod|g1|g2|kick|snare|hat|tom1|tom2|oh|keys|git|lcr|pubst|pub51|room|plst|pl51|atmos)$/.test(x)));
    ok('A new track is connected, format 5.1 and name from the sender', !!id && (await fmtOf(p, id)) === '5.1' && (await nameOf(p, id)) === 'Surround Mix' && /Surround Mix · 6 ch/.test(await chipTxt(p, id)));
    // zweite Spur: nichts verbunden, dann nachtraeglich verbinden
    const id2 = await createTrack(p, 'Spur 20');
    ok('A track created without sender shows "nichts verbunden"', (await chipTxt(p, id2)) === 'nichts verbunden' && (await chip(p, id2).getAttribute('data-conn-state')) === 'none');
    await connect(p, id2, 'snd-pb');
    ok('A connecting later sets stereo and the sender name (name was not typed)', (await fmtOf(p, id2)) === 'Stereo' && (await nameOf(p, id2)) === 'Playback Stereo');
    await connect(p, id2, 'none');
    ok('A disconnecting keeps the format and shows nichts verbunden', (await chipTxt(p, id2)) === 'nichts verbunden' && (await fmtOf(p, id2)) === 'Stereo');
    await p.close(); }

  // ---- B Name vom Benutzer bleibt, demo names bleiben
  { const p = await open(b); const h = H(p);
    const id = await createTrack(p, 'Spur 19');
    await h.hdr(id).locator('.tname').click(); await h.sleep(80);
    await p.keyboard.press('Control+a'); await p.keyboard.type('Meine Spur'); await p.keyboard.press('Enter'); await h.sleep(150);
    await connect(p, id, 'snd-sur');
    ok('B renamed track keeps its name but takes the format (5.1)', (await nameOf(p, id)) === 'Meine Spur' && (await fmtOf(p, id)) === '5.1');
    ok('B the connection toast names sender, channels and format', /verbunden mit Surround Mix \(6 ch/.test(await h.toast()), await h.toast());
    await h.hdr('t-keys').locator('.tname').click().catch(() => {});
    await p.keyboard.press('Escape');
    await connect(p, 't-keys', 'snd-pb');
    ok('B demo track keeps its given name when connected', (await nameOf(p, 't-keys')) === 'Keys' && (await fmtOf(p, 't-keys')) === 'Stereo');
    await p.close(); }

  // ---- C Kanalzahl -> Format
  { const p = await open(b); const h = H(p);
    await connect(p, 't-atmos', 'none'); // 12 Kanaele frei machen: Summe 42
    const id = await createTrack(p, 'Spur 19');
    const want = [['snd-ic', 'Mono'], ['snd-pb', 'Stereo'], ['snd-odd3', '3.0'], ['snd-amb', '4.0 Quadro'], ['snd-odd5', '5 ch'], ['snd-sur', '5.1'], ['snd-mic', '7.1'], ['snd-imm', '7.1.4']];
    for (const [s, f] of want) { await connect(p, id, s); const got = await fmtOf(p, id); ok(`C sender ${s} gives format ${f}`, got === f || got === f.replace(' ch', ''), got); }
    await connect(p, id, 'snd-odd5'); await p.locator(`[data-track-id="${id}"] button.chev`).click().catch(() => {}); await h.sleep(150);
    const chn = await p.locator('.chname').allTextContents();
    ok('C a 5 ch block expands into 5 plain numbered channels', JSON.stringify(chn.filter((x) => /^[1-5]$/.test(x.trim())).map((x) => x.trim())) === '["1","2","3","4","5"]', chn.join(','));
    await p.close(); }

  // ---- D 64-Kanal-Grenze
  { const p = await open(b); const h = H(p);
    const a = await createTrack(p, 'Spur 19'); const c = await createTrack(p, 'Spur 20');
    await connect(p, a, 'snd-mic'); // 54 + 8 = 62
    ok('D 54 + 8 = 62 channels is accepted', (await chipTxt(p, a)).includes('Stage Mics') && (await fmtOf(p, a)) === '7.1');
    await chip(p, c).click(); await h.sleep(120);
    ok('D the popup marks senders that would exceed 64', (await p.locator('[data-conn-opt="snd-mic"].toomany').count()) === 1 && (await p.locator('[data-conn-opt="snd-sur"].toomany').count()) === 1 && (await p.locator('[data-conn-opt="snd-pb"].toomany').count()) === 0);
    await p.locator('[data-conn-opt="snd-mic"]').click(); await h.sleep(150);
    ok('D 62 + 8 = 70 is rejected with a toast and nothing changes', /abgelehnt/.test(await h.toast()) && (await chipTxt(p, c)) === 'nichts verbunden', await h.toast());
    await connect(p, c, 'snd-pb');
    ok('D 62 + 2 = 64 is accepted (limit is inclusive)', (await chipTxt(p, c)).includes('Playback Stereo'));
    await p.close(); }

  // ---- E Sperren
  { const p = await open(b); const h = H(p);
    await chip(p, 't-mod').click(); await h.sleep(150);
    ok('E armed track: no popup, toast says it is armed', /scharf/.test(await h.toast()) && (await p.locator('[data-conn-pop]').count()) === 0, await h.toast());
    await rec(p).click(); await h.sleep(900);
    await chip(p, 't-mod').click(); await h.sleep(150);
    ok('E recording track: no popup, toast says it is recording', /nimmt auf/.test(await h.toast()) && (await p.locator('[data-conn-pop]').count()) === 0 && (await chipTxt(p, 't-mod')).includes('Moderation'), await h.toast());
    await stop(p); await h.sleep(200); await p.locator('[data-take-name]').press('Enter'); await h.sleep(300);
    await p.getByRole('button', { name: 'Show-Mode' }).click(); await h.sleep(150);
    await chip(p, 't-keys').click(); await h.sleep(150);
    ok('E show mode: no popup, toast says locked', /Show-Mode gesperrt/.test(await h.toast()) && (await p.locator('[data-conn-pop]').count()) === 0, await h.toast());
    await p.close(); }

  // ---- F Format von Hand nur bei nicht verbundenem, leerem Eingang
  { const p = await open(b); const h = H(p);
    const id = await createTrack(p, 'Spur 19', 'snd-pb');
    await p.locator(`[data-track-id="${id}"] [data-fmt-badge]`).click(); await h.sleep(150);
    ok('F connected track: format click gives toast, no menu', /folgt der Verbindung/.test(await h.toast()) && (await p.locator('.fmtitem').count()) === 0, await h.toast());
    await connect(p, id, 'none');
    await p.locator(`[data-track-id="${id}"] [data-fmt-badge]`).click(); await h.sleep(150);
    ok('F not connected and empty: format menu opens', (await p.locator('.fmtitem').count()) > 3);
    await p.locator('.fmtitem', { hasText: '7.1.4' }).first().click(); await h.sleep(150);
    ok('F manual format is applied', (await fmtOf(p, id)) === '7.1.4');
    await p.close(); }

  // ---- G CSV
  { const p = await open(b); const h = H(p);
    const id = await createTrack(p, 'Spur 19', 'snd-pb'); const id2 = await createTrack(p, 'Spur 20');
    await h.menu(); await p.locator('[data-menu=csv]').click(); await h.sleep(200);
    const lines = (await p.locator('[data-csv-export]').inputValue()).trim().split('\n');
    const mod = lines.findIndex((l) => /;Moderation;/.test(l)); const n20 = lines.findIndex((l) => /;Spur 20;/.test(l));
    lines[mod] = lines[mod].replace(/;Mono$/, ';Stereo'); lines[n20] = lines[n20].replace(/;Mono$/, ';5.1');
    await p.locator('[data-csv-import]').fill(lines.join('\n')); await h.sleep(250);
    const prev = await p.locator('[data-csv-preview]').textContent();
    ok('G connected row: row error "folgt der Verbindung"', (await p.locator('[data-csv-row].rowerr').count()) === 1 && /folgt der Verbindung/.test(prev), prev.slice(0, 200));
    await p.locator('[data-csv-apply]').click(); await h.sleep(300);
    ok('G not connected row: format applied; connected row unchanged', (await fmtOf(p, id2)) === '5.1' && (await fmtOf(p, 't-mod')) === 'Mono');
    await p.close(); }

  // ---- H Clip behaelt sein Format, Badge
  { const p = await open(b); const h = H(p);
    await rec(p).click(); await h.sleep(4500); await stop(p); await h.sleep(200); await p.locator('[data-take-name]').press('Enter'); await h.sleep(300);
    await p.locator('[data-learn="arm_track:t-mod"]').click(); await h.sleep(150);
    ok('H before connecting: no foreign-format badge', (await p.locator('[data-clip-fmt]').count()) === 0);
    await connect(p, 't-mod', 'snd-pb');
    ok('H track is now stereo, name unchanged', (await fmtOf(p, 't-mod')) === 'Stereo' && (await nameOf(p, 't-mod')) === 'Moderation');
    const bd = await p.locator('[data-clip-fmt]').count();
    ok('H the older mono clip carries a format badge', bd >= 1 && (await p.locator('[data-clip-fmt]').first().getAttribute('data-clip-fmt')) === 'mono', String(bd));
    await connect(p, 't-mod', 'none');
    await p.locator('[data-track-id="t-mod"] [data-fmt-badge]').click(); await h.sleep(150);
    ok('H not connected but with clips: format refused with the clips hint', /nur bei leeren Spuren/.test(await h.toast()) && (await p.locator('.fmtitem').count()) === 0, await h.toast());
    await connect(p, 't-mod', 'snd-ic');
    ok('H back to a mono sender: badge disappears again', (await p.locator('[data-clip-fmt]').count()) === 0);
    await p.close(); }

  // ---- I Verbindungsstatus: grau / gruen / orange / scharf ohne Verbindung
  { const p = await open(b); const h = H(p);
    ok('I demo: connected tracks show the green dot, none orange yet', (await p.locator('[data-cstat=sig]').count()) === 18 && (await p.locator('[data-cstat=nosig]').count()) === 0);
    await h.sleep(2400);
    ok('I after about 2 s the silent source turns orange (connected, no signal)', (await p.locator('[data-cstat=nosig]').count()) === 1 && (await p.locator('[data-cstat-for="t-g2"]').getAttribute('data-cstat')) === 'nosig' && (await p.locator('[data-cstat=sig]').count()) === 17);
    ok('I group headers summarise connected tracks', (await p.locator('[data-gconn]').count()) >= 3 && /^\d+\/\d+ verbunden/.test(((await p.locator('[data-gconn]').first().textContent()) || '').trim()), await p.locator('[data-gconn]').first().textContent());
    const id = await createTrack(p, 'Spur 19');
    ok('I new unconnected track: grey dot', (await p.locator(`[data-cstat-for="${id}"]`).getAttribute('data-cstat')) === 'none' && (await p.locator('[data-armnone]').count()) === 0);
    await p.locator(`[data-learn="arm_track:${id}"]`).click(); await h.sleep(150);
    ok('I armed but not connected: red warning and frame', (await p.locator(`[data-cstat-for="${id}"]`).getAttribute('data-cstat')) === 'armnone' && (await p.locator(`[data-track-id="${id}"] [data-armnone]`).count()) === 1 && /nichts verbunden/.test(await p.locator(`[data-cstat-for="${id}"]`).textContent()));
    await p.locator(`[data-learn="arm_track:${id}"]`).click(); await h.sleep(100);
    await p.getByRole('button', { name: 'Alle scharf' }).click(); await h.sleep(150);
    ok('I Alle scharf: toast counts the unconnected tracks', /Alle scharf: 1 Spur ist nicht verbunden/.test(await h.toast()), await h.toast());
    await rec(p).click(); await h.sleep(900);
    ok('I recording starts anyway (warning only)', (await p.locator('.tbtn[title^="Stop"]').count()) === 1);
    await stop(p); await h.sleep(200); await p.locator('[data-take-name]').press('Enter'); await h.sleep(300);
    await p.getByRole('button', { name: 'Show-Mode' }).click(); await h.sleep(150);
    ok('I show mode: the status stays visible', (await p.locator('[data-cstat]').count()) === 19 && (await p.locator('[data-cstat=armnone]').count()) === 1);
    await p.close(); }

  // ---- J Screenshot
  { const p = await open(b); const h = H(p);
    const id = await createTrack(p, 'Spur 19');
    await p.locator(`[data-learn="arm_track:${id}"]`).click(); await h.sleep(2500);
    await p.locator(`[data-track-id="${id}"]`).scrollIntoViewIfNeeded();
    await chip(p, 't-keys').click(); await h.sleep(250);
    await p.screenshot({ path: OUT + 'inputs.png' });
    await p.keyboard.press('Escape'); await h.sleep(100);
    await p.close(); }

  await b.close();
  const uniq = [...new Set(errs)];
  console.log(uniq.join('\n') || 'no console errors');
  console.log('external requests: ' + (reqs.length ? reqs.join(', ') : 'none'));
  ok('console clean', uniq.length === 0);
  ok('no external requests', reqs.length === 0);
  console.log(fails ? `${fails} FAILED` : 'ALL PASSED');
  process.exit(fails ? 1 : 0);
})().catch((e) => { console.error(e); process.exit(2); });
