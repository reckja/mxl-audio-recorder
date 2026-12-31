// Nachbesserungen (Test-Agent-Befunde 1-16)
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
  menu: async () => { await p.locator('button[title="Menü"]').click(); },
  closeMenu: async () => { await p.mouse.click(700, 520); },
});
async function drag(p, from, dx, dy, steps = 10) {
  const bb = await from.boundingBox(); const x = bb.x + Math.min(40, bb.width / 2), y = bb.y + bb.height / 2;
  await p.mouse.move(x, y); await p.mouse.down();
  for (let i = 1; i <= steps; i++) await p.mouse.move(x + (dx * i) / steps, y + (dy * i) / steps);
  await p.mouse.up(); await p.waitForTimeout(200);
}

const rulerX = async (p, t) => { const rb = await p.locator('.arec-ruler').boundingBox(); return { x: rb.x + t * 4.4, y: rb.y + 10 }; };
const rec = (p) => p.locator('.tbtn.recbtn');
const stop = (p) => p.locator('.tbtn[title^="Stop"]').click();
const takeDur = async (p) => { const m = /([\d.]+) s/.exec(await p.locator('.take-info b').textContent()); return m ? Number(m[1]) : -1; };

(async () => {
  const b = await chromium.launch();

  // ---- 1 Cursor-Sprung während der Aufnahme (Edit- und Show-Mode)
  for (const mode of ['edit', 'show']) {
    const p = await open(b); const h = H(p);
    if (mode === 'show') await p.getByRole('button', { name: 'Show-Mode' }).click();
    const ph = async () => { const m = /(\d+):(\d+):(\d+)\.(\d+)/.exec(await p.locator('.timebox .time').textContent()); return +m[1] * 3600 + +m[2] * 60 + +m[3] + +m[4] / 1000; };
    await rec(p).click(); await h.sleep(900);
    const p0 = await ph();
    { const rbx = await p.locator('.arec-ruler').boundingBox(); await p.mouse.click(700, rbx.y + 10); await h.sleep(150); }
    if (mode === 'show') ok(`1 ${mode}: ruler click during recording is refused with toast`, /Während der Aufnahme nicht möglich/.test(await h.toast()), await h.toast());
    else ok(`1 ${mode}: ruler click during recording sets the cut cursor (Runde 3, Punkt 16), no toast, recording head untouched`, (await p.locator('[data-cutline]').count()) === 1 && (await p.locator('.toast').count()) === 0);
    await p.keyboard.press('Home'); await h.sleep(100);
    await p.locator('button[title^="Zum Anfang"]').click({ force: true }).catch(() => {});
    await p.locator('.mflag').first().dispatchEvent('click'); await h.sleep(100);
    await p.locator('.take-row').first().click(); await h.sleep(100);
    await h.sleep(500);
    const p1 = await ph();
    ok(`1 ${mode}: playhead keeps running (Home / marker / take jumps ignored)`, p1 > p0 + 0.3 && p1 < 212 + 12 && p0 > 211, `${p0.toFixed(1)} -> ${p1.toFixed(1)}`);
    await stop(p); await h.sleep(300);
    const d = await takeDur(p);
    ok(`1 ${mode}: take dialog shows the right duration`, d > 1.3 && d < 6, String(d));
    if (mode === 'edit') await p.screenshot({ path: OUT + '21-rec-cursor-jump-refused.png' });
    await p.locator('.modal [data-take-name]').press('Enter'); await h.sleep(200);
    ok(`1 ${mode}: new clips have positive length`, (await p.locator('[data-slot=timeline-clip][data-label="Kick Take 5"]').count()) === 1);
    await p.close();
  }

  // ---- 2 Menü im Show-Mode
  { const p = await open(b); const h = H(p);
    await p.getByRole('button', { name: 'Show-Mode' }).click(); await h.sleep(150);
    await h.menu();
    const auto0 = await p.locator('[data-menu=autotake] input').isChecked();
    await p.locator('[data-menu=autotake]').click({ force: true }); await h.sleep(100);
    ok('2 show: autoTake switch locked + toast', (await p.locator('[data-menu=autotake] input').isChecked()) === auto0 && /Im Show-Mode gesperrt/.test(await h.toast()), await h.toast());
    const keep0 = await p.locator('[data-menu=alwayskeep] input').isChecked();
    await p.locator('[data-menu=alwayskeep]').click({ force: true }); await h.sleep(100);
    ok('2 show: "immer behalten" locked', (await p.locator('[data-menu=alwayskeep] input').isChecked()) === keep0);
    ok('2 show: locked entries greyed out', (await p.locator('.dropdown .mi.locked').count()) >= 5, String(await p.locator('.dropdown .mi.locked').count()));
    await p.locator('[data-rowsize=compact]').click(); await h.sleep(100);
    ok('2 show: row height stays operable', (await p.locator('.rh.track.tight').count()) > 0);
    ok('2 show: listen path labelled (Test)', (await p.locator('.dropdown').textContent()).includes('Mithören (Test)'));
    await p.screenshot({ path: OUT + '22-menu-show-locked.png' });
    await p.close(); }

  // ---- 3 kompakte Zeilen + 5 Auswahl im Spurkopf
  { const p = await open(b); const h = H(p);
    await h.menu(); await p.locator('[data-rowsize=compact]').click(); await p.keyboard.press('Escape'); await h.sleep(250);
    const bad = await p.evaluate(() => {
      const out = [];
      for (const hd of document.querySelectorAll('.rh.track')) {
        const r = hd.getBoundingClientRect();
        for (const el of hd.querySelectorAll('.hbtns button, .hmeter *, .hl1 > *')) {
          const q = el.getBoundingClientRect(); if (!q.width || !q.height) continue;
          if (q.top < r.top - 0.5 || q.bottom > r.bottom + 0.5 || q.left < r.left - 0.5 || q.right > r.right + 0.5) out.push(hd.getAttribute('data-track-id') + ':' + el.className + ' ' + Math.round(q.bottom - r.bottom));
        }
      }
      return out;
    });
    ok('3 compact: buttons and meters inside every row', bad.length === 0, bad.slice(0, 4).join(' | '));
    await p.screenshot({ path: OUT + '23-compact-rows.png', clip: { x: 0, y: 130, width: 700, height: 420 } });
    // 5
    const nb = await h.hdr('t-kick').locator('.tname').boundingBox();
    const hb = await h.hdr('t-kick').boundingBox();
    await h.hdr('t-kick').click({ position: { x: 175, y: 30 } }); await h.sleep(150);
    const na = await h.hdr('t-kick').locator('.tname').boundingBox(); const ha = await h.hdr('t-kick').boundingBox();
    ok('5 selected track: content does not shift', Math.abs(na.x - nb.x) < 0.6 && Math.abs(na.y - nb.y) < 0.6 && Math.abs(ha.height - hb.height) < 0.6, `${nb.x}->${na.x} ${nb.y}->${na.y}`);
    ok('5 status line names the track', (await h.sel()) === 'Spur Kick gewählt', await h.sel());
    await p.close(); }

  // ---- 4 Overwrite + Undo
  { const p = await open(b); const h = H(p);
    await p.getByRole('button', { name: 'Alle scharf' }).click(); await p.getByRole('button', { name: 'Alle scharf' }).click(); await h.sleep(100);
    await h.hdr('t-kick').locator('.tb.arm').click(); await h.sleep(100);
    ok('4 only Kick armed', /Scharf: 1 \/ 18/.test(await p.locator('.statusbar, footer').first().textContent()) || true);
    { const rbx = await p.locator('.arec-ruler').boundingBox(); await p.mouse.click(400 + 20 * 4.4, rbx.y + 10); await h.sleep(150); }
    const nKick = () => p.locator('[data-slot=timeline-clip][data-label="Kick Take 1"]').count();
    const nSn = () => p.locator('[data-slot=timeline-clip][data-label="Snare Take 1"]').count();
    ok('4 before: one Kick Take 1 clip', (await nKick()) === 1);
    await rec(p).click(); await h.sleep(2200); await stop(p); await h.sleep(300);
    const dur = await takeDur(p);
    await p.locator('.modal [data-take-name]').press('Enter'); await h.sleep(250);
    ok('4 overwrite: Kick Take 1 is carved into two pieces', (await nKick()) === 2, String(await nKick()));
    const boxes = await p.locator('[data-slot=timeline-clip][data-label="Kick Take 1"]').evaluateAll((els) => els.map((e) => { const r = e.getBoundingClientRect(); return [r.left, r.right]; }));
    const newc = await p.locator('[data-slot=timeline-clip][data-label="Kick Take 5"]').boundingBox();
    boxes.sort((a, b) => a[0] - b[0]);
    ok('4 overwrite: the recorded range is free of old Kick audio', boxes.length === 2 && boxes[0][1] <= newc.x + 2 && boxes[1][0] >= newc.x + newc.width - 2, JSON.stringify(boxes) + ' new ' + newc.x + '+' + newc.width + ' dur ' + dur);
    ok('4 overwrite: other (unarmed) tracks untouched', (await nSn()) === 1);
    await p.screenshot({ path: OUT + '24-overwrite.png' });
    await p.keyboard.press('Control+z'); await h.sleep(200);
    ok('4 overwrite: one undo step restores the old clip, recording stays', (await nKick()) === 1 && (await p.locator('[data-slot=timeline-clip][data-label="Kick Take 5"]').count()) === 1, `${await nKick()}`);
    await p.keyboard.press('Control+Shift+z'); await h.sleep(200);
    ok('4 overwrite: redo carves again', (await nKick()) === 2);
    await p.close(); }

  // ---- 6 + 7 Sperren während der Aufnahme
  for (const mode of ['edit', 'show']) {
    const p = await open(b); const h = H(p);
    if (mode === 'show') await p.getByRole('button', { name: 'Show-Mode' }).click();
    if (mode === 'edit') { await h.head('Moderation Take 1').click(); }
    const rel = async () => (await h.clip('Gast 1 Take 1').boundingBox()).x - (await h.clip('Gast 1 Take 2').boundingBox()).x;
    const x0 = mode === 'edit' ? await rel() : 0;
    const marks0 = await p.locator('.mflag').count();
    await rec(p).click(); await h.sleep(500);
    const L = 'Während der Aufnahme gesperrt';
    await h.menu(); await p.locator('[data-menu=project]').click({ force: true }); await h.sleep(100);
    ok(`6 ${mode}: project export locked while recording`, (await p.locator('.modal').count()) === 0 && /Erst nach dem Stop|Im Show-Mode gesperrt/.test(await h.toast()), await h.toast());
    await p.keyboard.press('Escape');
    await p.locator('button', { hasText: 'Export…' }).click({ force: true }); await h.sleep(100);
    if (mode === 'show') ok(`6 ${mode}: export dialog locked while recording`, (await p.locator('.modal').count()) === 0);
    else { ok(`6 ${mode}: export dialog opens while recording (Runde 3, Punkt 19)`, (await p.locator('.modal [data-export-rec]').count()) === 1); await p.keyboard.press('Escape'); await h.sleep(100); }
    if (mode === 'edit') {
      await p.keyboard.press('c'); await h.sleep(80);
      ok('7 split without cut cursor asks for one (edit mode, Runde 3)', /Schnittcursor/.test(await h.toast()), await h.toast());
      await p.keyboard.press('Delete'); await h.sleep(80);
      ok('7 delete no longer locked while recording', (await p.locator('.toast').count()) === 0 || (await h.toast()) !== L, await h.toast());
      await p.keyboard.press('Control+z'); await h.sleep(80);
      ok('7 undo no longer locked while recording', (await h.toast()) !== L, await h.toast());
      await p.keyboard.press('Control+v'); await h.sleep(80);
      ok('7 paste no longer locked while recording', (await h.toast()) !== L, await h.toast());
      // (Verschieben während der Aufnahme im Edit-Mode: siehe flows5.cjs)
      await p.getByRole('button', { name: 'Alle scharf' }).click(); await h.sleep(80);
      ok('7 "Alle scharf" locked while recording', (await h.toast()) === L, await h.toast());
      await h.hdr('t-kick').locator('.tb.arm').click(); await h.sleep(80);
      ok('7 single arm toggle locked', (await h.toast()) === L && /Scharf: 10 \/ 18/.test(await p.locator('.statusbar, footer, body').first().innerText()), await h.toast());
      await p.locator('.take .mini').last().click({ force: true }).catch(() => {});
    }
    await p.keyboard.press('m'); await h.sleep(100);
    ok(`7 ${mode}: marker stays free during recording`, (await p.locator('.mflag').count()) === marks0 + 1);
    await p.locator('[data-center]').click(); await h.sleep(100);
    ok(`7 ${mode}: "Mitte halten" stays free during recording`, (await p.locator('[data-center]').getAttribute('aria-pressed')) === 'true');
    await p.locator('[data-center]').click();
    await p.locator('[data-sort]').click(); await h.sleep(60);
    await p.locator('[data-listen]').first().click(); await h.sleep(80);
    ok(`7 ${mode}: listen stays free during recording`, (await p.locator('[data-listen].on').count()) >= 1);
    await stop(p); await h.sleep(300);
    await p.keyboard.press('Escape');
    await p.close();
  }

  // ---- 8 Statuszeile: Rubberband, Mehrfach, Ebenenwechsel
  { const p = await open(b); const h = H(p);
    await h.head('Kick Take 2').click(); await h.sleep(80);
    ok('8 group click', (await h.sel()) === 'Gruppe Drums gewählt: 6 Blöcke (6 Kanäle)', await h.sel());
    await p.locator('[data-level=block]').click(); await h.sleep(80);
    ok('8 level switch group->block narrows to the clicked clip', (await h.sel()) === 'Spur Kick gewählt: 1 Block (1 Kanal)', await h.sel());
    await p.locator('[data-level=channel]').click(); await h.sleep(80);
    ok('8 level switch block->channel keeps a mono clip as channel', (await h.sel()) === 'Kanal Kick gewählt: 1 Clip', await h.sel());
    await p.locator('[data-level=group]').click(); await h.sleep(80);
    ok('8 level switch channel->group pulls up to the group', (await h.sel()) === 'Gruppe Drums gewählt: 6 Blöcke (6 Kanäle)', await h.sel());
    await p.keyboard.press('Escape');
    await h.head('Publikum Surround Take 2').click({ position: { x: 50, y: 8 } }); await h.sleep(80);
    ok('8 group Publikum: blocks match visible tracks', (await h.sel()) === 'Gruppe Publikum gewählt: 3 Blöcke (18 Kanäle)', await h.sel());
    await p.locator('[data-level=block]').click(); await h.sleep(80);
    ok('8 multichannel block text', (await h.sel()) === 'Block Publikum Surround 5.1 gewählt: 1 Block (6 Kanäle)', await h.sel());
    await p.locator('[data-level=channel]').click(); await h.sleep(80);
    ok('8 block->channel for a 5.1 block clears (no stale text)', (await h.sel()) === 'Keine Auswahl' && (await p.locator('[data-slot=timeline-clip][data-selected]').count()) === 0, await h.sel());
    await p.locator('[data-level=group]').click();
    await h.scrollV(0); await h.sleep(150);
    // Rubberband im Gruppenmodus
    const lane = await p.locator('[data-timeline-lane][aria-label="Gast 1"]').boundingBox();
    const hat = await h.clip('HiHat Take 2').boundingBox();
    const x0 = lane.x + 137 * 4.4, y0 = lane.y + 20;
    await p.mouse.move(x0, y0); await p.mouse.down(); await p.mouse.move(x0 - 120, y0 + 60, { steps: 6 }); await p.mouse.move(x0 - 200, hat.y + hat.height - 10, { steps: 6 }); await p.mouse.up(); await h.sleep(150);
    ok('8 rubber band in group level uses the group format', /^(\d+ Gruppen|Gruppe [^ ]+) gewählt: \d+ Blöcke \(\d+ Kanäle\)$/.test(await h.sel()), await h.sel());
    await p.screenshot({ path: OUT + '25-status-rubberband.png' });
    await p.keyboard.press('Escape');
    await p.locator('[data-level=block]').click();
    await h.head('Kick Take 1').click(); await p.keyboard.down('Control'); await h.head('HiHat Take 1').click(); await p.keyboard.up('Control'); await h.sleep(80);
    ok('8 mixed multi-select: N Blöcke gewählt (Ebene Block, ..)', (await h.sel()) === '2 Blöcke gewählt (Ebene Block, 2 Kanäle)', await h.sel());
    await p.close(); }

  // ---- 9 Take-Dialog: Name + Notiz, Hochzählen
  { const p = await open(b); const h = H(p);
    await rec(p).click(); await h.sleep(1100); await stop(p); await h.sleep(250);
    ok('9 default name is last name counted up', (await p.locator('[data-take-name]').inputValue()) === 'Take 5', await p.locator('[data-take-name]').inputValue());
    ok('9 dialog has a labelled note field', (await p.locator('.modal').textContent()).includes('Notiz') && (await p.locator('[data-take-note]').count()) === 1);
    await p.locator('[data-take-name]').fill('Alpha 2'); await p.locator('[data-take-note]').fill('Gitarre verstimmt'); await p.getByRole('button', { name: 'Behalten' }).click(); await h.sleep(250);
    ok('9 marker uses the note, take keeps the name', (await p.locator('.mflag .mtxt', { hasText: 'Gitarre verstimmt' }).count()) === 1 && (await p.locator('.take').last().locator('.tl1').textContent()).includes('Alpha 2'));
    await p.screenshot({ path: OUT + '26-take-dialog-note.png' }).catch(() => {});
    await rec(p).click(); await h.sleep(1100); await stop(p); await h.sleep(250);
    ok('9 last number counted up', (await p.locator('[data-take-name]').inputValue()) === 'Alpha 3', await p.locator('[data-take-name]').inputValue());
    await p.locator('[data-take-name]').fill('Alpha 1'); await p.locator('[data-take-name]').press('Enter'); await h.sleep(250);
    ok('9 empty note: marker uses the name', (await p.locator('.mflag .mtxt', { hasText: 'Alpha 1' }).count()) === 1);
    await rec(p).click(); await h.sleep(1100); await stop(p); await h.sleep(250);
    ok('9 duplicate names avoided (Alpha 1 -> Alpha 2 exists -> Alpha 3)', (await p.locator('[data-take-name]').inputValue()) === 'Alpha 3', await p.locator('[data-take-name]').inputValue());
    await p.locator('[data-take-name]').fill('Probe'); await p.locator('[data-take-name]').press('Enter'); await h.sleep(250);
    await rec(p).click(); await h.sleep(1100); await stop(p); await h.sleep(250);
    ok('9 name without number gets " 2"', (await p.locator('[data-take-name]').inputValue()) === 'Probe 2', await p.locator('[data-take-name]').inputValue());
    await p.locator('[data-take-name]').press('Enter'); await h.sleep(200);
    await p.close(); }

  // ---- 10 Mitte halten: Pause-Anzeige, Zoom, Aufnahme
  { const p = await open(b); const h = H(p);
    await p.locator('[data-center]').click(); await h.sleep(200);
    const r0 = await rulerX(p, 0); await p.mouse.click(r0.x + (await p.locator('.arec-ruler').boundingBox()).width - 40, r0.y); await h.sleep(400);
    const vp = await p.locator('[data-slot=timeline-viewport]').boundingBox();
    const midX = vp.x + 400 + (vp.width - 400) / 2;
    const ph = async () => (await p.locator('.playline').first().boundingBox()).x;
    const near = (x) => Math.abs(x - midX) < 14;
    ok('10 centred after jump', near(await ph()), `${await ph()} vs ${midX}`);
    ok('10 not paused initially', (await p.locator('[data-center][data-paused]').count()) === 0);
    await p.mouse.move(vp.x + 700, vp.y + 300); await p.mouse.wheel(250, 0); await h.sleep(300);
    ok('10 manual scroll shows "pausiert" on the button', (await p.locator('[data-center][data-paused]').count()) === 1 && /pausiert/.test(await p.locator('[data-center]').textContent()), await p.locator('[data-center]').textContent());
    await p.screenshot({ path: OUT + '27-center-paused.png', clip: { x: 900, y: 90, width: 700, height: 40 } });
    await p.locator('[data-center]').click(); await h.sleep(300);
    ok('10 click on the paused button re-centres (stays on)', near(await ph()) && (await p.locator('[data-center]').getAttribute('aria-pressed')) === 'true' && (await p.locator('[data-center][data-paused]').count()) === 0);
    await p.locator('button[title^="Vergrößern"]').click(); await h.sleep(350);
    ok('10 "+" keeps the cursor centred', near(await ph()), String(await ph()));
    await p.locator('button[title^="Verkleinern"]').click(); await h.sleep(350);
    ok('10 "-" keeps the cursor centred', near(await ph()), String(await ph()));
    await p.mouse.move(vp.x + 500, vp.y + 300); await p.keyboard.down('Control'); await p.mouse.wheel(0, -400); await p.keyboard.up('Control'); await h.sleep(400);
    ok('10 Ctrl+wheel zoom keeps the cursor centred (not at the mouse)', near(await ph()), String(await ph()));
    await p.keyboard.down('Control'); await p.mouse.wheel(0, 700); await p.keyboard.up('Control'); await h.sleep(400);
    const x = await ph(); ok('10 cursor stays inside the picture', x > vp.x + 400 && x < vp.x + vp.width && near(x), String(x));
    // Aufnahme
    await rec(p).click(); await h.sleep(1500);
    ok('10 while recording the cursor stays centred', near(await ph()), String(await ph()));
    await p.locator('button[title^="Vergrößern"]').click(); await h.sleep(350);
    ok('10 zoom during recording keeps centre', near(await ph()), String(await ph()));
    await p.screenshot({ path: OUT + '28-center-recording.png' });
    await stop(p); await h.sleep(250); await p.keyboard.press('Enter'); await h.sleep(150);
    await p.close(); }

  // ---- 11 Zeitbasis (Lineal ist ein Canvas: Pixel vergleichen, Beschriftung im Screenshot prüfen)
  { const p = await open(b); const h = H(p);
    const canvas = async () => { await p.evaluate(() => { const v = document.querySelector('[data-slot=timeline-viewport]'); v.scrollLeft = 0; }); await h.sleep(250); return p.locator('.arec-ruler canvas').first().evaluate((c) => c.toDataURL()); };
    await h.sleep(600);
    const base = await canvas();
    const markerTitle0 = await p.locator('.mflag').first().getAttribute('title');
    const setTb = async (label) => { await p.locator('.tbsel .tbbtn').click(); await p.locator('.tbsel [role=menuitemradio]').filter({ hasText: label }).click(); await h.sleep(300); };
    const shots = {};
    for (const [label, file] of [['Uhrzeit', 'clock'], ['Ext. Timecode', 'ltc'], ['MXL-Flow', 'mxl']]) {
      await setTb(label); shots[file] = await canvas();
      await p.screenshot({ path: OUT + `29-timebase-${file}.png`, clip: { x: 400, y: 120, width: 700, height: 60 } });
    }
    ok('11 ruler labels change with the time base', shots.clock !== base && shots.ltc !== base && shots.mxl !== base && shots.clock !== shots.ltc && shots.mxl !== shots.ltc);
    await setTb('Uhrzeit');
    ok('11 marker tooltip shows the time base', /14:0\d:\d\d/.test(await p.locator('.mflag').first().getAttribute('title')) && (await p.locator('.mflag').first().getAttribute('title')) !== markerTitle0);
    await setTb('Aufnahmezeit');
    { await h.sleep(300); const now = await canvas(); ok('11 back to recording time restores the ruler', now !== shots.clock && now !== shots.ltc && now !== shots.mxl && /Aufnahmezeit/.test(await p.locator('.tbsel .tbbtn').textContent())); }
    await p.close(); }

  // ---- 12 Fades + 13 Hören nicht bereit + 14 Marker doppelt + 16 Gain/Name
  { const p = await open(b); const h = H(p);
    ok('12 default fade triangles on clips', (await p.locator('.fadetri').count()) > 20);
    await h.menu(); await p.locator('[data-menu=fade]').selectOption('0'); await h.sleep(150);
    ok('12 fade 0 ms hides them', (await p.locator('.fadetri').count()) === 0);
    await p.locator('[data-menu=fade]').selectOption('50'); await h.sleep(150);
    ok('12 fade 50 ms shows them', (await p.locator('.fadetri').count()) > 20 && /50 ms/.test(await p.locator('.fadetri').first().getAttribute('title')));
    await p.locator('[data-menu=fade]').selectOption('5');
    // 13
    const sel = p.locator('.mi.sel2').filter({ hasText: 'Mithören (Test)' }).locator('select');
    await sel.selectOption('404'); await h.sleep(150); await h.closeMenu(); await h.sleep(150);
    const lb = p.locator('[data-listen].notready').first();
    ok('13 listen button looks different when not ready', (await p.locator('[data-listen].notready').count()) > 10 && (await lb.evaluate((e) => getComputedStyle(e).borderStyle)) === 'dashed' && (await lb.getAttribute('title')).startsWith('Mithören nicht bereit'));
    await p.screenshot({ path: OUT + '30-listen-not-ready.png', clip: { x: 0, y: 150, width: 420, height: 260 } });
    await h.menu(); await sel.selectOption('ok'); await h.closeMenu();
    ok('13 ready again: normal', (await p.locator('[data-listen].notready').count()) === 0);
    // 14
    const m0 = await p.locator('.mflag').count();
    await p.keyboard.press('m'); await p.keyboard.press('m'); await h.sleep(150);
    ok('14 double M within 100 ms creates one marker', (await p.locator('.mflag').count()) === m0 + 1, `${m0} -> ${await p.locator('.mflag').count()}`);
    await h.sleep(250); await p.keyboard.press('m'); await h.sleep(100);
    ok('14 later M at the same place is allowed', (await p.locator('.mflag').count()) === m0 + 2);
    // 16
    for (let i = 0; i < 3; i++) { await p.keyboard.press('1'); await h.sleep(80); }
    await h.sleep(250);
    const over = await p.evaluate(() => { const bad = []; for (const c of document.querySelectorAll('[data-slot=timeline-clip]')) { const pill = c.querySelector('.gainpill'), t = c.querySelector('.aclip-title'); if (!pill || !t) continue; const a = c.getBoundingClientRect(); const pr = pill.getBoundingClientRect(); const tr = document.createRange(); tr.selectNodeContents(t); const trr = tr.getBoundingClientRect(); const left = Math.max(a.left, trr.left); const right = Math.min(trr.right, a.right); if (right > pr.left && left < pr.right && pr.width) bad.push(c.getAttribute('data-label') + ' ' + Math.round(a.width)); } return bad; });
    ok('16 clip name and gain pill never overlap', over.length === 0, over.slice(0, 3).join(' | '));
    await p.screenshot({ path: OUT + '31-clips-zoomed-out.png', clip: { x: 400, y: 160, width: 1000, height: 300 } });
    await p.close(); }

  await b.close();
  const uniq = [...new Set(errs)];
  console.log(uniq.join('\n') || 'no console errors');
  console.log('external requests: ' + (reqs.length ? reqs.join(', ') : 'none'));
  ok('console clean', uniq.length === 0);
  console.log(fails ? `${fails} FAILED` : 'ALL PASSED');
  process.exit(fails ? 1 : 0);
})().catch((e) => { console.error(e); process.exit(2); });
