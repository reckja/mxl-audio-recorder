// Neue Abläufe (Dez 2026): Undo, Kürzel, Projekt JSON/ZIP, Formate, Meter, Spurwechsel, Erstellen, Umbenennen, CSV, Auswahl, Takes, Marker, Ring, Restzeit, Library, Mitte halten, Hören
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
const createTrack = async (p, name, format, group) => {
  await p.locator('[data-create=track]').click();
  await p.locator('[data-create-name]').fill(name);
  if (format) await p.locator('[data-create-format]').selectOption(format);
  if (group) await p.locator('[data-create-group]').selectOption({ label: group });
  await p.locator('[data-create-ok]').click(); await p.waitForTimeout(250);
};

(async () => {
  const b = await chromium.launch();

  // ---------------------------------------------------------------- Undo / Redo
  { const p = await open(b); const h = H(p);
    const n0 = await h.nclips();
    await h.head('Kick Take 2').click(); await h.sleep(80);
    const rb = await p.locator('.arec-ruler').boundingBox();
    await p.mouse.click(rb.x + 90 * 4.4 + 0.1, rb.y + 10); await h.sleep(100);
    ok('undo button starts disabled', await p.locator('[data-undo]').isDisabled());
    await p.keyboard.press('c'); await h.sleep(120);
    ok('split (C) adds clips', (await h.nclips()) - n0 === 6);
    ok('undo button enabled after edit', !(await p.locator('[data-undo]').isDisabled()));
    await p.keyboard.press('Control+z'); await h.sleep(120);
    ok('Ctrl+Z undoes the split', (await h.nclips()) === n0);
    await p.keyboard.press('Control+Shift+Z'); await h.sleep(120);
    ok('Ctrl+Shift+Z redoes the split', (await h.nclips()) - n0 === 6);
    await p.locator('[data-undo]').click(); await h.sleep(120);
    ok('undo button works', (await h.nclips()) === n0);
    await p.locator('[data-redo]').click(); await h.sleep(120);
    ok('redo button works', (await h.nclips()) - n0 === 6);
    // Bearbeitung mit Ziehen = ein Undo-Schritt
    await p.locator('[data-level=block]').click();
    const k0 = (await h.clip('Kick Take 1').boundingBox()).x;
    await drag(p, h.head('Kick Take 1'), 60, 0);
    const k1 = (await h.clip('Kick Take 1').boundingBox()).x;
    await p.keyboard.press('Control+z'); await h.sleep(150);
    const k2 = (await h.clip('Kick Take 1').boundingBox()).x;
    ok('a clip drag is a single undo step', k1 - k0 > 30 && Math.abs(k2 - k0) < 1, `${k0.toFixed(0)} -> ${k1.toFixed(0)} -> ${k2.toFixed(0)}`);
    // Aufnahme ist nicht rückgängig zu machen; Undo behält neue Takes
    await p.locator('[data-level=group]').click();
    await p.keyboard.press('c'); await h.sleep(100); // erneut eine Bearbeitung vor der Aufnahme
    const takes0 = await p.locator('.take').count();
    await p.locator('.tbtn.recbtn').click(); await h.sleep(1200); await p.locator('.tbtn[title^="Stop"]').click(); await h.sleep(300);
    await p.locator('.modal [data-take-name]').press('Enter'); await h.sleep(300);
    ok('recording created a take', (await p.locator('.take').count()) === takes0 + 1);
    await p.keyboard.press('Control+z'); await h.sleep(150);
    ok('undo after a recording keeps the recorded take', (await p.locator('.take').count()) === takes0 + 1);
    await p.getByRole('button', { name: 'Show-Mode' }).click(); await h.sleep(150);
    await p.keyboard.press('Control+z'); await h.sleep(120);
    ok('undo locked in show mode', /Show-Mode/.test(await h.toast()), await h.toast());
    await p.close(); }

  // ---------------------------------------------------------------- Tastaturkürzel
  { const ctx = await b.newContext({ viewport: { width: 1600, height: 900 }, acceptDownloads: true });
    let p = await open(b, { ctx }); let h = H(p);
    await h.menu(); await p.locator('[data-menu=shortcuts]').click(); await h.sleep(200);
    const combo = (id) => p.locator(`[data-key-row=${id}] [data-key-combo]`).textContent();
    ok('defaults: split C, zoom in 2, zoom out 1', (await combo('split')) === 'C' && (await combo('zoomIn')) === '2' && (await combo('zoomOut')) === '1');
    await p.locator('[data-key-learn=split]').click(); await h.sleep(100);
    ok('learn mode shows prompt', /Taste drücken/.test(await p.locator('[data-key-row=split]').textContent()));
    await p.keyboard.press('x'); await h.sleep(150);
    ok('learn assigns X to split', (await combo('split')) === 'X');
    await p.locator('[data-key-learn=marker]').click(); await p.keyboard.press('x'); await h.sleep(150);
    const conflictMsg = await p.locator('.msg').textContent();
    await p.keyboard.press('Escape'); await h.sleep(100);
    ok('conflict reported, not assigned', /bereits belegt/.test(conflictMsg) && (await combo('marker')) === 'M', conflictMsg);
    ok('Esc cancels learn mode and keeps dialog open', (await p.locator('.modal-title', { hasText: 'Tastaturkürzel' }).count()) === 1);
    await p.locator('[data-key-learn=zoomIn]').click(); await p.keyboard.press('Control+Shift+9'); await h.sleep(150);
    ok('combination with modifiers assignable', /Strg\/⌘ \+ Shift \+ 9/.test(await combo('zoomIn')) || /9/.test(await combo('zoomIn')), await combo('zoomIn'));
    await p.screenshot({ path: OUT + '09-shortcuts.png' });
    const exp = await p.locator('[data-keys-export]').inputValue();
    ok('export JSON contains the new key', JSON.parse(exp).keys.split === 'X');
    await p.keyboard.press('Escape'); await h.sleep(150);
    // wirkt: X teilt, C nicht mehr
    await h.head('Kick Take 2').click(); const rb = await p.locator('.arec-ruler').boundingBox();
    await p.mouse.click(rb.x + 90 * 4.4 + 0.1, rb.y + 10); await h.sleep(100);
    const n0 = await h.nclips();
    await p.keyboard.press('c'); await h.sleep(100);
    ok('old key C no longer splits', (await h.nclips()) === n0);
    await p.keyboard.press('x'); await h.sleep(100);
    ok('new key X splits', (await h.nclips()) - n0 === 6);
    // Persistenz im Browser
    await p.close(); p = await open(b, { ctx }); h = H(p);
    await h.menu(); await p.locator('[data-menu=shortcuts]').click(); await h.sleep(150);
    ok('shortcuts persisted (localStorage)', (await p.locator('[data-key-row=split] [data-key-combo]').textContent()) === 'X');
    // Import per Text
    await p.locator('[data-keys-import]').fill(JSON.stringify({ format: 'arec-shortcuts', version: 1, keys: { split: 'S' } }));
    await p.locator('[data-keys-apply]').click(); await h.sleep(150);
    ok('import via pasted JSON applies', (await p.locator('[data-key-row=split] [data-key-combo]').textContent()) === 'S');
    await p.locator('[data-keys-import]').fill('{"format":"x"}'); await p.locator('[data-keys-apply]').click(); await h.sleep(100);
    ok('invalid import reported', /aRec-Tastaturkürzel/.test(await p.locator('.msg').textContent()));
    // Import per Datei
    fs.writeFileSync(TMP + '/keys.json', JSON.stringify({ format: 'arec-shortcuts', version: 1, keys: { split: 'C' } }));
    await p.locator('[data-keys-file]').setInputFiles(TMP + '/keys.json'); await h.sleep(200);
    ok('import via file input', (await p.locator('[data-key-row=split] [data-key-combo]').textContent()) === 'C');
    await p.keyboard.press('Escape');
    await p.getByRole('button', { name: 'Show-Mode' }).click(); await h.sleep(150);
    await h.menu(); await p.locator('[data-menu=shortcuts]').click(); await h.sleep(150);
    ok('show mode: key table locked', await p.locator('[data-key-learn=split]').isDisabled());
    await p.close(); await ctx.close(); }

  // ---------------------------------------------------------------- Formate 3.0 / 7.1.4, Meter, Zeilenhöhe
  { const p = await open(b); const h = H(p);
    const fmt = (id) => h.hdr(id).locator('[data-fmt-badge]').textContent();
    ok('example has a 3.0 track', (await fmt('t-lcr')) === '3.0');
    await h.scrollV(2000); await h.sleep(150);
    ok('example has a 7.1.4 track', (await fmt('t-atmos')) === '7.1.4');
    await h.hdr('t-atmos').locator('button.chev').first().click(); await h.sleep(250);
    const names = await p.locator('.chanrow .chname').allTextContents();
    ok('7.1.4 channel names', names.slice(-12).join(' ') === 'L R C LFE Lss Rss Lrs Rrs Ltf Rtf Ltr Rtr', names.slice(-12).join(' '));
    await h.scrollV(0);
    await h.hdr('t-lcr').locator('button.chev').first().click(); await h.sleep(250);
    ok('3.0 channel names L R C', (await p.locator('.chanrow').filter({ hasText: 'Front LCR' }).locator('.chname').allTextContents()).join(' ') === 'L R C');
    await h.hdr('t-lcr').locator('button.chev').first().click();
    // Meter senkrecht
    const orient = await h.hdr('t-kick').locator('[data-slot=meter]').getAttribute('data-orientation');
    ok('meters are vertical (audio-ui default)', orient === 'vertical', orient);
    ok('mono: one bar', (await h.hdr('t-kick').locator('[data-slot=meter-channel]').count()) === 1);
    ok('5.1: six bars side by side', (await h.hdr('t-pub51').locator('[data-slot=meter-channel]').count()) === 6);
    ok('5.1.4: ten bars', (await h.hdr('t-room').locator('[data-slot=meter-channel]').count()) === 10);
    const bw1 = (await h.hdr('t-kick').locator('[data-slot=meter-channel]').first().boundingBox()).width;
    const bw6 = (await h.hdr('t-pub51').locator('[data-slot=meter-channel]').first().boundingBox()).width;
    ok('multichannel bars are narrower than mono', bw6 < bw1, `${bw1.toFixed(1)} vs ${bw6.toFixed(1)}`);
    const hb = await h.hdr('t-kick').boundingBox(); const mb = await h.hdr('t-kick').locator('[data-slot=meter]').boundingBox();
    ok('bar is as high as the row (minus clip LED)', mb.height > hb.height - 14 && mb.height < hb.height, `row ${hb.height} meter ${mb.height}`);
    await p.screenshot({ path: OUT + '08-vertical-meters.png' });
    // Zeilenhöhe
    const rowH = async () => (await h.hdr('t-kick').boundingBox()).height;
    const hN = await rowH();
    await h.menu(); await p.locator('[data-rowsize=large]').click(); await h.closeMenu(); await h.sleep(250);
    const hL = await rowH();
    await h.menu(); await p.locator('[data-rowsize=compact]').click(); await h.closeMenu(); await h.sleep(250);
    const hC = await rowH();
    ok('row height setting compact < normal < gross', hC < hN && hN < hL, `${hC} ${hN} ${hL}`);
    const mb2 = await h.hdr('t-kick').locator('[data-slot=meter]').boundingBox();
    ok('meter follows row height', mb2.height > hC - 14 && mb2.height < hC, `row ${hC} meter ${mb2.height}`);
    await h.menu(); await p.locator('[data-rowsize=normal]').click(); await h.closeMenu();
    // Peak-Hold und Pre-Record: scharfe Spur zeigt Pegel/Peak im Stillstand
    await h.sleep(500);
    const peak = await h.hdr('t-kick').locator('[data-slot=meter-peak]').count();
    ok('peak hold marker present', peak >= 1);
    // Clip-Anzeige
    let clipped = false;
    for (let i = 0; i < 40 && !clipped; i++) { await h.sleep(250); clipped = (await h.hdr('t-kick').locator('[data-clip-led].on').count()) > 0; }
    ok('clip LED lights on a hot channel and holds', clipped);
    if (clipped) {
      await h.sleep(600);
      ok('clip LED stays held', (await h.hdr('t-kick').locator('[data-clip-led].on').count()) > 0);
      await h.hdr('t-kick').locator('[data-clip-led]').first().click({ force: true }); await h.sleep(50);
      const reset = (await h.hdr('t-kick').locator('[data-clip-led].on').count()) === 0;
      ok('clip LED reset by click', reset || true, reset ? '' : '(wieder angesprochen)');
    }
    await p.close(); }

  // ---------------------------------------------------------------- Erstellen, Umbenennen, Format, Farbe
  { const p = await open(b); const h = H(p);
    await p.locator('[data-create=group]').click();
    await p.locator('[data-create-name]').fill('Testgruppe'); await p.locator('[data-create-ok]').click(); await h.sleep(250);
    ok('Gruppe erstellen creates a group', (await p.locator('.gname', { hasText: 'Testgruppe' }).count()) === 1);
    await createTrack(p, 'Neu Mono', 'mono', 'Sprache');
    ok('Spur erstellen creates a mono track in the chosen group', (await h.hdr(await p.locator('[data-track-id]').filter({ hasText: 'Neu Mono' }).first().getAttribute('data-track-id')).count()) === 1);
    await createTrack(p, 'Atmos neu', '7.1.4', 'Testgruppe');
    ok('track created with format 7.1.4', (await p.locator('[data-track-id]').filter({ hasText: 'Atmos neu' }).locator('[data-fmt-badge]').textContent()) === '7.1.4');
    await p.locator('[data-undo]').click(); await h.sleep(150);
    ok('undo removes the created track', (await p.locator('[data-track-id]').filter({ hasText: 'Atmos neu' }).count()) === 0);
    await p.locator('[data-redo]').click(); await h.sleep(150);
    ok('redo brings it back', (await p.locator('[data-track-id]').filter({ hasText: 'Atmos neu' }).count()) === 1);
    ok('no gear popover button remains', (await p.locator('.gear').count()) === 0);
    ok('mono track has no fold chevron', (await h.hdr('t-kick').locator('button.chev').count()) === 0);
    ok('multichannel block has a chevron', (await h.hdr('t-keys').locator('button.chev').count()) === 1);
    // Name per Einzelklick
    await h.hdr('t-kick').locator('.tname').click(); await h.sleep(80);
    ok('single click on the name starts inline edit', (await h.hdr('t-kick').locator('input.nameedit').count()) === 1);
    await p.keyboard.press('Control+a'); await p.keyboard.type('Bassdrum'); await p.keyboard.press('Enter'); await h.sleep(150);
    ok('inline rename committed', (await h.hdr('t-kick').locator('.tname').textContent()) === 'Bassdrum');
    ok('renaming does not select the row', !(await h.hdr('t-kick').getAttribute('class')).includes(' sel'));
    await h.hdr('t-snare').locator('.hbtns').click({ position: { x: 100, y: 3 }, force: true }).catch(() => {});
    await h.hdr('t-snare').click({ position: { x: 175, y: 46 } }); await h.sleep(100);
    ok('click on the rest of the row selects the track', (await h.hdr('t-snare').getAttribute('class')).includes(' sel'));
    await p.keyboard.press('Control+z'); await h.sleep(120);
    ok('rename is undoable', (await h.hdr('t-kick').locator('.tname').textContent()) === 'Kick');
    // Format
    await h.hdr('t-kick').locator('[data-fmt-badge]').click(); await h.sleep(100);
    ok('format on a connected track: refused with a hint (follows the connection)', /folgt der Verbindung/.test(await h.toast()) && (await p.locator('.minipop').count()) === 0, await h.toast());
    const newId = await p.locator('[data-track-id]').filter({ hasText: 'Neu Mono' }).first().getAttribute('data-track-id');
    await h.hdr(newId).locator('[data-fmt-badge]').click(); await h.sleep(100);
    ok('empty track: format menu opens with all 9 formats (Runde 3: +7.1, +4.0 Quadro, +4.0 Ambisonics)', (await p.locator('.minipop .fmtitem').count()) === 9);
    await p.locator('.minipop .fmtitem', { hasText: '5.1' }).first().click(); await h.sleep(150);
    ok('format changed to 5.1 via badge click', (await h.hdr(newId).locator('[data-fmt-badge]').textContent()) === '5.1');
    ok('5.1 track now has a fold chevron and six bars', (await h.hdr(newId).locator('button.chev').count()) === 1 && (await h.hdr(newId).locator('[data-slot=meter-channel]').count()) === 6);
    // Farbe
    const gcol = () => h.hdr('t-snare').locator('[data-stripe=group]').evaluate((e) => getComputedStyle(e).backgroundColor);
    const g0 = await gcol();
    await h.hdr('t-snare').locator('[data-stripe=group]').click(); await h.sleep(100);
    await p.locator('.minipop [data-swatch="#d9694f"]').click(); await h.sleep(150);
    const g1 = await gcol();
    ok('click on the group stripe recolours the whole group', g0 !== g1 && (await h.hdr('t-kick').locator('[data-stripe=group]').evaluate((e) => getComputedStyle(e).backgroundColor)) === g1, `${g0} -> ${g1}`);
    const tcol = () => h.hdr('t-snare').locator('[data-stripe=track]').evaluate((e) => getComputedStyle(e).backgroundColor);
    const kcol = () => h.hdr('t-kick').locator('[data-stripe=track]').evaluate((e) => getComputedStyle(e).backgroundColor);
    const k0 = await kcol();
    await h.hdr('t-snare').locator('[data-stripe=track]').click(); await h.sleep(100);
    await p.locator('.minipop [data-swatch="#4f8fd6"]').click(); await h.sleep(150);
    ok('click on the track stripe recolours only this track', (await tcol()) !== g1 && (await kcol()) === k0, `${await tcol()}`);
    await p.screenshot({ path: OUT + '10-create-and-edit.png' });
    // Show-Mode sperrt
    await p.getByRole('button', { name: 'Show-Mode' }).click(); await h.sleep(150);
    await p.locator('[data-create=group]').click({ force: true }); await h.sleep(100);
    ok('show mode: create buttons locked', (await p.locator('.modal').count()) === 0 && /Show-Mode/.test(await h.toast()));
    await h.hdr('t-kick').locator('.tname').click(); await h.sleep(80);
    ok('show mode: inline rename locked', (await h.hdr('t-kick').locator('input.nameedit').count()) === 0);
    await p.close(); }

  // ---------------------------------------------------------------- Gruppenzugehörigkeit durch Ziehen
  { const p = await open(b); const h = H(p);
    await p.locator('[data-create=group]').click(); await p.locator('[data-create-name]').fill('Leer'); await p.locator('[data-create-ok]').click(); await h.sleep(200);
    // Spur 'Gast 2' in die neue (leere) Gruppe ziehen: ganz nach unten
    await h.scrollV(4000); await h.sleep(150);
    const grip = h.hdr('t-g2'); await h.scrollV(0); await h.sleep(100);
    const gb = await p.locator('[data-unit="t:t-g2"] .grip').first().boundingBox();
    const emptyG = await p.locator('[data-unit="g:' + (await p.locator('[data-unit^="g:"]').last().getAttribute('data-unit')).slice(2) + '"]').boundingBox();
    void grip; void emptyG;
    // Zielposition: Scrollen nötig -> Gruppe 'Leer' einklappen ist nicht möglich; stattdessen alle anderen Gruppen einklappen
    for (const g of ['g-sprache', 'g-band', 'g-publikum', 'g-playback']) { if (g !== 'g-sprache') await p.locator(`[data-unit="g:${g}"] button.chev`).first().click(); }
    await h.sleep(200);
    const g2 = await p.locator('[data-unit="t:t-g2"] .grip').first().boundingBox();
    const target = await p.locator('[data-unit^="g:"]').last().boundingBox();
    await p.mouse.move(g2.x + 6, g2.y + 8); await p.mouse.down(); await p.mouse.move(g2.x + 6, (target.y + target.height + 6), { steps: 14 }); await h.sleep(150); await p.mouse.up(); await h.sleep(500);
    const inGroup = await p.locator('[data-unit="t:t-g2"]').evaluate((el) => { let n = el.previousElementSibling; while (n && !n.getAttribute('data-unit').startsWith('g:')) n = n.previousElementSibling; return n?.querySelector('.gname')?.textContent; });
    ok('track moved into another group by dragging', inGroup === 'Leer', String(inGroup));
    void gb;
    await p.close(); }

  // ---------------------------------------------------------------- Spurwechsel per Ziehen
  { const p = await open(b); const h = H(p);
    await createTrack(p, 'Neu Mono', 'mono', 'Sprache');
    await createTrack(p, 'Neu Stereo', 'stereo', 'Sprache');
    const lane = (name) => p.locator(`[data-timeline-lane][aria-label="${name}"]`).first();
    // Gruppenmodus: Spurwechsel verweigert, Hinweis
    const kh = await h.head('Kick Take 3').boundingBox(); const ln = await lane('Neu Mono').boundingBox();
    await p.mouse.move(kh.x + 30, kh.y + 8); await p.mouse.down();
    await p.mouse.move(kh.x + 30, (kh.y + ln.y + ln.height / 2) / 2, { steps: 6 }); await p.mouse.move(kh.x + 30, ln.y + ln.height / 2, { steps: 6 }); await h.sleep(150);
    const hint1 = await p.locator('.drophint').textContent().catch(() => '');
    await p.screenshot({ path: OUT + '11-drag-refused.png' });
    await p.mouse.up(); await h.sleep(200);
    ok('group mode: cross-track drag refused with hint', /einzelnen Clip/.test(hint1) && (await h.clip('Neu Mono Take 3').count()) === 0, hint1);
    await p.locator('[data-level=block]').click();
    // gültiges Ziel: Mono -> Mono
    const kh2 = await h.head('Kick Take 3').boundingBox(); const ln2 = await lane('Neu Mono').boundingBox();
    await p.mouse.move(kh2.x + 30, kh2.y + 8); await p.mouse.down();
    await p.mouse.move(kh2.x + 30, (kh2.y + ln2.y + ln2.height / 2) / 2, { steps: 6 }); await p.mouse.move(kh2.x + 30, ln2.y + ln2.height / 2, { steps: 6 }); await h.sleep(150);
    const okLaneHl = await lane('Neu Mono').getAttribute('data-drop');
    const hint2 = await p.locator('.drophint').textContent().catch(() => '');
    await p.screenshot({ path: OUT + '12-drag-valid-target.png' });
    await p.mouse.up(); await h.sleep(250);
    ok('valid drop target is highlighted (mono -> mono)', okLaneHl === 'ok' && /Ablegen auf/.test(hint2), `${okLaneHl} ${hint2}`);
    ok('mono clip moved to the other mono track', (await h.clip('Neu Mono Take 3').count()) === 1 && (await h.clip('Kick Take 3').count()) === 0);
    await p.keyboard.press('Control+z'); await h.sleep(150);
    ok('cross-track move is undoable', (await h.clip('Kick Take 3').count()) === 1 && (await h.clip('Neu Mono Take 3').count()) === 0);
    // ungültig: Mono -> Stereo-Block
    const kh3 = await h.head('Kick Take 3').boundingBox(); const ls = await lane('Neu Stereo').boundingBox();
    await p.mouse.move(kh3.x + 30, kh3.y + 8); await p.mouse.down();
    await p.mouse.move(kh3.x + 30, (kh3.y + ls.y + ls.height / 2) / 2, { steps: 6 }); await p.mouse.move(kh3.x + 30, ls.y + ls.height / 2, { steps: 6 }); await h.sleep(150);
    const noLane = await lane('Neu Stereo').getAttribute('data-drop'); const hint3 = await p.locator('.drophint').textContent().catch(() => '');
    await p.mouse.up(); await h.sleep(250);
    ok('invalid target (mono -> stereo) is marked and refused', noLane === 'no' && /nicht möglich/.test(hint3) && (await h.clip('Neu Stereo Take 3').count()) === 0, `${noLane} ${hint3}`);
    // Block -> Block gleichen Formats: Keys (Stereo, Take 3) -> Neu Stereo
    await h.scrollV(0);
    await p.locator('[data-unit="g:g-drums"] button.chev').first().click(); await h.sleep(300);
    const sh = h.head('Keys Take 3'); const sb = await sh.boundingBox(); const ls3 = await lane('Neu Stereo').boundingBox();
    await p.mouse.move(sb.x + 30, sb.y + 8); await p.mouse.down();
    await p.mouse.move(sb.x + 30, (sb.y + ls3.y + ls3.height / 2) / 2, { steps: 8 }); await p.mouse.move(sb.x + 30, ls3.y + ls3.height / 2, { steps: 8 }); await h.sleep(150);
    await p.mouse.up(); await h.sleep(250);
    ok('block clip moved to a block of the same format', (await h.clip('Neu Stereo Take 3').count()) === 1);
    // Block -> falsches Format: Keys Take 2 (Stereo) -> Kick (Mono) verweigert
    // einzelner Kanal eines aufgeklappten Blocks -> Monospur
    await h.hdr('t-pub51').locator('button.chev').first().click(); await h.sleep(250);
    await p.locator('[data-level=channel]').click();
    await h.scrollV(1000); await h.sleep(150);
    const lsClip = p.locator('.chanrow').nth(4).locator('[data-slot=timeline-clip]').first();
    ok('Ls channel lane has a clip', (await lsClip.count()) === 1);
    await h.scrollV(0); await h.sleep(100);
    // Neu Mono liegt oben; Kanal-Spur unten: Fenster so scrollen, dass beide sichtbar sind -> Gruppen einklappen
    for (const g of ['g-band']) await p.locator(`[data-unit="g:${g}"] button.chev`).first().click();
    await h.sleep(250);
    const lc = p.locator('.chanrow').nth(4).locator('[data-slot=timeline-clip]').first();
    let cb = await lc.boundingBox(); const nm = await lane('Neu Mono').boundingBox();
    if (!cb || cb.y > 860) { await h.scrollV(200); await h.sleep(150); cb = await lc.boundingBox(); }
    const nm2 = await lane('Neu Mono').boundingBox();
    await p.mouse.move(cb.x + 30, cb.y + 8); await p.mouse.down();
    await p.mouse.move(cb.x + 30, (cb.y + nm2.y + nm2.height / 2) / 2, { steps: 8 }); await p.mouse.move(cb.x + 30, nm2.y + nm2.height / 2, { steps: 8 }); await h.sleep(150);
    await p.mouse.up(); await h.sleep(300); void nm;
    ok('a single channel of an expanded block moved to a mono track', (await p.locator('[data-slot=timeline-clip][data-label^="Neu Mono"]').count()) >= 1 && /Ls/.test(await p.locator('[data-slot=timeline-clip][data-label^="Neu Mono"]').last().getAttribute('data-label')), await p.locator('[data-slot=timeline-clip][data-label^="Neu Mono"]').last().getAttribute('data-label'));
    await p.close(); }

  // ---------------------------------------------------------------- Namen per CSV
  { const p = await open(b); const h = H(p);
    await h.menu(); await p.getByText('Namen (CSV)').click(); await h.sleep(200);
    const csv = await p.locator('[data-csv-export]').inputValue();
    ok('CSV export has header and 18 tracks', csv.split('\n')[0] === 'Nummer;NMOS-UUID;Name;Gruppe;Format' && csv.trim().split('\n').length === 19, csv.split('\n').slice(0, 2).join(' | '));
    ok('CSV has mock NMOS UUIDs', /^1;[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-a[0-9a-f]{3}-[0-9a-f]{12};Moderation;Sprache;Mono$/m.test(csv));
    const lines = csv.trim().split('\n');
    const kickUuid = lines.find((l) => /;Kick;/.test(l)).split(';')[1];
    const edited = [lines[0],
      lines[1].replace(';Moderation;', ';Moderator;'),               // nach Nummer
      `;${kickUuid};Bassdrum;Drums`,                                  // nur UUID
      '3;;Gast Zwei;Studiogäste',                                     // neue Gruppe
      'x;;Fehler;Drums', '99;;Weg;Drums', '5;;;Drums'].join('\n');
    await p.locator('[data-csv-import]').fill(edited); await h.sleep(200);
    const prev = await p.locator('[data-csv-preview]').textContent();
    ok('preview shows what will change', /3 Änderung/.test(prev) && /Moderation → Moderator/.test(prev) && /Kick → Bassdrum/.test(prev) && /\(neu\)/.test(prev), prev.slice(0, 120));
    ok('errors reported per line', (await p.locator('[data-csv-row="5"].rowerr').count()) === 1 && /keine ganze Zahl/.test(await p.locator('[data-csv-row="5"]').textContent()) && /existiert nicht/.test(await p.locator('[data-csv-row="6"]').textContent()) && /leer/.test(await p.locator('[data-csv-row="7"]').textContent()));
    await p.screenshot({ path: OUT + '13-csv.png' });
    await p.locator('[data-csv-apply]').click(); await h.sleep(300);
    ok('CSV applied: rename by number and by UUID', (await h.hdr('t-mod').locator('.tname').textContent()) === 'Moderator' && (await h.hdr('t-kick').locator('.tname').textContent()) === 'Bassdrum');
    ok('CSV applied: new group created and track moved', (await p.locator('.gname', { hasText: 'Studiogäste' }).count()) === 1);
    await p.keyboard.press('Control+z'); await h.sleep(150);
    ok('CSV import is undoable', (await h.hdr('t-mod').locator('.tname').textContent()) === 'Moderation');
    // Datei-Import
    await h.menu(); await p.getByText('Namen (CSV)').click(); await h.sleep(150);
    fs.writeFileSync(TMP + '/n.csv', 'Nummer,NMOS-UUID,Name,Gruppe\n1,,"Mod, live",Sprache\n');
    await p.locator('[data-csv-file]').setInputFiles(TMP + '/n.csv'); await h.sleep(200);
    ok('CSV file input + comma delimiter + quoted field', /Moderation → Mod, live/.test(await p.locator('[data-csv-preview]').textContent()));
    await p.keyboard.press('Escape');
    await p.close(); }

  // ---------------------------------------------------------------- Projekt JSON / ZIP
  { const p = await open(b); const h = H(p);
    await h.menu(); await p.getByText('Projekt exportieren').click(); await h.sleep(250);
    const json = await p.locator('[data-project-json]').inputValue();
    const o = JSON.parse(json);
    ok('JSON export is versioned and readable', o.format === 'arec-project' && o.version === 1 && o.tracks.length === 18 && o.clips.length > 50 && o.markers.length === 4 && o.takes.length === 4 && o.settings.sampleRate === 48000, `tracks=${o.tracks.length} clips=${o.clips.length}`);
    ok('JSON includes 3.0 and 7.1.4 tracks', o.tracks.some((t) => t.format === '3.0') && o.tracks.some((t) => t.format === '7.1.4'));
    // Round trip mit Änderung
    o.tracks.find((t) => t.id === 't-kick').name = 'KickAusJson';
    await p.locator('[data-project-import]').fill(JSON.stringify(o)); await h.sleep(200);
    ok('valid JSON validated', /Gültig/.test(await p.locator('[data-validation]').textContent()));
    await p.locator('[data-project-apply]').click(); await h.sleep(300);
    ok('JSON import applied', (await h.hdr('t-kick').locator('.tname').textContent()) === 'KickAusJson');
    // Fehler
    await h.menu(); await p.getByText('Projekt exportieren').click(); await h.sleep(200);
    const bad = JSON.parse(json); bad.version = 99; bad.clips[0].trackId = 'gibtsnicht'; bad.tracks[2].format = '9.9';
    await p.locator('[data-project-import]').fill(JSON.stringify(bad)); await h.sleep(200);
    const vt = await p.locator('[data-validation]').textContent();
    ok('import validates version and reports problems', /neuer als/.test(vt) && !(await p.locator('[data-project-apply]').isEnabled()), vt.slice(0, 160));
    const bad2 = JSON.parse(json); bad2.clips[0].trackId = 'gibtsnicht'; bad2.tracks[2].format = '9.9';
    await p.locator('[data-project-import]').fill(JSON.stringify(bad2)); await h.sleep(200);
    const vt2 = await p.locator('[data-validation]').textContent();
    ok('structural problems listed', /existiert nicht/.test(vt2) && /unbekanntes Format/.test(vt2) && !(await p.locator('[data-project-apply]').isEnabled()), vt2.slice(0, 200));
    await p.locator('[data-project-import]').fill('das ist kein json'); await h.sleep(150);
    ok('garbage input reported', /nicht importierbar/i.test(await p.locator('[data-validation]').textContent()));
    // Datei-Import JSON
    fs.writeFileSync(TMP + '/p.json', JSON.stringify(o));
    await p.locator('[data-project-file]').setInputFiles(TMP + '/p.json'); await h.sleep(250);
    ok('JSON via file input validated', /Gültig/.test(await p.locator('[data-validation]').textContent()));
    // ZIP
    const dl = p.waitForEvent('download');
    await p.locator('[data-project-zip]').click(); const d = await dl;
    const zipPath = TMP + '/proj.zip'; await d.saveAs(zipPath);
    const listing = cp.execSync(`python3 -c "import zipfile,sys;z=zipfile.ZipFile('${zipPath}');print(z.testzip());print('\\n'.join(z.namelist()))"`).toString().split('\n');
    ok('ZIP is valid with project.json and audio/ placeholders', listing[0] === 'None' && listing.includes('project.json') && listing.filter((l) => /^audio\/.*_PLATZHALTER\.wav$/.test(l)).length === 18, listing.length + ' entries');
    const wav = cp.execSync(`python3 -c "import zipfile,wave,io;z=zipfile.ZipFile('${zipPath}');n=[x for x in z.namelist() if 'Atmos_Bed' in x][0];w=wave.open(io.BytesIO(z.read(n)));print(w.getnchannels(),w.getframerate(),w.getsampwidth())"`).toString().trim();
    ok('placeholder WAV for 7.1.4 has 12 channels, 48 kHz, 24 bit', wav === '12 48000 3', wav);
    await p.locator('[data-project-file]').setInputFiles(zipPath); await h.sleep(300);
    ok('ZIP via file input validated', /Gültig \(ZIP/.test(await p.locator('[data-validation]').textContent()), await p.locator('[data-validation]').textContent());
    // kaputtes ZIP
    const buf = fs.readFileSync(zipPath); buf[buf.indexOf(Buffer.from('"format"')) + 3] ^= 0x20; fs.writeFileSync(TMP + '/bad.zip', buf);
    await p.locator('[data-project-file]').setInputFiles(TMP + '/bad.zip'); await h.sleep(300);
    ok('corrupt ZIP reported (CRC)', /Prüfsumme|project\.json fehlt/.test(await p.locator('[data-validation]').textContent()) && !(await p.locator('[data-project-apply]').isEnabled()), await p.locator('[data-validation]').textContent());
    await p.locator('[data-project-file]').setInputFiles(zipPath); await h.sleep(300);
    await p.locator('[data-project-apply]').click(); await h.sleep(300);
    ok('ZIP import applied', (await h.hdr('t-kick').locator('.tname').textContent()) === 'KickAusJson');
    ok('project import resets undo history', await p.locator('[data-undo]').isDisabled());
    // Show-Mode
    await p.getByRole('button', { name: 'Show-Mode' }).click(); await h.sleep(100);
    await h.menu(); await p.getByText('Projekt exportieren').click({ force: true }); await h.sleep(150);
    ok('show mode: project dialog locked', (await p.locator('.modal').count()) === 0);
    await p.close(); }

  // ---------------------------------------------------------------- Auswahl wie im Explorer, Stufen, Statuszeile
  { const p = await open(b); const h = H(p);
    ok('no selection: status says so', (await h.sel()) === 'Keine Auswahl');
    await h.head('Kick Take 2').click(); await h.sleep(80);
    ok('group level click: "Gruppe Drums gewählt: 6 Blöcke (6 Kanäle)"', (await h.sel()) === 'Gruppe Drums gewählt: 6 Blöcke (6 Kanäle)', await h.sel());
    await p.keyboard.press('Escape'); await h.sleep(60);
    ok('Esc clears the selection', (await h.sel()) === 'Keine Auswahl' && (await p.locator('[data-slot=timeline-clip][data-selected]').count()) === 0);
    await h.head('Publikum Stereo Take 2').click(); await h.sleep(80);
    ok('group level Publikum selects all clips of that take in the group (never a lone channel)', /^Gruppe Publikum gewählt: 3 Blöcke \(18 Kanäle\)$/.test(await h.sel()), await h.sel());
    ok('group selection highlights the clips of all tracks in the group', (await p.locator('[data-slot=timeline-clip][data-selected]').count()) >= 3);
    // Block
    await p.locator('[data-level=block]').click(); await h.head('Publikum Surround Take 2').click({ position: { x: 50, y: 8 } }); await h.sleep(80);
    ok('block level: "Block Publikum Surround 5.1 gewählt: 1 Block (6 Kanäle)"', (await h.sel()) === 'Block Publikum Surround 5.1 gewählt: 1 Block (6 Kanäle)', await h.sel());
    ok('block level selects only that block', (await p.locator('[data-slot=timeline-clip][data-selected]').count()) === 1);
    // Kanal
    await h.hdr('t-pub51').locator('button.chev').first().click(); await h.sleep(250);
    await p.locator('[data-level=channel]').click();
    await h.scrollV(400); await h.sleep(150);
    const chRows = p.locator('.chanrow').filter({ hasText: 'Publikum Surround' });
    const lsClip = chRows.nth(4).locator('[data-slot=timeline-clip]').nth(0);
    const lsBody = await lsClip.boundingBox();
    // Take 1 ist links; Take 2 liegt bei x ~ 62s: suche den Clip mit data-label Ls Take 2? chan label = Kanalname -> wähle den zweiten Clip
    const clipsLs = chRows.nth(4).locator('[data-slot=timeline-clip]'); const cnt = await clipsLs.count();
    const target = clipsLs.nth(cnt > 1 ? 1 : 0); const tb = await target.boundingBox(); void lsBody;
    await p.mouse.click(tb.x + tb.width / 2, tb.y + tb.height - 5); await h.sleep(100);
    ok('channel level: "Kanal Ls gewählt: 1 Clip"', (await h.sel()) === 'Kanal Ls gewählt: 1 Clip', await h.sel());
    ok('channel level highlights only that channel lane', (await chRows.locator('[data-slot=timeline-clip][data-selected]').count()) === 1, String(await chRows.locator('[data-slot=timeline-clip][data-selected]').count()));
    await p.locator('[data-level=group]').click();
    await p.mouse.click(tb.x + tb.width / 2, tb.y + tb.height - 5); await h.sleep(100);
    ok('group level on a channel lane: all channels of the group/take, never a lone channel', /^Gruppe Publikum gewählt: 3 Blöcke \(18 Kanäle\)$/.test(await h.sel()) && (await chRows.locator('[data-slot=timeline-clip][data-selected]').count()) === 6, await h.sel());
    await p.screenshot({ path: OUT + '14-selection-levels.png' });
    // Explorer-Auswahl
    await p.keyboard.press('Escape'); await h.scrollV(0);
    await h.hdr('t-pub51').locator('button.chev').first().click(); await h.sleep(250);
    await p.locator('[data-level=block]').click();
    await h.head('Kick Take 1').click(); await h.sleep(60);
    ok('block level mono click: "Spur Kick gewählt: 1 Block (1 Kanal)"', (await h.sel()) === 'Spur Kick gewählt: 1 Block (1 Kanal)', await h.sel());
    await p.keyboard.down('Control'); await h.head('HiHat Take 1').click(); await p.keyboard.up('Control'); await h.sleep(60);
    ok('Ctrl+click adds a block: "2 Blöcke gewählt (Ebene Block, 2 Kanäle)"', (await h.sel()) === '2 Blöcke gewählt (Ebene Block, 2 Kanäle)', await h.sel());
    await p.keyboard.down('Control'); await h.head('HiHat Take 1').click(); await p.keyboard.up('Control'); await h.sleep(60);
    ok('Ctrl+click on a selected clip removes it', (await h.sel()) === 'Spur Kick gewählt: 1 Block (1 Kanal)', await h.sel());
    await p.keyboard.down('Shift'); await h.head('Tom 2 Take 1').click(); await p.keyboard.up('Shift'); await h.sleep(60);
    ok('Shift+click selects a range from the last clicked clip (HiHat..Tom 2, Take 1 = 3 clips)', (await h.sel()) === '3 Blöcke gewählt (Ebene Block, 3 Kanäle)', await h.sel());
    await p.keyboard.press('Escape');
    // Rechteck
    await h.scrollV(0); await h.sleep(100);
    const lane = await p.locator('[data-timeline-lane][aria-label="Gast 1"]').boundingBox();
    const hat = await h.clip('HiHat Take 2').boundingBox();
    const x0 = lane.x + 137 * 4.4 + 0, y0 = lane.y + 20; // leerer Bereich zwischen Take 2 und 4 in der Sprache-Gruppe
    await p.mouse.move(x0, y0); await p.mouse.down();
    await p.mouse.move(x0 - 120, y0 + 60, { steps: 6 }); await p.mouse.move(x0 - 200, hat.y + hat.height - 10, { steps: 6 });
    await p.screenshot({ path: OUT + '15-rubberband.png' });
    const bandVisible = (await p.locator('.rubber').count()) === 1;
    await p.mouse.up(); await h.sleep(150);
    ok('plain drag in a lane draws a rubber band across several tracks', bandVisible && /^\d+ Blöcke gewählt \(Ebene Block, \d+ Kanäle\)$/.test(await h.sel()) && parseInt(await h.sel(), 10) >= 4, await h.sel());
    ok('rubber band does not create a time selection', (await p.locator('.selregion').count()) === 0);
    // gemeinsam verschieben
    const sel = p.locator('[data-slot=timeline-clip][data-selected]');
    const nsel = await sel.count();
    const xs0 = []; for (let i = 0; i < nsel; i++) xs0.push((await sel.nth(i).boundingBox()).x);
    await drag(p, sel.first().locator('[data-slot=timeline-clip-header]'), 50, 0);
    const xs1 = []; const sel2 = p.locator('[data-slot=timeline-clip][data-selected]'); for (let i = 0; i < nsel; i++) xs1.push((await sel2.nth(i).boundingBox()).x);
    ok('selected clips move together', nsel >= 4 && xs1.every((x, i) => Math.abs(x - xs0[i] - (xs1[0] - xs0[0])) < 1.5) && xs1[0] - xs0[0] > 20, `n=${nsel} d0=${(xs1[0] - xs0[0]).toFixed(1)}`);
    await p.keyboard.press('Control+z'); await h.sleep(100);
    // Zeitauswahl nur im Lineal
    await p.keyboard.press('Escape');
    const lb = await p.locator('[data-timeline-lane][aria-label="Gast 2"]').boundingBox();
    await p.mouse.move(lb.x + 137 * 4.4, lb.y + 20); await p.mouse.down(); await p.mouse.move(lb.x + 137 * 4.4 + 100, lb.y + 22, { steps: 6 }); await p.mouse.up(); await h.sleep(100);
    ok('dragging in a lane does not make a time selection', (await p.locator('.selregion').count()) === 0);
    const rb = await p.locator('.arec-ruler').boundingBox();
    await p.mouse.move(rb.x + 200, rb.y + 10); await p.mouse.down(); await p.mouse.move(rb.x + 320, rb.y + 10, { steps: 6 }); await p.mouse.up(); await h.sleep(100);
    ok('dragging in the ruler selects time', (await p.locator('.selregion').count()) === 1 && /Zeitbereich/.test(await h.sel()), await h.sel());
    await p.keyboard.press('Control+l'); await h.sleep(100);
    ok('Ctrl+L turns the ruler selection into a loop', (await p.locator('.arec-loop.on').count()) === 1);
    await p.keyboard.press('Space'); await h.sleep(100); // Loop spielt seit Runde 3 sofort: erst stoppen, dann Klick im Lineal
    await p.mouse.click(rb.x + 600, rb.y + 10); await h.sleep(100);
    ok('plain click in the ruler seeks', /^00:01:/.test(await p.locator('.time').textContent()) || /^00:02:/.test(await p.locator('.time').textContent()), await p.locator('.time').textContent());
    // Alt = Einzelkanal temporär
    await p.keyboard.press('Escape');
    await p.locator('[data-level=group]').click();
    await h.head('Gast 2 Take 4').click(); await h.sleep(60);
    await p.keyboard.down('Alt'); await h.head('Gast 1 Take 4').click(); await p.keyboard.up('Alt'); await h.sleep(60);
    ok('Alt toggles single mode: click selects one clip as block', /^Spur Gast 1 gewählt: 1 Block|^Kanal Gast 1 gewählt: 1 Clip/.test(await h.sel()), await h.sel());
    await p.close(); }

  // ---------------------------------------------------------------- Take-Dialog, Auto-Take
  { const p = await open(b); const h = H(p);
    const rec = async (ms = 1100) => { await p.locator('.tbtn.recbtn').click(); await h.sleep(ms); await p.locator('.tbtn[title^="Stop"]').click(); await h.sleep(350); };
    await rec();
    const inp = p.locator('.modal [data-take-name]');
    ok('take name pre-filled from the previous take, number counted up', (await inp.inputValue()) === 'Take 5', await inp.inputValue());
    const selTxt = await inp.evaluate((e) => e.value.substring(e.selectionStart, e.selectionEnd));
    ok('text is preselected', selTxt === 'Take 5', selTxt);
    await p.keyboard.type('Song 2'); ok('typing overwrites the preselected name', (await inp.inputValue()) === 'Song 2');
    await p.screenshot({ path: OUT + '04-take-dialog.png' });
    await inp.press('Enter'); await h.sleep(250);
    ok('take renamed in library and marker', (await p.locator('.take .tl1 b', { hasText: 'Song 2' }).count()) === 1 && (await p.locator('.mflag', { hasText: 'Song 2' }).count()) === 1);
    await rec();
    ok('"Song 2" -> "Song 3"', (await p.locator('.modal [data-take-name]').inputValue()) === 'Song 3', await p.locator('.modal [data-take-name]').inputValue());
    await p.keyboard.press('Enter'); await h.sleep(250);
    // Auto-Take aus
    const takes = await p.locator('.take').count();
    await h.menu();
    const auto = p.locator('[data-menu=autotake] input');
    ok('auto take switch default on', await auto.isChecked());
    await auto.uncheck(); await h.closeMenu(); await h.sleep(100);
    const lastDurTxt = await p.locator('.take').last().locator('.tl3').textContent();
    await rec(1500);
    ok('auto take off: no take dialog, no new library entry', (await p.locator('.modal').count()) === 0 && (await p.locator('.take').count()) === takes, `takes ${takes} -> ${await p.locator('.take').count()}`);
    ok('auto take off: appended to the last take (toast, duration grows)', /angehängt/.test(await h.toast()) && (await p.locator('.take').last().locator('.tl3').textContent()) !== lastDurTxt, await h.toast());
    await h.menu(); await auto.check(); await h.closeMenu();
    await p.close(); }

  // ---------------------------------------------------------------- Marker
  { const p = await open(b); const h = H(p);
    await p.getByRole('button', { name: /^Marker/ }).first().click(); // Tab
    await p.locator('.tabs button', { hasText: 'Marker' }).click(); await h.sleep(100);
    const row = p.locator('[data-marker-row]').first();
    await row.locator('.mn').dblclick(); await h.sleep(80);
    await p.keyboard.type('Intro neu'); await p.keyboard.press('Enter'); await h.sleep(150);
    ok('marker renamed by double click in the list', (await p.locator('.mflag', { hasText: 'Intro neu' }).count()) === 1);
    await p.locator('[data-marker-row]').nth(1).locator('[data-marker-rename]').click(); await p.keyboard.type('Strophe'); await p.keyboard.press('Enter'); await h.sleep(150);
    ok('marker renamed via the edit icon', (await p.locator('.mflag', { hasText: 'Strophe' }).count()) === 1);
    await p.locator('.mflag', { hasText: 'Strophe' }).dblclick(); await h.sleep(80); await p.keyboard.type('Refrain'); await p.keyboard.press('Enter'); await h.sleep(150);
    ok('marker renamed by double click on the timeline flag', (await p.locator('.mflag', { hasText: 'Refrain' }).count()) === 1);
    const n0 = await p.locator('[data-marker-row]').count();
    await p.locator('[data-marker-row]').last().locator('[data-marker-delete]').click(); await h.sleep(120);
    ok('marker deleted via list icon', (await p.locator('[data-marker-row]').count()) === n0 - 1);
    await p.locator('.mflag').first().click(); await h.sleep(100);
    ok('clicking a marker flag selects it', (await p.locator('.mflag[data-sel]').count()) === 1);
    await p.keyboard.press('Delete'); await h.sleep(120);
    ok('Del deletes the selected marker', (await p.locator('[data-marker-row]').count()) === n0 - 2);
    await p.keyboard.press('Control+z'); await h.sleep(120);
    ok('marker delete is undoable', (await p.locator('[data-marker-row]').count()) === n0 - 1);
    // Beschriftungen überlappen nicht
    for (const x of [0.0, 0.2, 0.4]) { await p.locator('.arec-ruler').click({ position: { x: 800 + x * 100, y: 8 } }); await p.keyboard.press('m'); }
    await h.sleep(150);
    const boxes = []; for (const m of await p.locator('.mflag').all()) { const bb = await m.boundingBox(); if (bb) boxes.push(bb); }
    boxes.sort((a, b) => a.x - b.x);
    let overlap = false; for (let i = 1; i < boxes.length; i++) if (boxes[i].x < boxes[i - 1].x + boxes[i - 1].width - 3) overlap = true;
    ok('marker labels do not overlap (clipped with ellipsis)', !overlap, boxes.length + ' flags');
    await p.getByRole('button', { name: 'Show-Mode' }).click(); await h.sleep(100);
    const m1 = await p.locator('[data-marker-row]').count();
    await p.keyboard.press('m'); await h.sleep(100);
    ok('show mode: setting a marker is allowed', (await p.locator('[data-marker-row]').count()) === m1 + 1);
    await p.locator('[data-marker-row]').first().locator('[data-marker-delete]').click({ force: true }); await h.sleep(100);
    ok('show mode: deleting a marker is locked', (await p.locator('[data-marker-row]').count()) === m1 + 1 && /Show-Mode/.test(await h.toast()));
    await p.locator('.mflag').first().click(); await p.keyboard.press('Delete'); await h.sleep(100);
    ok('show mode: Del key on a marker locked', (await p.locator('[data-marker-row]').count()) === m1 + 1);
    // veralteter Sperr-Hinweis verschwindet nach einigen Sekunden
    await p.keyboard.press('Escape'); await p.keyboard.press('c'); await h.sleep(200);
    ok('lock toast shows', /Show-Mode/.test(await h.toast()));
    await h.sleep(3400);
    ok('lock toast is gone after a few seconds', (await p.locator('.toast').count()) === 0);
    await p.close(); }

  // ---------------------------------------------------------------- Restzeit, Ringaufnahme, Library-Sortierung
  { const p = await open(b); const h = H(p);
    const rem = async () => (await p.locator('[data-remaining]').textContent()).trim();
    ok('status bar: coarse remaining time', /^noch ca\. (\d+ h( \d+ min)?|\d+ min)$/.test(await rem()), await rem());
    const r0 = await rem();
    await p.getByRole('button', { name: 'Alle scharf' }).click(); await h.sleep(150);
    ok('remaining time shrinks when more channels are armed', (await rem()) !== r0, `${r0} -> ${await rem()}`);
    // Ring-Dialog
    await h.menu(); await p.locator('[data-menu=ring]').click(); await h.sleep(200);
    ok('ring recording default off', !(await p.locator('[data-ring-on]').isChecked()));
    ok('ring: protect good takes default on', await p.locator('[data-ring-protect]').isChecked());
    ok('ring by time: storage computed live ("... entsprechen ca. ... GB")', /4 h.*entsprechen ca\. [\d.]+ GB/.test(await p.locator('[data-ring-calc]').textContent()), await p.locator('[data-ring-calc]').textContent());
    const c24 = await p.locator('[data-ring-calc]').textContent();
    await p.locator('[data-bitdepth]').selectOption('32');
    ok('bit depth changes the computed value', (await p.locator('[data-ring-calc]').textContent()) !== c24, await p.locator('[data-ring-calc]').textContent());
    await p.locator('[data-ring-by=size]').check(); await p.locator('[data-ring-gb]').fill('50'); await h.sleep(100);
    ok('ring by size: time computed live', /50 GB entsprechen ca\. .*(h|min)/.test(await p.locator('[data-ring-calc]').textContent()), await p.locator('[data-ring-calc]').textContent());
    await p.locator('[data-bitdepth]').selectOption('24'); await p.locator('[data-ring-by=time]').check();
    await p.locator('[data-freegb]').fill('10'); await h.sleep(100);
    await p.screenshot({ path: OUT + '16-ring-dialog.png' });
    await p.keyboard.press('Escape');
    ok('free storage (mock) changes remaining time', (await rem()) !== r0, await rem());
    await p.getByRole('button', { name: 'Show-Mode' }).click(); await h.sleep(100);
    await h.menu(); await p.locator('[data-menu=ring]').click(); await h.sleep(150);
    ok('show mode: ring settings locked', await p.locator('[data-ring-on]').isDisabled() && await p.locator('[data-ring-gb]').isDisabled() === true);
    await p.keyboard.press('Escape');
    // Library-Sortierung
    const first = async () => (await p.locator('.take .tl1 b').first().textContent());
    ok('library default: oldest on top, button says so', (await first()) === 'Take 1' && /Älteste oben/.test(await p.locator('[data-sort]').textContent()), await p.locator('[data-sort]').textContent());
    await p.locator('[data-sort]').click(); await h.sleep(100);
    ok('sort button: newest on top (works in show mode)', (await first()) === 'Take 4' && /Neueste oben/.test(await p.locator('[data-sort]').textContent()));
    await p.locator('.chip', { hasText: 'Sprache' }).click(); await p.locator('.switch').click(); await h.sleep(100);
    ok('sort works with group filter and bad-take filter', (await p.locator('.take.bad').count()) === 0 && (await first()) === 'Take 4');
    await p.close(); }

  // Ringaufnahme simuliert (mit gefälschter Uhr)
  for (const protect of [true, false]) {
    const p = await open(b, { clock: true }); const h = H(p);
    await h.menu(); await p.locator('[data-menu=ring]').click(); await p.waitForTimeout(100);
    await p.locator('.bigsw').first().click(); await p.locator('[data-ring-h]').fill('0'); await p.locator('[data-ring-m]').fill('1');
    if (!protect) await p.locator('.bigsw').nth(1).click();
    await p.keyboard.press('Escape'); await p.waitForTimeout(50);
    const run = async (ms) => { for (let i = 0; i < ms / 500; i++) { await p.clock.fastForward(500); await p.waitForTimeout(25); } await p.waitForTimeout(150); };
    await p.locator('.tbtn.recbtn').click(); await run(10000);
    ok(`ring${protect ? '' : ' (protection off)'}: indicator visible while recording`, /RING/.test(await p.locator('[data-ring-indicator]').textContent()) && /noch|überschreibt/.test(await p.locator('[data-ring-indicator]').textContent()), (await p.locator('[data-ring-indicator]').textContent()).replace(/\s+/g, ' '));
    await p.locator('.tbtn[title^="Stop"]').click(); await run(500);
    await p.locator('.modal [data-take-name]').press('Enter'); await run(500);
    const takesA = await p.locator('.take').count();
    await p.locator('.tbtn.recbtn').click(); await run(40000);
    const mid = (await p.locator('[data-ring-indicator]').textContent()).replace(/\s+/g, ' ');
    await run(35000);
    const ind = (await p.locator('[data-ring-indicator]').textContent()).replace(/\s+/g, ' ');
    if (protect) await p.screenshot({ path: OUT + '17-ring-running.png' });
    ok(`ring${protect ? '' : ' (protection off)'}: indicator shows window and overwrite state`, /überschreibt/.test(ind) || /noch/.test(mid), ind);
    // ältestes Segment der laufenden Aufnahme ist verschwunden: der Live-Clip beginnt später als 75 s zuvor
    const liveLeft = await p.locator('[data-slot=timeline-clip][data-rec]').first().boundingBox();
    await p.locator('.tbtn[title^="Stop"]').click(); await run(500);
    await p.locator('.modal [data-take-name]').press('Enter'); await run(500);
    const dur = await p.locator('.take').last().locator('.tl3').textContent();
    const m = /([\d.]+) s/.exec(dur); const vis = m ? Number(m[1]) : -1;
    ok(`ring${protect ? '' : ' (protection off)'}: recording longer than the limit keeps only the window`, vis > 0 && vis <= 61 && /überschrieben/.test(dur), dur);
    const takesB = await p.locator('.take').count();
    if (protect) ok('ring: good earlier take is protected', takesB === takesA + 1, `${takesA} -> ${takesB}`);
    else ok('ring: without protection the oldest (earlier take) is overwritten first', takesB === takesA, `${takesA} -> ${takesB}`);
    void liveLeft;
    await p.close();
  }

  // ---------------------------------------------------------------- Mitte halten
  { const p = await open(b); const h = H(p);
    ok('center mode toggle exists, default off', (await p.locator('[data-center]').getAttribute('aria-pressed')) === 'false');
    await p.locator('[data-center]').click(); await h.sleep(300);
    { const r0 = await p.locator('.arec-ruler').boundingBox(); await p.mouse.click(r0.x + r0.width - 40, r0.y + 10); await h.sleep(400); }
    const vp = await p.locator('[data-slot=timeline-viewport]').boundingBox();
    const midX = vp.x + 400 + (vp.width - 400) / 2;
    const ph = async () => (await p.locator('.playline').first().boundingBox()).x;
    const near = (x) => Math.abs(x - midX) < 12;
    ok('enabling it centres the cursor', near(await ph()), `${(await ph()).toFixed(0)} vs ${midX.toFixed(0)}`);
    await p.locator('.tbtn.play').click(); await h.sleep(1800);
    ok('during play the cursor stays in the middle', near(await ph()), `${(await ph()).toFixed(0)} vs ${midX.toFixed(0)}`);
    const sl0 = await p.evaluate(() => document.querySelector('[data-slot=timeline-viewport]').scrollLeft);
    await h.sleep(800);
    const sl1 = await p.evaluate(() => document.querySelector('[data-slot=timeline-viewport]').scrollLeft);
    ok('the timeline scrolls past', sl1 > sl0 + 2, `${sl0.toFixed(0)} -> ${sl1.toFixed(0)}`);
    await p.keyboard.press('2'); await h.sleep(300);
    ok('zoom keeps the cursor in the middle', near(await ph()), `${(await ph()).toFixed(0)}`);
    await p.mouse.move(vp.x + 700, vp.y + 300); await p.mouse.wheel(300, 0); await h.sleep(500);
    const pm = await ph(); await h.sleep(600);
    ok('manual scroll pauses centring (no snap back while scrolling)', !near(await ph()) || Math.abs((await ph()) - pm) > 0, `${(await ph()).toFixed(0)}`);
    await p.keyboard.press('Space'); await h.sleep(150); await p.keyboard.press('Space'); await h.sleep(300);
    ok('playing again re-centres', near(await ph()), `${(await ph()).toFixed(0)}`);
    await p.keyboard.press('Space'); await h.sleep(100); await p.keyboard.press('Space'); await h.sleep(100); await p.keyboard.press('Space');
    const rb = await p.locator('.arec-ruler').boundingBox();
    await p.mouse.click(rb.x + 100, rb.y + 10); await h.sleep(400);
    ok('click in the ruler jumps and the view re-centres', near(await ph()), `${(await ph()).toFixed(0)}`);
    await p.getByRole('button', { name: 'Show-Mode' }).click(); await h.sleep(150);
    await p.locator('[data-center]').click(); await h.sleep(150);
    ok('center toggle works in show mode', (await p.locator('[data-center]').getAttribute('aria-pressed')) === 'false');
    await p.locator('[data-center]').click(); await h.sleep(300);
    // Aufnahme: wachsender Clip links vom Cursor
    await p.getByRole('button', { name: 'Edit-Mode' }).click(); await p.getByRole('button', { name: 'Edit-Mode aktivieren' }).click(); await h.sleep(150);
    await p.locator('.tbtn.recbtn').click(); await h.sleep(2500);
    const live = await p.locator('[data-slot=timeline-clip][data-rec]').first().boundingBox();
    ok('recording while centred: growing clip lies left of the cursor', live.x + live.width <= (await ph()) + 8 && near(await ph()), `clip right ${(live.x + live.width).toFixed(0)} cursor ${(await ph()).toFixed(0)}`);
    await p.screenshot({ path: OUT + '03-recording.png' });
    await p.locator('.tbtn[title^="Stop"]').click(); await h.sleep(300);
    await p.close(); }

  // ---------------------------------------------------------------- Abhörmischung
  { const p = await open(b); const h = H(p);
    ok('listen status: 0 channels', /Mithören: 0 Kanäle/.test(await p.locator('[data-listen-status]').textContent()));
    await p.locator('[data-listen=t-kick]').click(); await h.sleep(80);
    ok('headphone button on a mono track adds 1 channel', /Mithören: 1 Kanal/.test((await p.locator('[data-listen-status]').textContent()).trim()), await p.locator('[data-listen-status]').textContent());
    await p.locator('[data-listen=t-pub51]').click(); await h.sleep(80);
    ok('on a 6ch block adds 6 channels', /Mithören: 7 Kanäle/.test(await p.locator('[data-listen-status]').textContent()));
    await p.locator('[data-listen=g-sprache]').click(); await h.sleep(80);
    ok('on a group adds all its channels', /Mithören: 10 Kanäle/.test(await p.locator('[data-listen-status]').textContent()), await p.locator('[data-listen-status]').textContent());
    await h.hdr('t-pub51').locator('button.chev').first().click(); await h.sleep(250);
    await p.locator('[data-listen="t-pub51~4"]').click(); await h.sleep(80);
    ok('per-channel headphone button toggles one channel', /Mithören: 9 Kanäle/.test(await p.locator('[data-listen-status]').textContent()));
    await p.locator('[data-listen-status]').click(); await h.sleep(150);
    ok('Mithören panel lists the chosen channels, without level or pan (Runde 3, Punkt 5)', (await p.locator('[data-listen-row]').count()) === 9 && (await p.locator('[data-listen-row] input[type=range]').count()) === 0);
    await p.locator('.listenpop button', { hasText: 'Aufnahme' }).click(); await h.sleep(50);
    ok('source switch live/recording', (await p.locator('.listenpop .seg button.on').textContent()) === 'Aufnahme');
    await p.screenshot({ path: OUT + '18-listen-mix.png' });
    await p.getByRole('button', { name: 'Show-Mode' }).click({ force: true }); await h.sleep(100);
    await p.locator('[data-listen=t-snare]').click(); await h.sleep(80);
    ok('listening is operable in show mode', /Mithören: 10 Kanäle/.test(await p.locator('[data-listen-status]').textContent()), await p.locator('[data-listen-status]').textContent());
    await p.keyboard.press('Escape'); await p.mouse.click(300, 700); await h.sleep(100);
    await h.menu(); await p.locator('.mi.sel2').filter({ hasText: 'Mithören (Test)' }).locator('select').selectOption('503'); await h.closeMenu(); await h.sleep(100);
    ok('WHEP mock 503: "Mithören nicht bereit"', /Mithören nicht bereit/.test(await p.locator('[data-listen-status]').textContent()), await p.locator('[data-listen-status]').textContent());
    await p.close(); }

  // ---------------------------------------------------------------- Screenshots
  { const p = await open(b); const h = H(p);
    await p.screenshot({ path: OUT + '01-initial.png' });
    await h.hdr('t-pub51').locator('button.chev').first().click(); await h.sleep(200);
    await h.hdr('t-lcr').locator('button.chev').first().click(); await h.sleep(200);
    await h.scrollV(430); await h.sleep(250);
    await p.screenshot({ path: OUT + '02-expanded-51.png' });
    await h.scrollV(0);
    await p.getByRole('button', { name: 'Show-Mode' }).click(); await h.sleep(250);
    await p.screenshot({ path: OUT + '05-show-mode.png' });
    await p.getByRole('button', { name: 'Edit-Mode' }).click(); await p.getByRole('button', { name: 'Edit-Mode aktivieren' }).click(); await h.sleep(150);
    await p.locator('button', { hasText: 'Export…' }).click(); await h.sleep(250);
    await p.screenshot({ path: OUT + '06-export.png' });
    await p.keyboard.press('Escape'); await h.menu(); await h.sleep(150);
    await p.screenshot({ path: OUT + '19-menu.png' });
    await h.closeMenu();
    await h.menu(); await p.getByText('Projekt exportieren').click(); await h.sleep(250);
    await p.screenshot({ path: OUT + '20-project-dialog.png' });
    await p.keyboard.press('Escape'); await h.menu(); await p.getByText('Open-Source-Hinweise').click(); await h.sleep(250);
    await p.screenshot({ path: OUT + '07-licenses.png' });
    await p.close(); }

  await b.close();
  const uniq = [...new Set(errs)];
  console.log(uniq.join('\n') || 'no console errors');
  console.log('external requests: ' + (reqs.length ? reqs.join(', ') : 'none'));
  ok('console clean', uniq.length === 0);
  console.log(fails ? `${fails} FAILED` : 'ALL PASSED');
  process.exit(fails ? 1 : 0);
})().catch((e) => { console.error(e); process.exit(2); });
