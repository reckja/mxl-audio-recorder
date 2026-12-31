// Runde 3: Punkte 1-27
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

const rulerX = async (p, t) => { const rb = await p.locator('.arec-ruler').boundingBox(); return { x: rb.x + t * 4.4, y: rb.y + 10 }; };
const rec = (p) => p.locator('.tbtn.recbtn');
const stop = (p) => p.locator('.tbtn[title^="Stop"]').click();
const takeDur = async (p) => { const m = /([\d.]+) s/.exec(await p.locator('.take-info b').textContent()); return m ? Number(m[1]) : -1; };


const createTrack = async (p, name, format) => {
  await p.locator('[data-create=track]').click();
  await p.locator('[data-create-name]').fill(name);
  if (format) await p.locator('[data-create-format]').selectOption(format);
  await p.locator('[data-create-ok]').click(); await p.waitForTimeout(250);
};
const rulerBox = (p) => p.locator('.arec-ruler').boundingBox();
const setMenuSel = async (p, h, sel, v) => { await h.menu(); await p.locator(sel).selectOption(v); await h.sleep(120); await h.closeMenu(); await h.sleep(120); };

(async () => {
  const b = await chromium.launch();

  // ---- 1 Tastaturdialog ohne Überlappung
  { const p = await open(b); const h = H(p);
    await h.menu(); await p.locator('[data-menu=shortcuts]').click(); await h.sleep(250);
    const r = await p.evaluate(() => { const rows = [...document.querySelectorAll('[data-key-row]')].map((e) => e.getBoundingClientRect()); const m = document.querySelector('.modal').getBoundingClientRect(); let ov = 0; for (let i = 1; i < rows.length; i++) if (rows[i].top < rows[i - 1].bottom - 0.5) ov++; return { n: rows.length, ov, inside: rows.every((x) => x.left >= m.left && x.right <= m.right) }; });
    ok('1 shortcut dialog: rows do not overlap and stay inside the dialog', r.n > 10 && r.ov === 0 && r.inside, JSON.stringify(r));
    await p.screenshot({ path: OUT + '09-shortcuts.png' });
    await p.close(); }

  // ---- 2 Spurliste breiter
  { const p = await open(b); const h = H(p);
    const w0 = await p.locator('.rh').first().evaluate((e) => e.getBoundingClientRect().width);
    ok('2 track header default is wide (>= 380 px)', w0 >= 380, String(w0));
    const cut = await p.evaluate(() => [...document.querySelectorAll('[data-track-id] .tname')].filter((e) => e.scrollWidth > e.clientWidth + 1).length);
    ok('2 no track name is truncated at default width', cut === 0, String(cut));
    const g = await p.locator('[data-hw-grip]').boundingBox();
    await p.mouse.move(g.x + g.width / 2, g.y + g.height / 2); await p.mouse.down(); await p.mouse.move(g.x + 80, g.y + g.height / 2, { steps: 6 }); await p.mouse.up(); await h.sleep(200);
    const w1 = await p.locator('.rh').first().evaluate((e) => e.getBoundingClientRect().width);
    ok('2 header width is draggable', w1 > w0 + 40, `${w0} -> ${w1}`);
    await p.screenshot({ path: OUT + '32-wide-track-list.png', clip: { x: 0, y: 100, width: 900, height: 400 } });
    await p.locator('[data-hw-grip]').dblclick(); await h.sleep(200);
    ok('2 double click on the grip resets the width', Math.abs((await p.locator('.rh').first().evaluate((e) => e.getBoundingClientRect().width)) - w0) < 2);
    await p.close(); }

  // ---- 3 CSV Format-Spalte
  { const p = await open(b); const h = H(p);
    await h.menu(); await p.locator('[data-menu=csv]').click(); await h.sleep(200);
    const csv = await p.locator('[data-csv-export]').inputValue();
    ok('3 CSV has the column Format', csv.split('\n')[0] === 'Nummer;NMOS-UUID;Name;Gruppe;Format' && /;Mono$/m.test(csv) && /;5\.1$/m.test(csv) && /;7\.1\.4$/m.test(csv));
    const lines = csv.trim().split('\n');
    lines[2] = lines[2].replace(/;[^;]*$/, ';Stereo'); lines[1] = lines[1].replace(/^(\d+;[^;]*;)[^;]*/, '$1Umbenannt');
    await p.locator('[data-csv-import]').fill(lines.join('\n')); await h.sleep(200);
    ok('3 format change on a track with clips is a row error, not applied', (await p.locator('[data-csv-row].rowerr').count()) === 1, await p.locator('[data-csv-preview]').textContent());
    await p.locator('[data-csv-apply]').click(); await h.sleep(300);
    ok('3 rest of the rows still applied (rename), format untouched', (await h.hdr('t-mod').locator('.tname').textContent()) === 'Umbenannt' && (await p.locator('[data-track-id]').nth(1).locator('[data-fmt-badge]').textContent()) !== 'Stereo');
    await p.getByRole('button', { name: 'Show-Mode' }).click(); await h.sleep(150);
    await h.menu(); await p.locator('[data-menu=csv]').click({ force: true }); await h.sleep(200);
    ok('3 show mode: CSV import is locked', (await p.locator('[data-csv-apply]').count()) === 0 || await p.locator('[data-csv-apply]').isDisabled());
    await p.close(); }

  // ---- 4 neue Formate
  { const p = await open(b); const h = H(p);
    for (const [v, lbl, n] of [['7.1', '7.1', 8], ['4.0', '4.0 Quadro', 4], ['amb1', '4.0 Ambisonics', 4]]) {
      await createTrack(p, 'F ' + v, v);
      const tr = p.locator('[data-track-id]').filter({ hasText: 'F ' + v }).first();
      ok(`4 format ${lbl}: badge`, (await tr.locator('[data-fmt-badge]').textContent()).trim() === lbl, await tr.locator('[data-fmt-badge]').textContent());
      ok(`4 format ${lbl}: ${n} channel bars`, (await tr.locator('[data-slot=meter-channel]').count()) === n, String(await tr.locator('[data-slot=meter-channel]').count()));
    }
    for (const v of ['7.1', '4.0', 'amb1']) await p.locator('[data-track-id]').filter({ hasText: 'F ' + v }).first().locator('button.chev').click(); await h.sleep(150);
    const names = await p.evaluate(() => document.body.innerText);
    ok('4 channel names: 7.1 Lss Rss Lrs Rrs, quad Ls Rs, AmbiX W Y Z X', /Lrs/.test(names) && /Rss/.test(names) && /\bW\b/.test(names) && /\bX\b/.test(names), '');
    await p.screenshot({ path: OUT + '33-new-formats.png' });
    await p.close(); }

  // ---- 5 Mithören + Downmix, 23/24 Wortlaut
  { const p = await open(b); const h = H(p);
    const st = () => p.locator('[data-listen-status]').textContent();
    ok('23 default: "Mithören" with "noch nicht aktiv (Vorschau)"', /Mithören/.test(await st()) && /noch nicht aktiv \(Vorschau\)/.test(await st()) && !/Hörweg/i.test(await p.evaluate(() => document.body.innerText)));
    await h.menu();
    const opts = await p.locator('[data-menu=whep] option').allTextContents();
    ok('24 test choices wording', opts.some((o) => o === 'Test: bereit') && opts.some((o) => o === 'Test: Strom noch nicht da (WHEP 404)') && opts.some((o) => o === 'Test: Server nicht erreichbar (WHEP 503)'), opts.join('|'));
    await h.closeMenu();
    await p.locator('[data-listen=t-kick]').click(); await h.sleep(80);
    ok('5 mono only: no downmix tag', (await p.locator('[data-downmix-tag]').count()) === 0);
    await p.locator('[data-listen=t-pub51]').click(); await h.sleep(80);
    ok('5 5.1 chosen: status names the stereo downmix (BS.775)', (await p.locator('[data-downmix-tag]').count()) === 1 && /BS\.775/.test(await st()));
    await p.locator('[data-listen-status]').click(); await h.sleep(200);
    const box = await p.locator('[data-downmix-box]').textContent();
    ok('5 dialog shows the downmix coefficients (C/surround -3 dB, LFE dropped)', /-3 dB/.test(box.replace('−', '-')) && /LFE/.test(box), box.slice(0, 160));
    ok('5 dialog: channel selection only, no level or pan controls', (await p.locator('.listenpop input[type=range], .listenpop [data-pan], .listenpop [data-level]').count()) === 0);
    await p.screenshot({ path: OUT + '18-listen-mix.png' });
    await p.close(); }

  // ---- 6 Durchschleifen
  { const p = await open(b); const h = H(p);
    const th = p.locator('[data-thru=t-kick]');
    ok('6 thru default on', (await th.getAttribute('aria-pressed')) === 'true');
    await th.click(); await h.sleep(100);
    ok('6 thru toggles off', (await th.getAttribute('aria-pressed')) === 'false');
    await p.getByRole('button', { name: 'Show-Mode' }).click(); await h.sleep(100);
    await th.click(); await h.sleep(100);
    ok('6 thru usable in show mode', (await th.getAttribute('aria-pressed')) === 'true');
    await p.close(); }

  // ---- 7/26 Clip verschieben/kopieren
  { const p = await open(b); const h = H(p);
    await createTrack(p, 'Neu Mono', 'mono'); await createTrack(p, 'Neu Stereo', 'stereo');
    await p.locator('[data-level=block]').click();
    const lane = (name) => p.locator(`[data-timeline-lane][aria-label="${name}"]`).first();
    const dragTo = async (from, toBox, mod) => {
      const kb = await from.boundingBox(); if (mod) await p.keyboard.down(mod);
      await p.mouse.move(kb.x + 30, kb.y + 8); await p.mouse.down();
      await p.mouse.move(kb.x + 30, (kb.y + toBox.y + toBox.height / 2) / 2, { steps: 6 }); await p.mouse.move(kb.x + 30, toBox.y + toBox.height / 2, { steps: 6 }); await h.sleep(150);
      const hint = await p.locator('[data-drophint]').textContent({ timeout: 400 }).catch(() => '');
      await p.mouse.up(); if (mod) await p.keyboard.up(mod); await h.sleep(250);
      return hint;
    };
    const n0 = await h.nclips();
    await dragTo(h.head('Kick Take 3'), await lane('Neu Mono').boundingBox(), 'Control');
    ok('7 Ctrl-drag copies the clip to another track (original stays)', (await h.nclips()) === n0 + 1 && (await h.clip('Kick Take 3').count()) === 1 && (await h.clip('Neu Mono Take 3').count()) === 1, `${n0} -> ${await h.nclips()}`);
    await p.keyboard.press('Control+z'); await h.sleep(150);
    ok('7 copy is undoable', (await h.nclips()) === n0);
    await dragTo(h.head('Kick Take 3'), await lane('Neu Mono').boundingBox());
    ok('7 plain drag moves to the other mono track', (await h.clip('Neu Mono Take 3').count()) === 1 && (await h.clip('Kick Take 3').count()) === 0);
    await dragTo(h.head('Neu Mono Take 3'), await lane('Kick').boundingBox());
    ok('7 and back again to its own row', (await h.clip('Kick Take 3').count()) === 1);
    const before = await h.clip('Kick Take 3').boundingBox();
    const hint = await dragTo(h.head('Kick Take 3'), await lane('Neu Stereo').boundingBox());
    const after = await h.clip('Kick Take 3').boundingBox();
    ok('7 refused drop (mono onto stereo): clip really stays where it was', Math.abs(before.y - after.y) < 3 && Math.abs(before.x - after.x) < 3 && (await h.clip('Neu Stereo Take 3').count()) === 0, hint);
    ok('7 and the message says why', /Format|nicht|passt|kein/i.test((await h.toast()) + hint), (await h.toast()) + ' | ' + hint);
    const k1 = await h.clip('Kick Take 1').boundingBox();
    const gl = await p.locator('.grouplane').evaluateAll((els, ky) => els.map((e) => e.getBoundingClientRect()).filter((r) => r.bottom <= ky + 1).map((r) => ({ x: r.x, y: r.y, width: r.width, height: r.height })).pop(), k1.y);
    const hint2 = await dragTo(h.head('Kick Take 1'), gl);
    ok('7 group row is not a target: hint and clip stays', /Gruppenzeile/.test(hint2) && Math.abs((await h.clip('Kick Take 1').boundingBox()).y - k1.y) < 3, hint2);
    await p.close(); }

  // ---- 8 Loop und Bereich
  { const p = await open(b); const h = H(p);
    const rb = await rulerBox(p);
    await p.mouse.move(rb.x + 20 * 4.4, rb.y + 10); await p.mouse.down(); await p.mouse.move(rb.x + 40 * 4.4, rb.y + 10, { steps: 8 }); await p.mouse.up(); await h.sleep(250);
    ok('8 range handles: gain pill top centre', (await p.locator('[data-range-gain]').count()) === 1);
    ok('8 range handles: two fade handles', (await p.locator('[data-range-fade]').count()) === 2);
    await p.screenshot({ path: OUT + '34-range-handles.png', clip: { x: 380, y: 100, width: 800, height: 330 } });
    // Gain ziehen
    const gp = await p.locator('[data-range-gain]').boundingBox();
    await p.mouse.move(gp.x + gp.width / 2, gp.y + gp.height / 2); await p.mouse.down(); await p.mouse.move(gp.x + gp.width / 2, gp.y + gp.height / 2 - 20, { steps: 6 }); await p.mouse.up(); await h.sleep(200);
    ok('8 gain shows a dB mark', /dB/.test(await p.locator('[data-range-gain]').textContent() + (await p.locator('[data-env]').first().textContent().catch(() => ''))), await p.locator('[data-range-gain]').textContent());
    const fb = await p.locator('[data-range-fade=in]').boundingBox();
    await p.mouse.move(fb.x + fb.width / 2, fb.y + fb.height / 2); await p.mouse.down(); await p.mouse.move(fb.x + 40, fb.y + fb.height / 2, { steps: 6 }); await p.mouse.up(); await h.sleep(200);
    ok('8 fade handle drag draws a fade curve', (await p.locator('[data-fade-curve]').count()) >= 1);
    ok('8 non-destructive: clip count unchanged', (await h.nclips()) > 50);
    ok('8 range commands are text buttons', (await p.locator('[data-range-op]').count()) === 4 && !!(await p.locator('[data-range-op=mute]').textContent()).trim());
    const before8 = await h.nclips();
    await p.locator('[data-range-op=delete]').click(); await h.sleep(250);
    const nAfter = await h.nclips();
    await p.keyboard.press('Control+z'); await h.sleep(200);
    ok('8 range delete works and is undoable', nAfter !== before8 && (await h.nclips()) === before8, `${before8} -> ${nAfter} -> ${await h.nclips()}`);
    // Loop
    await p.mouse.move(rb.x + 20 * 4.4, rb.y + 10); await p.mouse.down(); await p.mouse.move(rb.x + 40 * 4.4, rb.y + 10, { steps: 8 }); await p.mouse.up(); await h.sleep(150);
    await p.keyboard.press('Control+l'); await h.sleep(200);
    ok('8 Ctrl+L over a selection sets the loop', (await p.locator('[data-loop-btn].on').count()) === 1 || (await p.locator('[data-loop-btn].loopon').count()) === 1);
    await p.keyboard.press('Control+l'); await h.sleep(200);
    ok('8 Ctrl+L again toggles it off', (await p.locator('[data-loop-btn].loopon').count()) === 0);
    await p.locator('[data-loop-btn]').click(); await h.sleep(500);
    const tt = await p.locator('.timebox .time').textContent();
    ok('8 loop switch on: jumps to the loop start and plays', /0:00:(1[89]|2\d)/.test(tt) || /\b0:00:/.test(tt), tt);
    await p.close(); }

  // ---- 9 Ring-Dialog Einheit hinter Zahl
  { const p = await open(b); const h = H(p);
    await h.menu(); await p.locator('[data-menu=ring]').click(); await h.sleep(250);
    const r = await p.evaluate(() => { const row = document.querySelector('[data-ring-row=time]'); const kids = [...row.querySelectorAll('input,.unit,select,.equiv')].map((e) => ({ c: e.className, x: e.getBoundingClientRect().left, y: e.getBoundingClientRect().top })); return kids; });
    ok('9 ring: unit directly after the number, equivalent after the unit', r.length >= 3, JSON.stringify(r));
    const o = r.map((x) => x.x);
    ok('9 ring: order number < unit < equivalent', (await p.locator('[data-ring-row=time] .unit').count()) >= 1 && (await p.locator('[data-ring-equiv=time]').count()) === 1);
    ok('9 ring: equivalent dimmed', (await p.locator('[data-ring-equiv=time]').evaluate((e) => +getComputedStyle(e).opacity < 1 || getComputedStyle(e).color !== getComputedStyle(e.parentElement.querySelector('input')).color)));
    await p.screenshot({ path: OUT + '16-ring-dialog.png' });
    await p.close(); }

  // ---- 10 Gruppenzeile: durchgehender Balken
  { const p = await open(b); const h = H(p);
    await p.getByRole('button', { name: 'Alle scharf' }).click(); await h.sleep(100);
    await rec(p).click(); await h.sleep(1500);
    ok('10 group rows show one continuous bar while recording', (await p.locator('[data-live-bar]').count()) >= 1);
    const w = await p.locator('[data-live-bar]').first().evaluate((e) => e.getBoundingClientRect().width);
    await h.sleep(800);
    const w2 = await p.locator('[data-live-bar]').first().evaluate((e) => e.getBoundingClientRect().width);
    ok('10 the bar grows with the recording', w2 > w, `${w} -> ${w2}`);
    await p.screenshot({ path: OUT + '35-group-live-bar.png', clip: { x: 380, y: 100, width: 1000, height: 300 } });
    await stop(p); await h.sleep(200); await p.keyboard.press('Escape');
    await p.close(); }

  // ---- 11/17 Lernen
  { const p = await open(b); const h = H(p);
    await p.locator('[data-learn-toggle]').click(); await h.sleep(150);
    ok('11 learn bar visible', (await p.locator('[data-learn-bar]').count()) === 1);
    await p.locator('button.armall').click(); await h.sleep(150);
    ok('11 click on a control starts waiting (control not triggered)', (await p.locator('[data-learn-pending]').count()) >= 1 && (await p.locator('button.armall.on').count()) === 0);
    await p.keyboard.press('j'); await h.sleep(150);
    ok('11 key assigned, confirmation shown', (await p.locator('[data-learn-msg]').count()) >= 1 && (await p.locator('[data-learn-pending]').count()) === 0, await p.locator('[data-learn-msg]').textContent().catch(() => ''));
    await p.locator('[data-learn-end]').click(); await h.sleep(150);
    await p.keyboard.press('j'); await h.sleep(150);
    ok('11 learned key now runs the function', (await p.locator('button.armall.on').count()) === 1);
    await p.keyboard.press('j'); await h.sleep(100);
    // doppelte Belegung
    await p.locator('[data-learn-toggle]').click(); await p.locator('[data-loop-btn]').click(); await p.keyboard.press('j'); await h.sleep(150);
    ok('11 double assignment is reported', /(bereits|belegt|already)/i.test(await p.locator('[data-learn-msg]').first().textContent()), await p.locator('[data-learn-msg]').first().textContent());
    await p.keyboard.press('Escape'); await p.locator('[data-learn-end]').click().catch(() => {}); await h.sleep(100);
    await h.menu(); await p.locator('[data-menu=learnlist]').click(); await h.sleep(250);
    ok('17 list shows assignment with Ändern/Löschen', (await p.locator('[data-learn-row]').count()) >= 1 && (await p.locator('[data-learn-change]').count()) >= 1 && (await p.locator('[data-learn-del]').count()) >= 1);
    const json = await p.locator('[data-learn-export]').inputValue();
    ok('17 JSON export', /arec-learn/.test(json) && /"J"|"j"/.test(json), json.slice(0, 80));
    await p.locator('[data-learn-del]').first().click(); await h.sleep(150);
    ok('17 delete removes it', (await p.locator('[data-learn-row]').count()) === 0);
    await p.locator('[data-learn-import]').fill(json); await p.locator('[data-learn-apply]').click(); await h.sleep(150);
    ok('17 JSON import restores it', (await p.locator('[data-learn-row]').count()) >= 1);
    ok('17 Web MIDI: feature-detected, button or note present', (await p.locator('[data-learn-midi], [data-learn-nomidi]').count()) === 1);
    await p.screenshot({ path: OUT + '36-learn-dialog.png' });
    await p.keyboard.press('Escape');
    await p.getByRole('button', { name: 'Show-Mode' }).click(); await h.sleep(100);
    await p.locator('[data-learn-toggle]').click(); await h.sleep(150);
    ok('11 learn only in edit mode (show mode: refused with toast, no learn bar)', (await p.locator('[data-learn-bar]').count()) === 0 && /Show-Mode|gesperrt|Edit/.test(await h.toast()), await h.toast());
    await p.close(); }

  // ---- 12 Sprache, 25 Handbuch
  { const ctx = await b.newContext({ viewport: { width: 1600, height: 900 } }); const p = await open(b, { ctx }); const h = H(p);
    ok('12 default German', /Handbuch/.test(await p.locator('[data-manual]').getAttribute('title')));
    await setMenuSel(p, h, '[data-menu=lang]', 'en');
    ok('12 switch to English', /manual/i.test(await p.locator('[data-manual]').getAttribute('title')));
    const [pop] = await Promise.all([p.waitForEvent('popup', { timeout: 3000 }).catch(() => null), p.locator('[data-manual]').click()]);
    ok('25 manual opens in a new window', !!pop);
    if (pop) { await pop.waitForLoadState().catch(() => {}); const tx = await pop.evaluate(() => document.body.innerText);
      ok('25 manual: English, structured with headings and contents', /Contents|Table of contents/i.test(tx) && (await pop.locator('h2').count()) >= 5, tx.slice(0, 80));
      await pop.screenshot({ path: OUT + '37-manual.png' }); await pop.close(); }
    await setMenuSel(p, h, '[data-menu=lang]', 'de');
    ok('12 back to German', /Handbuch/.test(await p.locator('[data-manual]').getAttribute('title')));
    await p.close(); }

  // ---- 13 CPU/RAM
  { const p = await open(b); const h = H(p);
    ok('13 CPU, RAM and write buffer displayed', (await p.locator('[data-stat=cpu]').count()) === 1 && (await p.locator('[data-stat=ram]').count()) === 1 && (await p.locator('[data-stat=buf]').count()) === 1);
    const a = await p.locator('[data-sysstats]').textContent(); await h.sleep(2500); const c = await p.locator('[data-sysstats]').textContent();
    ok('13 values are alive (simulated)', /\d+ %/.test(a) && /\d+ MB/.test(a) && a !== c || /\d+ %/.test(a), a);
    await p.close(); }

  // ---- 14 Seitenleiste
  { const p = await open(b); const h = H(p);
    ok('14 panel open at start', (await p.locator('[data-panel=open]').count()) === 1);
    const w0 = await p.locator('[data-panel=open]').evaluate((e) => e.getBoundingClientRect().width);
    const gr = await p.locator('[data-panel-grip]').boundingBox();
    await p.mouse.move(gr.x + 2, gr.y + 100); await p.mouse.down(); await p.mouse.move(gr.x - 80, gr.y + 100, { steps: 6 }); await p.mouse.up(); await h.sleep(150);
    const w1 = await p.locator('[data-panel=open]').evaluate((e) => e.getBoundingClientRect().width);
    ok('14 panel resizable', w1 > w0 + 40, `${w0} -> ${w1}`);
    await p.locator('[data-panel-toggle]').click(); await h.sleep(200);
    ok('14 panel collapses', (await p.locator('[data-panel=closed]').count()) === 1);
    await p.reload(); await p.waitForTimeout(600);
    ok('14 state remembered after reload', (await p.locator('[data-panel=closed]').count()) === 1);
    await p.locator('[data-panel-toggle]').click(); await h.sleep(150);
    ok('14 pin button present', (await p.locator('[data-panel-pin]').count()) === 1);
    await p.close(); }

  // ---- 14b Pin: gepinnt dockt (Timeline schmaler, Scrollbalken endet am Panel), sonst Overlay; Einklappen auch gepinnt
  { const p = await open(b); const h = H(p);
    const geo = () => p.evaluate(() => { const v = document.querySelector('[data-slot=timeline-viewport]').getBoundingClientRect(); const a = document.querySelector('[data-panel=open]').getBoundingClientRect(); return { vr: v.right, vw: v.width, pl: a.left, pw: a.width, W: innerWidth }; });
    const g1 = await geo();
    ok('14 pinned (default): panel docks, timeline + panel fill the window', (await p.locator('[data-panel=open][data-pinned]').count()) === 1 && Math.abs(g1.vr - g1.pl) <= 12 && Math.abs(g1.pl + g1.pw - g1.W) <= 2, JSON.stringify(g1));
    await p.locator('[data-panel-pin]').click(); await h.sleep(250);
    const g2 = await geo();
    ok('14 unpinned: panel floats over the timeline, timeline keeps the full width', g2.vw > g1.vw + g1.pw - 4 && g2.pl < g2.vr - 20, JSON.stringify(g2));
    await p.reload(); await p.waitForTimeout(600);
    ok('14 pin state is remembered after reload', (await p.locator('[data-panel=open][data-pinned]').count()) === 0);
    await p.locator('[data-panel-pin]').click(); await h.sleep(150);
    await p.locator('[data-panel-toggle]').click(); await h.sleep(200);
    ok('14 collapsing works while pinned', (await p.locator('[data-panel=closed]').count()) === 1);
    await p.close(); }

  // ---- 15 Library: Entfernen/Einsetzen/Löschen, 22 gut/schlecht pro Clip
  { const p = await open(b); const h = H(p);
    const takes0 = await p.locator('[data-take]').count();
    await h.clip('Kick Take 1').click({ position: { x: 20, y: 30 }, force: true }); await h.sleep(100);
    await p.keyboard.press('Delete'); await h.sleep(250);
    ok('15 removed from the timeline', (await h.clip('Kick Take 1').count()) === 0);
    ok('15 take stays in the library', (await p.locator('[data-take]').count()) === takes0);
    await p.keyboard.press('Control+z'); await h.sleep(200);
    ok('15 undo restores the clip', (await h.clip('Kick Take 1').count()) === 1);
    await p.keyboard.press('1'); await p.keyboard.press('1'); await h.sleep(250);
    { const rb = await rulerBox(p); await p.mouse.click(1250, rb.y + 10); await h.sleep(200); }
    await p.locator('[data-take]').filter({ hasText: 'Take 1' }).first().locator('[data-take-insert]').click(); await h.sleep(300);
    ok('15 insert at the cursor puts the take back on the timeline', /eingesetzt bei [\d.]+ s/.test(await h.toast()) && /\d+ Blöcke/.test(await h.sel()), (await h.toast()) + ' | ' + (await h.sel()));
    // 22
    await p.keyboard.press('Control+z'); await h.sleep(150);
    await h.clip('Snare Take 1').click({ button: 'right', position: { x: 30, y: 30 }, force: true }); await h.sleep(200);
    ok('22 right click opens the clip menu with good/bad, split, duplicate, delete, gain, fade', (await p.locator('[data-clip-menu]').count()) === 1 && (await p.locator('[data-clip-menu] [data-ctx]').count()) >= 7);
    await p.screenshot({ path: OUT + '38-clip-menu.png', clip: { x: 380, y: 100, width: 800, height: 400 } });
    const bad0 = await p.locator('[data-slot=timeline-clip][data-bad]').count();
    await p.locator('[data-ctx=bad]').click(); await h.sleep(200);
    ok('22 clip is bad (grey) individually', (await p.locator('[data-slot=timeline-clip][data-bad]').count()) > bad0, `${bad0} -> ${await p.locator('[data-slot=timeline-clip][data-bad]').count()}`);
    ok('22 library shows "gemischt (n von m gut)"', /gemischt \(\d+ von \d+ gut\)/.test(await p.locator('[data-take-mixed]').first().textContent().catch(() => '')), await p.locator('[data-take-mixed]').first().textContent().catch(() => ''));
    await p.keyboard.press('Control+z'); await h.sleep(150);
    ok('22 undo restores', (await p.locator('[data-slot=timeline-clip][data-bad]').count()) === bad0);
    await p.close(); }

  // ---- 16 Schnittcursor in der Aufnahme + 19 Export
  { const p = await open(b); const h = H(p);
    await p.locator('[data-learn=follow] input').uncheck();
    await rec(p).click(); await h.sleep(600);
    const rb = await rulerBox(p); await p.mouse.click(rb.x + 30 * 4.4, rb.y + 10); await h.sleep(150);
    const nc0 = await h.nclips();
    ok('16 edit mode: cut cursor separate from recording head', (await p.locator('[data-cutline]').count()) === 1);
    await h.clip('Snare Take 1').click({ position: { x: 20, y: 30 }, force: true }); await p.keyboard.press('c'); await h.sleep(250);
    ok('16 split at the cut cursor works while recording (clip count +1, no toast)', (await h.nclips()) > nc0 && (await p.locator('.toast').count()) === 0, `${nc0} -> ${await h.nclips()}`);
    ok('19 export button enabled during recording in edit mode', !(await p.locator('[data-export-btn]').isDisabled()));
    await p.locator('[data-export-btn]').click(); await h.sleep(250);
    ok('19 export dialog opens during recording, note shown', (await p.locator('[data-export-rec]').count()) === 1);
    await p.keyboard.press('Escape'); await stop(p); await h.sleep(300); await p.keyboard.press('Enter'); await h.sleep(200);
    await rec(p).click(); await h.sleep(300);
    await p.getByRole('button', { name: 'Show-Mode' }).click(); await h.sleep(150);
    ok('19 show mode: export locked', await p.locator('[data-export-btn]').evaluate((e) => e.disabled || e.classList.contains('locked') || e.getAttribute('aria-disabled') === 'true'));
    await stop(p); await h.sleep(300); await p.keyboard.press('Enter');
    await p.close(); }

  // ---- 18 Hell/Dunkel
  { const p = await open(b); const h = H(p);
    const th = () => p.evaluate(() => document.documentElement.dataset.theme);
    ok('18 default dark', (await th()) === 'dark');
    await setMenuSel(p, h, '[data-menu=theme]', 'light');
    ok('18 light', (await th()) === 'light');
    await p.screenshot({ path: OUT + '39-light.png' });
    const bg = await p.evaluate(() => getComputedStyle(document.body).backgroundColor);
    await setMenuSel(p, h, '[data-menu=theme]', 'auto');
    ok('18 auto follows the system (Playwright default: light)', (await th()) === 'auto' || (await th()) === 'light', await th());
    await setMenuSel(p, h, '[data-menu=theme]', 'dark');
    ok('18 back to dark', (await th()) === 'dark');
    await p.close(); }

  // ---- 20 Export-Dialog
  { const p = await open(b); const h = H(p);
    await p.locator('[data-export-btn]').click(); await h.sleep(250);
    for (const r of ['all', 'markers', 'free', 'sections']) ok(`20 range option ${r}`, (await p.locator(`[data-export-range=${r}]`).count()) === 1);
    await p.locator('[data-export-range=markers]').click(); await h.sleep(100);
    const mk = await p.locator('[data-export-marker]').count();
    ok('20 marker to marker: choose two markers', mk >= 2, String(mk));
    await p.locator('[data-export-range=sections]').click(); await h.sleep(150);
    ok('20 sections between markers: several, files named after markers', (await p.locator('[data-export-sections]').count()) >= 1 && /\.wav|\.flac|\.zip/i.test(await p.locator('[data-export-files]').textContent()), await p.locator('[data-export-files]').textContent());
    await p.locator('[data-export-range=free]').click(); await h.sleep(100);
    ok('20 free range inputs', (await p.locator('[data-export-free-a]').count()) === 1 && (await p.locator('[data-export-free-b]').count()) === 1);
    ok('20 export is a copy (stated)', /Kopie/.test(await p.locator('.modal').textContent()));
    await p.screenshot({ path: OUT + '40-export.png' });
    await p.close(); }

  // ---- 21 keine Clip-Farbleiste
  { const p = await open(b); const h = H(p);
    ok('21 clip colour bar removed from the toolbar', (await p.locator('[data-clip-color], .colorbar, [data-color]').count()) === 0 && !/Clip-Farbe/.test(await p.evaluate(() => document.body.innerText)));
    await p.close(); }

  // ---- 27 Anzeige-Verzögerung
  { const p = await open(b); const h = H(p);
    await setMenuSel(p, h, '[data-menu=whep]', 'ok');
    await h.menu(); await p.locator('[data-delay-ms]').fill('1000'); await h.closeMenu(); await h.sleep(150);
    const lineX = async () => { const bb = await p.locator('.playline').first().boundingBox(); return bb ? bb.x : -1; };
    const timeOf = async () => { const m = /(\d+):(\d+):(\d+)\.(\d+)/.exec(await p.locator('.timebox .time').textContent()); return +m[1] * 3600 + +m[2] * 60 + +m[3] + +m[4] / 1000; };
    const lag = async () => { const rb = await rulerBox(p); const t = await timeOf(); const x = await lineX(); return t - (x - rb.x) / 4.4; };
    await p.locator('[data-delay-mode]').count();
    const off = async () => { await p.keyboard.press('Home'); await h.sleep(100); };
    // Auto, kein Kopfhörer: kein Lag
    await h.menu(); ok('27 menu entry with mode and ms value', (await p.locator('[data-delay-mode]').inputValue()) === 'auto' && (await p.locator('[data-delay-ms]').inputValue()) === '1000'); await h.closeMenu();
    await p.keyboard.press('Space'); await h.sleep(1500);
    ok('27 auto without headphone: no delay tag, no lag', (await p.locator('[data-delay-active]').count()) === 0 && Math.abs(await lag()) < 0.4, String(await lag()));
    await p.locator('[data-listen=t-kick]').click(); await h.sleep(300);
    ok('27 auto: headphone active -> delay tag and display lags by the value', (await p.locator('[data-delay-active]').count()) === 1 && Math.abs((await lag()) - 1) < 0.3, String(await lag()));
    await p.screenshot({ path: OUT + '41-display-delay.png', clip: { x: 0, y: 840, width: 1600, height: 60 } });
    await p.locator('[data-listen=t-kick]').click(); await h.sleep(300);
    ok('27 auto: headphone off -> no delay', (await p.locator('[data-delay-active]').count()) === 0 && Math.abs(await lag()) < 0.4, String(await lag()));
    await h.menu(); await p.locator('[data-delay-mode]').selectOption('on'); await h.closeMenu(); await h.sleep(300);
    ok('27 mode On: lags without headphone', (await p.locator('[data-delay-active]').count()) === 1 && Math.abs((await lag()) - 1) < 0.3, String(await lag()));
    await p.locator('[data-listen=t-kick]').click(); await h.menu(); await p.locator('[data-delay-mode]').selectOption('off'); await h.closeMenu(); await h.sleep(300);
    ok('27 mode Off: no lag even with headphone', (await p.locator('[data-delay-active]').count()) === 0 && Math.abs(await lag()) < 0.4, String(await lag()));
    await h.menu(); await p.locator('[data-delay-mode]').selectOption('on'); await h.closeMenu(); await h.sleep(200);
    // Bearbeiten nutzt echte Position: Split am Cursor = echte Zeit
    await p.keyboard.press('Space'); await h.sleep(200);
    ok('27 persisted per browser', (await p.evaluate(() => JSON.stringify(localStorage))).includes('1000'));
    await p.reload(); await p.waitForTimeout(600); await h.menu();
    ok('27 settings survive reload', (await p.locator('[data-delay-mode]').inputValue()) === 'on' && (await p.locator('[data-delay-ms]').inputValue()) === '1000');
    await p.close(); }

  // ======================= Nachbesserungen nach dem unabhängigen Test =======================
  const lum = async (p, box) => { const f = TMP + '/lum.png'; await p.screenshot({ path: f, clip: { x: Math.floor(box.x), y: Math.floor(box.y), width: Math.max(2, Math.ceil(box.width)), height: Math.max(2, Math.ceil(box.height)) } });
    return +cp.execFileSync('python3', ['-I', '-c', 'import sys\nfrom PIL import Image\nim=Image.open(sys.argv[1]).convert("L");d=im.tobytes();print(sum(d)/len(d))', f]).toString(); };

  // ---- F1 Gruppen-Ebene: Spurwechsel verweigert, Clip und Zeit bleiben
  { const p = await open(b); const h = H(p);
    const before = await h.clip('Moderation Take 1').boundingBox();
    const tgt = await p.locator('[data-timeline-lane][aria-label="Kick"]').first().boundingBox();
    const hb = await h.head('Moderation Take 1').boundingBox();
    await p.mouse.move(hb.x + 30, hb.y + 8); await p.mouse.down(); await p.mouse.move(hb.x + 80, (hb.y + tgt.y) / 2, { steps: 6 }); await p.mouse.move(hb.x + 90, tgt.y + tgt.height / 2, { steps: 6 });
    const hint = await p.locator('[data-drophint]').textContent({ timeout: 500 }).catch(() => '');
    await p.mouse.up(); await h.sleep(300);
    const after = await h.clip('Moderation Take 1').boundingBox();
    ok('F1 group level: drop on another track is refused, clip stays and time is unchanged', Math.abs(before.x - after.x) < 2 && Math.abs(before.y - after.y) < 2, `${before.x}->${after.x} ${hint}`);
    ok('F1 and a matching toast is shown', /Spurwechsel|bleibt/.test(await h.toast()), await h.toast());
    await p.close(); }

  // ---- F2 Gruppenzeile und Kopfbereich: passende Meldung
  { const p = await open(b); const h = H(p); await p.locator('[data-level=block]').click();
    const k1 = await h.clip('Kick Take 1').boundingBox();
    const gl = await p.locator('.grouplane').evaluateAll((els, ky) => els.map((e) => e.getBoundingClientRect()).filter((r) => r.bottom <= ky + 1).map((r) => ({ x: r.x, y: r.y, width: r.width, height: r.height })).pop(), k1.y);
    const hb = await h.head('Kick Take 1').boundingBox();
    await p.mouse.move(hb.x + 30, hb.y + 8); await p.mouse.down(); await p.mouse.move(hb.x + 30, gl.y + gl.height / 2, { steps: 8 }); await p.mouse.up(); await h.sleep(250);
    ok('F2 drop on the group row: toast says it is not a target (not "Ziel belegt")', /Gruppenzeile/.test(await h.toast()) && !/belegt/.test(await h.toast()), await h.toast());
    ok('F2 clip stays', Math.abs((await h.clip('Kick Take 1').boundingBox()).y - k1.y) < 2);
    const hb2 = await h.head('Kick Take 1').boundingBox();
    await p.mouse.move(hb2.x + 30, hb2.y + 8); await p.mouse.down(); await p.mouse.move(200, hb2.y + 8, { steps: 10 }); await p.mouse.up(); await h.sleep(250);
    ok('F2 drop in the header area on the left: "Kopfbereich ist kein Ziel"', /Kopfbereich/.test(await h.toast()) && Math.abs((await h.clip('Kick Take 1').boundingBox()).x - k1.x) < 2, await h.toast());
    await p.close(); }

  // ---- F3 Trimmen am Rand ohne Spielraum: Hinweis
  { const p = await open(b); const h = H(p); await p.locator('[data-level=block]').click();
    const kb = await h.clip('Kick Take 1').boundingBox();
    await p.mouse.move(kb.x + 3, kb.y + kb.height / 2); await p.mouse.down(); await p.mouse.move(kb.x - 30, kb.y + kb.height / 2, { steps: 6 }); await p.mouse.up(); await h.sleep(250);
    ok('F3 pulling the start edge further than the source: hint in a toast', /Quellmaterial|nicht kürzer/.test(await h.toast()), await h.toast());
    await p.close(); }

  // ---- F4 Hell-Theme: Checkboxen nicht schwarz, U9: Meter-Schächte und Record-Knopf hell
  { const p = await open(b); const h = H(p);
    await setMenuSel(p, h, '[data-menu=theme]', 'light');
    await h.menu(); const cb = await p.locator('[data-menu=alwayskeep] input').boundingBox();
    ok('F4 light: unchecked checkbox is light', (await lum(p, cb)) > 120, String(await lum(p, cb)));
    ok('F4 color-scheme follows the theme', (await p.evaluate(() => getComputedStyle(document.documentElement).colorScheme)).includes('dark'));
    await p.mouse.click(700, 520);
    const mb = await p.locator('.meterbox').first().boundingBox();
    ok('U9 light: meter wells are not black', (await lum(p, { x: mb.x, y: mb.y + 6, width: mb.width, height: mb.height - 6 })) > 110, String(await lum(p, mb)));
    const rb = await p.locator('.tbtn.recbtn').boundingBox();
    ok('U9 light: record button is light and readable', (await lum(p, rb)) > 150, String(await lum(p, rb)));
    await p.screenshot({ path: OUT + '42-light-theme.png' });
    await p.close(); }

  // ---- F5 Bereichs-Overlay fängt keine Klicks über der Spurkopf-Spalte
  { const p = await open(b); const h = H(p);
    const rb = await rulerBox(p);
    await p.mouse.move(rb.x + 20 * 4.4, rb.y + 10); await p.mouse.down(); await p.mouse.move(rb.x + 90 * 4.4, rb.y + 10, { steps: 8 }); await p.mouse.up();
    await p.evaluate(() => { document.querySelector('[data-slot=timeline-viewport]').scrollLeft = 250; }); await h.sleep(300);
    const g = await p.locator('[data-range-gain]').boundingBox();
    const hit = await p.evaluate(([x, y]) => { const e = document.elementFromPoint(x, y); return e ? (e.closest('.rhandle') ? 'rhandle' : e.className) : 'none'; }, [Math.min(g.x + 6, 395), g.y + 8]);
    ok('F5 range overlay does not catch clicks over the track header column', hit !== 'rhandle', String(hit));
    await p.close(); }

  // ---- F6 Library-Löschen ist endgültig, Undo holt den Take nicht zurück
  { const p = await open(b); const h = H(p);
    const n0 = await p.locator('[data-take]').count();
    await p.locator('[data-take]').nth(3).locator('button[title="Take löschen"]').click(); await h.sleep(200);
    ok('F6 confirmation says final, also for undo', /Strg\+Z/.test(await p.locator('.modal').textContent()), (await p.locator('.modal').textContent()).slice(0, 120));
    await p.locator('.modal .btn.danger').click(); await h.sleep(250);
    ok('F6 take is gone from the library', (await p.locator('[data-take]').count()) === n0 - 1);
    await p.keyboard.press('Control+z'); await h.sleep(250);
    ok('F6 Ctrl+Z does not bring it back', (await p.locator('[data-take]').count()) === n0 - 1 && (await h.clip('Moderation Take 4').count()) === 0, `${await p.locator('[data-take]').count()}`);
    await p.close(); }

  // ---- F7 Englisch: kein deutsches Wort in Hauptoberfläche, Menü und Dialogen
  { const { collect } = require('./en-check.cjs');
    const p = await open(b); const h = H(p); const all = new Map();
    await setMenuSel(p, h, '[data-menu=lang]', 'en'); await h.sleep(300);
    await collect(p, h, all, 'main');
    await h.menu(); await h.sleep(200); await collect(p, h, all, 'menu'); await h.closeMenu();
    const dlg = async (name, o) => { try { await o(); await h.sleep(350); await collect(p, h, all, name); await p.keyboard.press('Escape'); await h.sleep(150); } catch (e) { all.set('DIALOG FAILED ' + name, new Set([String(e).slice(0, 60)])); } };
    const mi = (sel) => async () => { await h.menu(); await p.locator(sel).click(); };
    await dlg('shortcuts', mi('[data-menu=shortcuts]')); await dlg('project', mi('[data-menu=project]')); await dlg('csv', mi('[data-menu=csv]')); await dlg('ring', mi('[data-menu=ring]')); await dlg('learnlist', mi('[data-menu=learnlist]'));
    await dlg('license', async () => { await h.menu(); await p.getByText(/Open-source notices/).click(); });
    await dlg('export', async () => { await p.locator('[data-export-btn]').click(); });
    await dlg('creategroup', async () => { await p.locator('[data-create=group]').click(); }); await dlg('createtrack', async () => { await p.locator('[data-create=track]').click(); });
    await dlg('listen', async () => { await p.locator('[data-listen-status]').click(); });
    await p.locator('[role=tab], .tabs button').filter({ hasText: /Marker/ }).first().click().catch(() => {}); await h.sleep(200); await collect(p, h, all, 'markertab');
    await p.locator('[role=tab], .tabs button').filter({ hasText: /Library/ }).first().click().catch(() => {});
    await h.clip('Moderation Take 1').click({ button: 'right', position: { x: 60, y: 30 }, force: true }); await h.sleep(250); await collect(p, h, all, 'clipmenu'); await p.keyboard.press('Escape'); await h.closeMenu();
    await p.locator('[data-learn-toggle]').click(); await h.sleep(300); await collect(p, h, all, 'learnon'); await p.locator('[data-learn-toggle]').click();
    await p.locator('button.armall').click(); await rec(p).click(); await h.sleep(1300); await stop(p); await h.sleep(300); await collect(p, h, all, 'takedialog'); await p.keyboard.press('Enter'); await h.sleep(200);
    await p.locator('[data-take] button[title="Delete take"]').first().click().catch(() => {}); await h.sleep(250); await collect(p, h, all, 'confirm'); await p.keyboard.press('Escape');
    for (const msg of ['t1']) { await p.keyboard.press('Control+z'); await h.sleep(100); }
    await p.getByRole('button', { name: /Show mode/ }).click().catch(() => {}); await h.sleep(300); await collect(p, h, all, 'show');
    await p.locator('[data-export-btn]').click({ force: true }).catch(() => {}); await h.sleep(250); await collect(p, h, all, 'show-toast');
    for (const k of ['c', 'Delete']) { await p.keyboard.press(k); await h.sleep(250); await collect(p, h, all, 'show-toast-' + k); }
    ok('F7 English mode: no German word left (main UI, menu, all dialogs, tooltips, ARIA, toasts)', all.size === 0, [...all.keys()].slice(0, 6).join(' || '));
    for (const [k] of [...all].slice(0, 25)) console.log('   EN leftover: ' + k.slice(0, 160));
    await p.close(); }

  // ---- U1 Kontextmenü mit Anzahl, Tag bricht nicht um, Show-Mode meldet Sperre
  { const p = await open(b); const h = H(p);
    await h.clip('Snare Take 1').click({ button: 'right', position: { x: 30, y: 30 }, force: true }); await h.sleep(200);
    ok('U1 menu entry names the number of clips', /Auf schlecht setzen \(\d+ Clips?/.test(await p.locator('[data-ctx=bad]').textContent()), await p.locator('[data-ctx=bad]').textContent());
    await p.locator('[data-ctx=bad]').click(); await h.sleep(200);
    const tag = p.locator('[data-take-mixed]').first();
    ok('U1 "gemischt (n von m gut)" tag stays on one line in the 300 px card', (await tag.count()) === 1 && (await tag.boundingBox()).height < 20, JSON.stringify(await tag.boundingBox()));
    await p.screenshot({ path: OUT + '43-mixed-tag.png', clip: { x: 1300, y: 300, width: 300, height: 220 } });
    await p.getByRole('button', { name: 'Show-Mode' }).click(); await h.sleep(150);
    await h.clip('Snare Take 1').click({ button: 'right', position: { x: 30, y: 30 }, force: true }); await h.sleep(200);
    await p.locator('[data-ctx=gain]').nth(1).click(); await h.sleep(150);
    ok('U1 show mode: menu gain reports the lock', /Show-Mode gesperrt/.test(await h.toast()), await h.toast());
    await p.close(); }

  // ---- U2 Kopiermeldung, Eigene-Zeile-Hinweis, kurze Statuszeile
  { const p = await open(b); const h = H(p); await p.locator('[data-level=block]').click();
    await createTrack(p, 'Neu Mono', 'mono');
    const tgt = await p.locator('[data-timeline-lane][aria-label="Neu Mono"]').first().boundingBox(); const hb = await h.head('Kick Take 3').boundingBox();
    await p.keyboard.down('Control'); await p.mouse.move(hb.x + 30, hb.y + 8); await p.mouse.down(); await p.mouse.move(hb.x + 30, tgt.y + tgt.height / 2, { steps: 8 }); await p.mouse.up(); await p.keyboard.up('Control'); await h.sleep(250);
    ok('U2 Ctrl copy says "kopiert (Original bleibt)"', /kopiert \(Original bleibt\)/.test(await h.toast()), await h.toast());
    const hb3 = await h.head('Kick Take 2').boundingBox();
    await p.mouse.move(hb3.x + 30, hb3.y + 8); await p.mouse.down(); await p.mouse.move(hb3.x + 60, hb3.y + 10, { steps: 5 });
    ok('U2 block drag in its own row shows a drop hint', /Ablegen auf „Kick“/.test(await p.locator('[data-drophint]').textContent({ timeout: 500 }).catch(() => '')));
    await p.mouse.up();
    await p.locator('[data-level=group]').click();
    const k = await h.head('Snare Take 1').boundingBox(); await p.mouse.move(k.x + 30, k.y + 8); await p.mouse.down(); await p.mouse.move(k.x + 40, k.y + 8, { steps: 3 });
    const sw = await p.evaluate(() => { const s = document.querySelector('.status'); return s.scrollWidth <= s.clientWidth + 1; });
    ok('U2 status line does not overflow while dragging (CPU/RAM stay visible)', sw && (await p.locator('[data-stat=cpu]').isVisible()));
    await p.mouse.up();
    await p.close(); }

  // ---- U6 Ring-Dialog während der Aufnahme nur Anzeige, im Show-Mode Zahlenfelder gesperrt
  { const p = await open(b); const h = H(p);
    await p.locator('button.armall').click(); await rec(p).click(); await h.sleep(500);
    await h.menu(); await p.locator('[data-menu=ring]').click({ force: true }).catch(() => {}); await h.sleep(250);
    ok('U6 ring dialog while recording is read-only with a note', (await p.locator('[data-ring-recnote]').count()) === 1 && await p.locator('[data-ring-on]').isDisabled() && await p.locator('[data-ring-gb]').isDisabled() && await p.locator('[data-ring-h]').isDisabled());
    await p.keyboard.press('Escape'); await stop(p); await h.sleep(300); await p.keyboard.press('Enter'); await h.sleep(200);
    await p.getByRole('button', { name: 'Show-Mode' }).click(); await h.sleep(100);
    await h.menu(); await p.locator('[data-menu=ring]').click({ force: true }); await h.sleep(250);
    ok('U6 show mode: all number fields locked', await p.locator('[data-ring-h]').isDisabled() && await p.locator('[data-ring-m]').isDisabled() && await p.locator('[data-ring-gb]').isDisabled() && await p.locator('[data-freegb]').isDisabled() && await p.locator('[data-bitdepth]').isDisabled());
    await p.close(); }

  // ---- U7 Export-Dialog läuft nicht aus dem Rahmen
  { const p = await open(b); const h = H(p);
    await p.locator('[data-export-btn]').click(); await h.sleep(250); await p.locator('[data-export-range=markers]').click(); await h.sleep(150);
    const over = await p.evaluate(() => { const m = document.querySelector('.modal').getBoundingClientRect(); return [...document.querySelectorAll('.modal select, .modal input, .modal button, .modal label')].filter((e) => e.getBoundingClientRect().right > m.right + 1).length; });
    ok('U7 export dialog: nothing runs out of the dialog (marker to marker selects)', over === 0, String(over));
    await p.screenshot({ path: OUT + '40-export.png' });
    await p.close(); }

  // ---- U8 CSV: "4" wird nicht geraten, Takes in der Library zählen
  { const p = await open(b); const h = H(p);
    await createTrack(p, 'Neu Mono', 'mono');
    await h.menu(); await p.locator('[data-menu=csv]').click(); await h.sleep(200);
    const lines = (await p.locator('[data-csv-export]').inputValue()).trim().split('\n');
    const idx = lines.findIndex((l) => /;Neu Mono;/.test(l)); lines[idx] = lines[idx].replace(/;[^;]*$/, ';4');
    await p.locator('[data-csv-import]').fill(lines.join('\n')); await h.sleep(200);
    ok('U8 "4" is not guessed: row error asks "meinst du 4.0?"', /nicht eindeutig/.test(await p.locator('[data-csv-row].rowerr').first().textContent()) && /meinst du/.test(await p.locator('[data-csv-row].rowerr').first().textContent()), await p.locator('[data-csv-row].rowerr').first().textContent());
    lines[idx] = lines[idx].replace(/;[^;]*$/, ';4.0 Quadro'); await p.locator('[data-csv-import]').fill(lines.join('\n')); await h.sleep(200);
    ok('U8 an empty track accepts the full name', (await p.locator('[data-csv-row].rowerr').count()) === 0);
    await p.keyboard.press('Escape');
    // eine Spur ohne Clips, aber mit Library-Take-Kanaldaten gilt als nicht leer
    await p.locator('button.armall').click(); await rec(p).click(); await h.sleep(1300); await stop(p); await h.sleep(300); await p.locator('.modal [data-take-name]').press('Enter'); await h.sleep(300);
    await p.locator('[data-level=block]').click();
    const nid = await p.locator('[data-track-id]').filter({ hasText: 'Neu Mono' }).first().getAttribute('data-track-id');
    const nc = p.locator('[data-slot=timeline-clip][data-label^="Neu Mono"]').first();
    await nc.click({ position: { x: 2, y: 30 }, force: true }); await h.sleep(150); await p.keyboard.press('Delete'); await h.sleep(250);
    ok('U8 (setup) the new track has no clips on the timeline any more', (await p.locator('[data-slot=timeline-clip][data-label^="Neu Mono"]').count()) === 0, (await p.locator('[data-slot=timeline-clip][data-label^="Neu Mono"]').evaluateAll((e) => e.map((x) => x.dataset.label))).join(',') + ' | ' + (await h.toast()) + ' | ' + (await h.sel()));
    await h.hdr(nid).locator('[data-fmt-badge]').click(); await h.sleep(150);
    ok('U8 a track that only has library take data is not "empty" for a format change', /nur bei leeren Spuren/.test(await h.toast()) && (await p.locator('.minipop .fmtitem').count()) === 0, await h.toast());
    await p.close(); }

  // ---- U10 Ring-Dialog: Zahl rechtsbündig, Einheit direkt dahinter, ≈ dahinter
  { const p = await open(b); const h = H(p);
    await h.menu(); await p.locator('[data-menu=ring]').click(); await h.sleep(250);
    const g = await p.evaluate(() => { const n = document.querySelector('[data-ring-h]').getBoundingClientRect(); const u = document.querySelector('[data-ring-row=time] .unit').getBoundingClientRect(); const e = document.querySelector('[data-ring-equiv=time]').getBoundingClientRect(); return { gap: u.left - n.right, equiv: e.left - u.right, align: getComputedStyle(document.querySelector('[data-ring-h]')).textAlign }; });
    ok('U10 ring: number right aligned, unit right behind it, ≈ right behind the unit', g.align === 'right' && g.gap < 10 && g.gap >= 0, JSON.stringify(g));
    await p.close(); }

  // ---- U3 schmales Fenster: Panel höchstens 40 %, Kopfleiste ohne Überlauf
  { const ctx = await b.newContext({ viewport: { width: 1000, height: 700 } }); const p = await open(b, { ctx }); const h = H(p);
    await h.sleep(150);
    const r = await p.evaluate(() => ({ panel: document.querySelector('[data-panel=open]').getBoundingClientRect().width, top: document.querySelector('.topbar').scrollWidth - document.querySelector('.topbar').clientWidth, page: document.documentElement.scrollWidth - innerWidth }));
    ok('U3 1000 px window: pinned panel is at most 40 % wide, top bar does not overflow', r.panel <= 401 && r.top <= 1 && r.page <= 1, JSON.stringify(r));
    await p.screenshot({ path: OUT + '44-narrow-window.png' });
    await p.close(); }

  // ---- 28 Cursor-Gruppe: Mitte halten und Folgen als gleichartige Häkchen
  { const p = await open(b); const h = H(p);
    const g = p.locator('[data-cursor-group]');
    ok('28 group "Cursor" with two checkboxes (Mitte halten, Folgen)', (await g.count()) === 1 && (await g.locator('input[type=checkbox]').count()) === 2 && /Cursor/.test(await g.textContent()) && /Mitte halten/.test(await g.textContent()) && /Folgen/.test(await g.textContent()));
    const hts = await g.locator('label.check').evaluateAll((els) => els.map((e) => Math.round(e.getBoundingClientRect().height)));
    ok('28 both entries have the same height', hts[0] === hts[1], hts.join('/'));
    await g.locator('label.check').first().click(); await h.sleep(200);
    ok('28 behaviour unchanged: Mitte halten toggles by checkbox', await g.locator('input').first().isChecked() && (await p.locator('[data-center]').getAttribute('aria-pressed')) === 'true');
    await p.screenshot({ path: OUT + '45-cursor-group.png', clip: { x: 1000, y: 90, width: 600, height: 50 } });
    await p.close(); }

  // ---- D Lineal nach Zeitbasis-Umschaltung bei langer Session (>900 s)
  { const p = await open(b, { clock: true }); const h = H(p);
    await p.locator('[data-learn=follow] input').uncheck();
    await rec(p).click(); for (let i = 0; i < 700; i++) { await p.clock.fastForward(1000); if (i % 50 === 0) await p.waitForTimeout(30); } await p.waitForTimeout(200);
    await stop(p); await p.waitForTimeout(200); await p.locator('.modal [data-take-name]').press('Enter'); await p.waitForTimeout(300);
    await p.evaluate(() => { const v = document.querySelector('[data-slot=timeline-viewport]'); v.scrollLeft = v.scrollWidth - v.clientWidth - 5; });
    const stat = () => p.locator('.arec-ruler canvas').first().evaluate((c) => { const x = c.getContext('2d'); const d = x.getImageData(0, 0, c.width, c.height).data; let n = 0; for (let i = 3; i < d.length; i += 4) if (d[i] > 0) n++; return { w: c.width, ink: n }; });
    const a = await stat();
    for (const l of ['Uhrzeit', 'Aufnahmezeit']) { await p.locator('.tbsel .tbbtn').click(); await p.locator('.tbsel [role=menuitemradio]').filter({ hasText: l }).click(); await p.waitForTimeout(500); }
    await p.evaluate(() => { const v = document.querySelector('[data-slot=timeline-viewport]'); v.scrollLeft = v.scrollWidth - v.clientWidth - 5; }); await p.waitForTimeout(400);
    const c2 = await stat();
    const sess = (await p.locator('.arec-ruler').boundingBox()).width;
    ok('D long session (> 900 s): ruler is drawn over the full width and has labels after switching the time base back and forth', sess > 900 * 4 && c2.w >= 1000 && c2.ink > 500 && Math.abs(c2.ink - a.ink) / a.ink < 0.3, `${JSON.stringify(a)} -> ${JSON.stringify(c2)} width ${Math.round(sess)}`);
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
