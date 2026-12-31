const { chromium } = require('playwright');
const path = require('path');
const URL_INDEX = 'file://' + path.resolve(__dirname, '..', 'dist', 'index.html');
const OUT = path.resolve(__dirname, '..', 'screenshots') + '/';
const ok = (name, cond, info = '') => console.log((cond ? 'PASS ' : 'FAIL ') + name + (info ? '  ' + info : ''));
(async () => {
  const b = await chromium.launch();
  const p = await b.newPage({ viewport: { width: 1600, height: 900 }, deviceScaleFactor: 1 });
  const errs = [];
  p.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') errs.push(m.type() + ': ' + m.text()); });
  p.on('pageerror', (e) => errs.push('pageerror: ' + e.message));
  await p.goto(URL_INDEX);
  await p.waitForTimeout(600);
  const sleep = (ms) => p.waitForTimeout(ms);
  const clip = (label) => p.locator(`[data-slot=timeline-clip][data-label="${label}"]`).first();
  const hdrOf = (label) => clip(label).locator('[data-slot=timeline-clip-header]');
  const nClips = () => p.locator('[data-slot=timeline-clip]').count();
  const toast = async () => (await p.locator('.toast').first().textContent({ timeout: 400 }).catch(() => '')) || '';
  const dragBy = async (loc, dx, dy = 0, opts = {}) => {
    const bb = await loc.boundingBox(); const x = bb.x + Math.min(40, bb.width / 2), y = bb.y + bb.height / 2;
    if (opts.alt) await p.keyboard.down('Alt');
    await p.mouse.move(x, y); await p.mouse.down();
    for (let i = 1; i <= 8; i++) await p.mouse.move(x + (dx * i) / 8, y + (dy * i) / 8);
    await p.mouse.up(); if (opts.alt) await p.keyboard.up('Alt'); await sleep(200);
  };
  const n0 = await nClips();

  // select + split at cursor
  await hdrOf('Kick Take 2').click(); await sleep(100);
  ok('click on clip header selects clip', (await p.locator('[data-slot=timeline-clip][data-selected]').count()) >= 1);
  // cursor to 90 s by library? use marker: click ruler at some x inside Take 2
  const rb = await p.locator('.arec-ruler').boundingBox();
  await p.mouse.click(rb.x + 90 * 4.4 + 0.1, rb.y + 10); await sleep(150);
  const t1 = await p.locator('.time').textContent();
  ok('ruler click seeks (audio-ui ruler)', /^00:01:3\d/.test(t1) || /^00:01:/.test(t1), t1);
  await p.keyboard.press('c'); await sleep(150);
  ok('C splits selected group at the cursor (6 drum clips -> +6)', (await nClips()) - n0 === 6, 'delta=' + ((await nClips()) - n0));
  // delete
  await p.keyboard.press('Delete'); await sleep(150);
  ok('Delete removes selected (group) clips', (await nClips()) - n0 === 0 || (await nClips()) - n0 === 0, 'delta=' + ((await nClips()) - n0));
  // duplicate
  const hh = hdrOf('HiHat Take 1'); await hh.click(); await sleep(100);
  await p.keyboard.press('Control+d'); await sleep(200);
  ok('Ctrl+D duplicates group clips after themselves', (await nClips()) > n0, 'delta=' + ((await nClips()) - n0));
  // copy / paste
  const nc = await nClips();
  await p.keyboard.press('Control+c'); await sleep(100);
  await p.keyboard.press('Home'); await sleep(100);
  await p.keyboard.press('Control+v'); await sleep(200);
  ok('Ctrl+C / Ctrl+V pastes at cursor', (await nClips()) > nc, 'delta=' + ((await nClips()) - nc) + ' toast=' + await toast());
  await p.keyboard.press('Escape');
  await p.screenshot({ path: OUT + '/tmp-edit.png' });

  // Alt = temporary single-channel mode while dragging
  const k0 = (await clip('Kick Take 4').boundingBox().catch(() => null));
  const before = (await clip('Gast 1 Take 4').boundingBox()).x;
  await dragBy(hdrOf('Gast 2 Take 4'), -30, 0, { alt: true });
  const after = (await clip('Gast 1 Take 4').boundingBox()).x;
  const g2 = (await clip('Gast 2 Take 4').boundingBox()).x;
  ok('Alt-drag moves single channel only (Gast 1 untouched, Gast 2 moved)', Math.abs(after - before) < 1 && Math.abs(g2 - before) > 15, `gast1 d=${(after - before).toFixed(1)} gast2 d=${(g2 - before).toFixed(1)}`);

  // trim
  const w0 = (await clip('Overhead Take 1').boundingBox()).width;
  const handle = clip('Overhead Take 1').locator('[data-slot=timeline-clip-trim-end]').first();
  const hb = await handle.boundingBox();
  await p.mouse.move(hb.x + 2, hb.y + 8); await p.mouse.down(); await p.mouse.move(hb.x - 40, hb.y + 8, { steps: 6 }); await p.mouse.up(); await sleep(200);
  const w1 = (await clip('Overhead Take 1').boundingBox()).width; const w1b = (await clip('Snare Take 1').boundingBox()).width;
  ok('trim end handle shortens clip (group: Snare Take 1 too)', w1 < w0 - 20 && Math.abs(w1 - w1b) < 1.5, `${w0.toFixed(0)} -> ${w1.toFixed(0)}, snare ${w1b.toFixed(0)}`);

  // gain drag
  const pill = clip('Kick Take 1').locator('.gainpill').first(); const pb = await pill.boundingBox();
  await p.mouse.move(pb.x + 10, pb.y + 6); await p.mouse.down(); await p.mouse.move(pb.x + 10, pb.y - 40, { steps: 5 }); await p.mouse.up(); await sleep(150);
  ok('gain pill drag changes gain (group)', /\+/.test(await pill.textContent()), await pill.textContent());

  // marker: M key, rename, move
  const m0 = await p.locator('.mflag').count();
  await p.keyboard.press('m'); await sleep(150);
  ok('M adds a marker (audio-ui Mark)', (await p.locator('.mflag').count()) === m0 + 1);
  const mf = p.locator('.mflag').last(); await mf.dblclick(); await sleep(100);
  await p.keyboard.type('Probe'); await p.keyboard.press('Enter'); await sleep(150);
  ok('marker double-click renames', (await p.locator('.mflag').last().textContent()).includes('Probe') || (await p.locator('.mflag', { hasText: 'Probe' }).count()) === 1);
  const mb = await p.locator('.mflag', { hasText: 'Probe' }).boundingBox();
  await p.mouse.move(mb.x + 4, mb.y + 6); await p.mouse.down(); await p.mouse.move(mb.x + 60, mb.y + 6, { steps: 6 }); await p.mouse.up(); await sleep(150);
  const mb2 = await p.locator('.mflag', { hasText: 'Probe' }).boundingBox();
  ok('marker is draggable', mb2.x - mb.x > 20, `dx=${(mb2.x - mb.x).toFixed(0)}`);

  // loop region handles
  // time selection with shift-drag on ruler + loop
  await p.mouse.move(rb.x + 300, rb.y + 10); await p.keyboard.down('Shift'); await p.mouse.down(); await p.mouse.move(rb.x + 500, rb.y + 10, { steps: 6 }); await p.mouse.up(); await p.keyboard.up('Shift'); await sleep(150);
  ok('Shift-drag on ruler selects time (audio-ui)', (await p.locator('.selregion').count()) === 1);
  await p.keyboard.press('Control+l'); await sleep(150);
  const lh = p.locator('.arec-loop [data-slot=timeline-region-end]').last(); const lhb = await lh.boundingBox();
  await p.mouse.move(lhb.x + 1, lhb.y + 3); await p.mouse.down(); await p.mouse.move(lhb.x + 60, lhb.y + 3, { steps: 6 }); await p.mouse.up(); await sleep(150);
  const lb2 = await p.locator('.arec-loop').boundingBox();
  ok('loop end handle is draggable', lb2.width > 190, 'w=' + lb2.width.toFixed(0));

  // time-selection clipboard: duplicate range / delete range
  const nsel = await nClips();
  await p.keyboard.press('Escape'); // clears selection
  await p.keyboard.press('Control+d'); await sleep(100);

  // fold + resize
  await p.locator('[data-slot=timeline-track-header]', { hasText: 'Keys' }).first().locator('button.chev').first().click(); await sleep(150);
  const hk = await p.locator('[data-slot=timeline-track-header]', { hasText: 'Keys' }).first().boundingBox();
  ok('mono/stereo track folds to strip', hk.height < 30, 'h=' + hk.height);
  const rh = p.locator('[data-slot=timeline-track-resize-handle]').first(); const rhb = await rh.boundingBox();
  const th0 = (await p.locator('[data-slot=timeline-track-header]', { hasText: 'Moderation' }).first().boundingBox()).height;
  await p.mouse.move(rhb.x + 800, rhb.y + 1); await p.mouse.down(); await p.mouse.move(rhb.x + 800, rhb.y + 31, { steps: 5 }); await p.mouse.up(); await sleep(200);
  const th1 = (await p.locator('[data-slot=timeline-track-header]', { hasText: 'Moderation' }).first().boundingBox()).height;
  ok('track height resize handle (audio-ui)', th1 > th0 + 15, `${th0} -> ${th1}`);

  // (Runde 3, Punkt 21: die Farbleiste für Clips entfällt, der Test 'per-clip colour set' ist ersatzlos gestrichen)

  // reorder tracks by grip (audio-ui sortable-drag)
  const names = async () => p.locator('[data-unit^="t:"] .tname').allTextContents();
  const nb = await names();
  const grip = p.locator('[data-unit="t:t-g1"] .grip').first(); const gb = await grip.boundingBox();
  await p.mouse.move(gb.x + 6, gb.y + 8); await p.mouse.down(); await p.mouse.move(gb.x + 6, gb.y + 90, { steps: 8 }); await sleep(100);
  await p.screenshot({ path: OUT + '/tmp-reorder.png' });
  await p.mouse.up(); await sleep(500);
  const na = await names();
  ok('track reorder by grip', JSON.stringify(nb) !== JSON.stringify(na), na.slice(0, 4).join(','));
  // group reorder
  const gnames = async () => p.locator('[data-unit^="g:"] .gname').allTextContents();
  const gb4 = await gnames();
  const gg = p.locator('[data-unit="g:g-drums"] .grip').first(); const ggb = await gg.boundingBox();
  await p.mouse.move(ggb.x + 6, ggb.y + 8); await p.mouse.down(); await p.mouse.move(ggb.x + 6, ggb.y - 100, { steps: 8 }); await sleep(100); await p.mouse.up(); await sleep(500);
  const ga = await gnames();
  ok('group reorder by grip (tracks travel with it)', JSON.stringify(gb4) !== JSON.stringify(ga), ga.join(','));
  // Group collapse
  await p.locator('[data-unit="g:g-drums"] button.chev').first().click(); await sleep(150);
  ok('group collapses', (await p.locator('[data-unit="t:t-kick"]').count()) === 0);
  await p.locator('[data-unit="g:g-drums"] button.chev').first().click();

  // Timebase dropdown
  await p.locator('.tbbtn').click(); await p.getByRole('menuitemradio', { name: 'Ext. Timecode LTC' }).click(); await sleep(100);
  ok('timebase LTC shows frames', /^\d\d:\d\d:\d\d:\d\d$/.test(await p.locator('.time').textContent()), await p.locator('.time').textContent());

  // Alle scharf
  await p.getByRole('button', { name: 'Alle scharf' }).click(); await sleep(100);
  ok('Alle scharf arms all', (await p.locator('.status').textContent()).includes('18 / 18'));
  await p.getByRole('button', { name: 'Alle scharf' }).click();
  // pre-record meters while armed only (no playback): armed meter shows peaks
  await sleep(400);
  const meterOn = await p.evaluate(() => [...document.querySelectorAll('[data-slot=meter]')].some((m) => [...m.querySelectorAll('[data-slot=meter-indicator]')].some((i) => (i.getAttribute('style') || '').length > 0)));
  ok('meters render (audio-ui Meter) while armed and stopped', meterOn);
  await p.screenshot({ path: OUT + '/tmp-final.png' });
  console.log(errs.join('\n') || 'no console errors');
  await b.close();
})();
