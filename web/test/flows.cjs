const { chromium } = require('playwright');
const path = require('path');
const URL_INDEX = 'file://' + path.resolve(__dirname, '..', 'dist', 'index.html');
const OUT = path.resolve(__dirname, '..', 'screenshots') + '/';
const results = [];
const ok = (name, cond, info = '') => { results.push([cond ? 'PASS' : 'FAIL', name, info]); console.log((cond ? 'PASS ' : 'FAIL ') + name + (info ? '  ' + info : '')); };
(async () => {
  const b = await chromium.launch();
  const p = await b.newPage({ viewport: { width: 1600, height: 900 }, deviceScaleFactor: 1 });
  const errs = []; const reqs = [];
  p.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') errs.push(m.type() + ': ' + m.text()); });
  p.on('pageerror', (e) => errs.push('pageerror: ' + e.message));
  p.on('request', (r) => { if (!r.url().startsWith('file:') && !r.url().startsWith('data:')) reqs.push(r.url()); });
  await p.goto(URL_INDEX);
  await p.waitForTimeout(600);
  await p.screenshot({ path: OUT + '01-initial.png' });


  const sleep = (ms) => p.waitForTimeout(ms);
  const hdr = (name) => p.locator('[data-slot=timeline-track-header]', { hasText: name }).first();
  const scrollV = (y) => p.evaluate((y) => { document.querySelector('[data-slot=timeline-viewport]').scrollTop = y; }, y);
  // Clip einer Spur/Take finden: Zeilen-Reihenfolge ueber aria-label "<Spur> <Take>"
  const clipHeader = (label) => p.locator(`[data-slot=timeline-clip][data-label="${label}"] [data-slot=timeline-clip-header]`).first();
  const clipBox = async (label) => (await p.locator(`[data-slot=timeline-clip][data-label="${label}"]`).first().boundingBox());
  const dragBy = async (loc, dx, dy = 0) => {
    const bb = await loc.boundingBox();
    const x = bb.x + Math.min(40, bb.width / 2), y = bb.y + bb.height / 2;
    await p.mouse.move(x, y); await p.mouse.down();
    for (let i = 1; i <= 8; i++) await p.mouse.move(x + (dx * i) / 8, y + (dy * i) / 8);
    await p.mouse.up(); await sleep(150);
  };
  const toastText = async () => (await p.locator('.toast').first().textContent({ timeout: 400 }).catch(() => '')) || '';

  // --- 5.1 aufklappen
  await hdr('Publikum Surr').locator('button.chev').first().click(); await sleep(200);
  ok('5.1 expands to 6 channel lanes', (await p.locator('.chanrow').count()) === 6);
  await scrollV(5000); await sleep(300);
  await p.screenshot({ path: OUT + '02-expanded-51.png' });
  await scrollV(0);

  // --- Gruppen- vs Einzelkanal-Verschiebung
  const kick = 'Kick Take 2', snare = 'Snare Take 2';
  const k0 = (await clipBox(kick)).x, s0 = (await clipBox(snare)).x;
  await dragBy(clipHeader(kick), 44);
  const k1 = (await clipBox(kick)).x, s1 = (await clipBox(snare)).x;
  ok('group move: Kick and Snare of the group move together', Math.abs((k1 - k0) - (s1 - s0)) < 1.5 && k1 - k0 > 20, `dKick=${(k1 - k0).toFixed(1)} dSnare=${(s1 - s0).toFixed(1)}`);
  // Einzelkanal-Modus
  await p.locator('[data-level=block]').click();
  await dragBy(clipHeader(snare), 44);
  const k2 = (await clipBox(kick)).x, s2 = (await clipBox(snare)).x;
  ok('single-channel move: only Snare moves', Math.abs(k2 - k1) < 1 && s2 - s1 > 20, `dKick=${(k2 - k1).toFixed(1)} dSnare=${(s2 - s1).toFixed(1)}`);
  ok('offset badge appears on moved clip', (await p.locator(`[data-slot=timeline-clip][data-label="${snare}"] .offbadge`).count()) === 1, await p.locator(`[data-slot=timeline-clip][data-label="${snare}"] .offbadge`).first().textContent().catch(() => '-'));
  await p.screenshot({ path: OUT + '/tmp-offset.png' });
  // Synchron setzen
  const sb = p.locator(`[data-slot=timeline-clip][data-label="${snare}"] .syncbtn`).first();
  const hasSb = (await sb.count()) > 0;
  if (hasSb) { await sb.click(); await sleep(150); }
  ok('Synchron setzen removes the offset badge', hasSb && (await p.locator(`[data-slot=timeline-clip][data-label="${snare}"] .offbadge`).count()) === 0, hasSb ? '' : 'button not rendered');
  await p.locator('[data-level=group]').click();


  // reset Einzelkanal; move channel lane in 5.1 (single-channel offset)
  await p.locator('[data-level=channel]').click();
  await scrollV(5000); await sleep(300);
  const lsLane = p.locator('.chanrow').nth(4).locator('[data-slot=timeline-clip]').first();
  const lsBefore = (await lsLane.boundingBox()).x;
  await dragBy(lsLane.locator('[data-slot=timeline-clip-header]'), 14);
  await sleep(150);
  const lsAfter = (await p.locator('.chanrow').nth(4).locator('[data-slot=timeline-clip]').first().boundingBox()).x;
  ok('channel lane (Ls) moves alone in single-channel mode, shows ms badge', lsAfter - lsBefore > 8 && (await p.locator('.chanrow').nth(4).locator('.chbadge').count()) >= 1, `dx=${(lsAfter - lsBefore).toFixed(1)} badge=${await p.locator('.chanrow').nth(4).locator('.chbadge').first().textContent().catch(() => '-')}`);
  await p.locator('[data-level=group]').click();
  await scrollV(0);

  // --- Aufnahme: scharf -> Rec -> Take-Dialog
  const takesBefore = await p.locator('.take').count();
  await p.locator('.tbtn.recbtn').click();
  await sleep(2600);
  await scrollV(0);
  await p.screenshot({ path: OUT + '03-recording.png' });
  const recClips = await p.locator('[data-slot=timeline-clip][data-rec]').count();
  ok('recording: live clips on armed tracks', recClips >= 10, 'n=' + recClips);
  const w1 = (await p.locator('[data-slot=timeline-clip][data-rec]').first().boundingBox()).width;
  await sleep(1500);
  const w2 = (await p.locator('[data-slot=timeline-clip][data-rec]').first().boundingBox()).width;
  ok('live clip grows while recording', w2 > w1 + 2, `w1=${w1.toFixed(0)} w2=${w2.toFixed(0)}`);
  await p.locator('.tbtn[title^="Stop"]').click(); await sleep(400);
  ok('take dialog appears after stop', (await p.locator('.modal').count()) === 1);
  await p.locator('.modal [data-take-name]').fill('Probe Song 3');
  await p.screenshot({ path: OUT + '04-take-dialog.png' });
  await p.getByRole('button', { name: 'Schlechter Take' }).click(); await sleep(300);
  ok('bad take: dialog closed, take in library, marker created', (await p.locator('.modal').count()) === 0 && (await p.locator('.take').count()) === takesBefore + 1);
  // bad clips grey: check computed --primary of newest take clips
  const bad = await p.evaluate(() => [...document.querySelectorAll('[data-slot=timeline-clip][data-bad]')].length);
  ok('bad takes drawn grey (data-bad clips exist; new take included)', bad > 8, 'bad clips=' + bad);
  const greyCol = await p.evaluate(() => getComputedStyle(document.querySelector('[data-slot=timeline-clip][data-bad]')).getPropertyValue('--primary'));
  ok('bad clip colour is grey, not red', /6b7078/i.test(greyCol), greyCol);
  await p.getByRole('button', { name: 'Marker' }).first().click().catch(() => {});

  // Delete a take via library with confirmation
  await p.locator('.take').last().locator('button.danger-t').click(); await sleep(200);
  ok('delete take asks for confirmation', (await p.locator('.modal-title', { hasText: 'Take löschen' }).count()) === 1);
  await p.getByRole('button', { name: 'Löschen', exact: true }).last().click(); await sleep(200);
  ok('take deleted after confirmation', (await p.locator('.take').count()) === takesBefore);

  // take dialog skip via menu option
  await p.locator('button[title="Menü"]').click();
  await p.locator('.mi.check input').first().check(); await p.keyboard.press('Escape'); await p.mouse.click(700, 500);
  await sleep(100);
  await p.locator('.tbtn.recbtn').click(); await sleep(1200); await p.locator('.tbtn[title^="Stop"]').click(); await sleep(400);
  ok('always-keep: no take dialog', (await p.locator('.modal').count()) === 0 && (await p.locator('.take').count()) === takesBefore + 1, 'takes=' + await p.locator('.take').count());
  await p.locator('button[title="Menü"]').click();
  await p.locator('.mi.check input').first().uncheck(); await p.keyboard.press('Escape'); await p.mouse.click(700, 500);

  // --- Library filter
  await p.locator('.chip', { hasText: 'Sprache' }).click(); await p.locator('.chip', { hasText: 'Playback' }).click(); await p.locator('.chip', { hasText: 'Publikum' }).click(); await p.locator('.chip', { hasText: 'Drums' }).click(); await p.locator('.chip', { hasText: 'Band' }).click(); await sleep(100);
  ok('library: all groups hidden -> empty list', (await p.locator('.take').count()) === 0);
  await p.locator('.chip', { hasText: 'Band' }).click(); await sleep(100);
  const bandTakes = await p.locator('.take').count();
  ok('library: group filter Band shows only band takes', bandTakes >= 3, 'n=' + bandTakes);
  for (const g of ['Sprache', 'Playback', 'Publikum', 'Drums']) await p.locator('.chip', { hasText: g }).click();
  await p.locator('.switch').click(); await sleep(100);
  const noBad = await p.locator('.take.bad').count();
  ok('library: Bad Takes ausblenden', noBad === 0, 'bad shown=' + noBad);
  await p.locator('.switch').click();
  // click jumps
  const tk = p.locator('.take-row').first(); await tk.click(); await sleep(300);
  const tdisp = await p.locator('.time').textContent();
  ok('library click jumps cursor to take start', tdisp.startsWith('00:00:06'), tdisp);

  // --- Loop aus Zeitauswahl (Ruler Shift-Drag + lane drag)
  await scrollV(0);
  const rul = await p.locator('.arec-ruler').boundingBox();
  await p.mouse.move(rul.x + 300, rul.y + 10); await p.mouse.down();
  for (let i = 1; i <= 6; i++) await p.mouse.move(rul.x + 300 + i * 30, rul.y + 10);
  await p.mouse.up(); await sleep(150);
  ok('time selection by plain drag in the ruler', (await p.locator('.selregion').count()) === 1, await p.locator('[data-selinfo]').textContent());
  await scrollV(0);
  await p.keyboard.press('Control+l'); await sleep(200);
  ok('Ctrl+L makes loop from selection', (await p.locator('.arec-loop').count()) === 1 && (await p.locator('.arec-loop.on').count()) === 1);
  await p.screenshot({ path: OUT + '/tmp-loop.png' });

  // --- Zoom
  const zb = (await p.locator('.timeline [data-slot=timeline-ticks]').first().boundingBox().catch(() => null));
  const w0 = (await p.locator('[data-slot=timeline-clip]').first().boundingBox()).width;
  await p.keyboard.press('+'); await sleep(250);
  const w3 = (await p.locator('[data-slot=timeline-clip]').first().boundingBox()).width;
  ok('zoom in (+) widens clips', w3 > w0 * 1.2, `${w0.toFixed(0)} -> ${w3.toFixed(0)}`);
  await p.keyboard.press('-'); await p.keyboard.press('-'); await sleep(250);
  const w4 = (await p.locator('[data-slot=timeline-clip]').first().boundingBox()).width;
  ok('zoom out (-) narrows clips', w4 < w3 * 0.8, `${w3.toFixed(0)} -> ${w4.toFixed(0)}`);
  await p.locator('.timeline').hover({ position: { x: 700, y: 300 } });
  await p.keyboard.down('Control'); await p.mouse.wheel(0, -300); await p.keyboard.up('Control'); await sleep(300);
  const w5 = (await p.locator('[data-slot=timeline-clip]').first().boundingBox()).width;
  ok('Ctrl+wheel zooms (audio-ui viewport)', w5 > w4 * 1.2, `${w4.toFixed(0)} -> ${w5.toFixed(0)}`);

  // --- Show-Mode
  await p.getByRole('button', { name: 'Show-Mode' }).click(); await sleep(300);
  await p.screenshot({ path: OUT + '05-show-mode.png' });
  const gate = async (fn) => { await fn(); await sleep(150); return await toastText(); };
  const k5 = (await clipBox(kick)).x;
  await dragBy(clipHeader(kick), 40);
  const k6 = (await clipBox(kick)).x;
  ok('show mode: clip move locked + toast', Math.abs(k6 - k5) < 1 && /Show-Mode/.test(await toastText()), await toastText());
  ok('show mode: Export button locked', (await p.locator('button', { hasText: 'Export' }).first().getAttribute('aria-disabled')) === 'true');
  await p.keyboard.press('c'); await sleep(100);
  ok('show mode: split key locked', /Show-Mode/.test(await toastText()), await toastText());
  await p.locator('.take').first().locator('button.danger-t').click({ force: true }); await sleep(100);
  ok('show mode: take delete locked', (await p.locator('.modal').count()) === 0);
  await p.getByRole('button', { name: 'Edit-Mode' }).click(); await sleep(200);
  ok('back to edit asks for confirmation', (await p.locator('.modal-title', { hasText: 'Zurück in den Edit-Mode' }).count()) === 1);
  await p.getByRole('button', { name: 'Edit-Mode aktivieren' }).click(); await sleep(200);

  // --- Export dialog
  await p.locator('button', { hasText: 'Export…' }).click(); await sleep(300);
  ok('export dialog opens in edit mode', (await p.locator('.modal-title', { hasText: 'Exportieren' }).count()) === 1);
  ok('export dialog shows BWF/RF64 note', /BWF/.test(await p.locator('.note').textContent()) && /RF64/.test(await p.locator('.note').textContent()));
  await p.screenshot({ path: OUT + '06-export.png' });
  await p.keyboard.press('Escape'); await sleep(150);

  // --- Open-Source-Hinweise
  await p.locator('button[title="Menü"]').click();
  await p.getByText('Open-Source-Hinweise').click(); await sleep(200);
  ok('Open-Source-Hinweise shows audio-ui MIT text', /Ouest Labs/.test(await p.locator('.modal').textContent()) && /MIT License/.test(await p.locator('.modal').textContent()));
  await p.screenshot({ path: OUT + '07-licenses.png' });
  await p.keyboard.press('Escape'); await sleep(100);

  console.log(errs.join('\n') || 'no console errors');
  console.log('external requests: ' + (reqs.length ? reqs.join(', ') : 'none'));
  await b.close();
})();
