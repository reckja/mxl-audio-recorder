// Live-Modus, Export (SPECIFICATION.md 9.4 und 13.2): Dialog gegen die Export-API des Mock-Backends
const { chromium } = require('playwright');
const { startMock } = require('./mock-backend.cjs');
let fails = 0; const errs = [];
const ok = (name, cond, info = '') => { if (!cond) fails++; console.log((cond ? 'PASS ' : 'FAIL ') + name + (info !== '' ? '  ' + info : '')); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (f, ms = 5000) => { const t0 = Date.now(); while (Date.now() - t0 < ms) { if (await f()) return true; await sleep(60); } return false; };
const post = (m, path, body) => fetch(m.url + 'api/v1' + path, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body ?? {}) }).then((r) => r.json());
const toast = async (p) => ((await p.locator('.toast').first().textContent({ timeout: 1500 }).catch(() => '')) || '').trim();
const toastHas = (p, re, ms = 3000) => until(async () => re.test(await toast(p)), ms);
const posts = (m) => m.log.filter((r) => r.method === 'POST' && r.path === '/exports');
const lastBody = (m) => posts(m).pop()?.body;

(async () => {
  const b = await chromium.launch();
  const m = await startMock();
  for (let k = 0; k < 2; k++) await post(m, '/inputs');
  m.connect('in-1', { channels: 2, name: 'Stage' }); m.connect('in-2', { channels: 1, name: 'Talk' });
  const ctx = await b.newContext({ viewport: { width: 1600, height: 900 }, acceptDownloads: true });
  const p = await ctx.newPage();
  p.on('console', (x) => { if (x.type() === 'error' || x.type() === 'warning') errs.push(x.type() + ': ' + x.text()); });
  p.on('pageerror', (e) => errs.push('pageerror: ' + e.message));
  await p.goto(m.url);
  await until(async () => (await p.locator('[data-track-id="in-2"]').count()) === 1);
  const btn = p.locator('[data-export-btn]');
  ok('X1 export button is live (not greyed out)', !/soon/.test(await btn.getAttribute('class')));
  await btn.click();
  ok('X1 dialog opens and reads the project (markers of the backend)', await until(async () => (await p.locator('[data-live-export]').count()) === 1 && (await p.locator('[data-export-marker=a] option').count()) === 2) && m.log.some((r) => r.method === 'GET' && r.path === '/project'));
  ok('X1 "marked range" stays greyed out, no mock controls', /soon/.test(await p.locator('[data-export-range=sel]').evaluate((e) => e.closest('label').className)) && (await p.locator('[data-export-simulation]').count()) === 0);
  ok('X1 defaults: session, 24 bit, TPDF, file per track', (await p.locator('[data-export-scope=all]').isChecked()) && (await p.locator('[data-export-bits]').inputValue()) === '24' && (await p.locator('[data-export-dither]').inputValue()) === 'tpdf' && (await p.locator('[data-export-split]').inputValue()) === 'track');
  await p.locator('[data-export-start]').click();
  ok('X2 start posts the whole session with the defaults', await until(async () => posts(m).length === 1) && JSON.stringify(lastBody(m)) === JSON.stringify({ range: { kind: 'all' }, bitDepth: 24, dither: 'tpdf', split: 'track', container: 'auto', markers: 'none', includeBad: false, applyMuteSolo: true }), JSON.stringify(lastBody(m)));
  const job = () => p.locator('[data-export-job]').first();
  ok('X2 the job shows up and runs, progress grows (from the websocket)', await until(async () => (await job().count()) === 1 && (await job().getAttribute('data-export-state')) === 'running') && await until(async () => { const t = await p.locator('[data-export-progress]').first().textContent(); const n = parseInt(t); return n > 0 && n < 100; }, 3000));
  ok('X2 done: progress 100 %, files listed, download enabled', await until(async () => (await job().getAttribute('data-export-state')) === 'done', 4000) && /100 %/.test(await p.locator('[data-export-progress]').first().textContent()) && (await job().locator('[data-export-file]').count()) === 2);
  const [dl] = await Promise.all([p.waitForEvent('download', { timeout: 5000 }), job().locator('[data-export-download]').click()]);
  const path = await dl.path(); const bytes = require('fs').readFileSync(path);
  ok('X3 download: ZIP from /exports/{id}/download with the server file name', /^export-[0-9a-f]{8}\.zip$/.test(dl.suggestedFilename()) && bytes.slice(0, 2).toString() === 'PK' && m.log.some((r) => r.method === 'GET' && /^\/exports\/[0-9a-f]{32}\/download$/.test(r.path)), dl.suggestedFilename());
  await job().locator('[data-export-delete]').click();
  ok('X4 delete: DELETE, job gone', await until(async () => (await p.locator('[data-export-job]').count()) === 0) && m.log.some((r) => r.method === 'DELETE' && /^\/exports\//.test(r.path)));

  // Optionen und Bereiche
  await p.locator('[data-export-scope=tracks]').check(); await p.locator('[data-export-track=in-1]').check();
  await p.locator('[data-export-dither]').selectOption('none'); await p.locator('[data-export-bits]').selectOption('32'); await p.locator('[data-export-split]').selectOption('channel');
  await p.locator('[data-export-cue]').check(); await p.locator('[data-export-bad]').check(); await p.locator('[data-export-mutesolo]').uncheck();
  await p.locator('[data-export-range=free]').check(); await p.locator('[data-export-free-a]').fill('1'); await p.locator('[data-export-free-b]').fill('5');
  await p.locator('[data-export-start]').click();
  ok('X5 tracks, options and a free range (seconds -> frames, relative to the project start 0)', await until(async () => posts(m).length === 2) && JSON.stringify(lastBody(m)) === JSON.stringify({ tracks: ['in-1'], range: { kind: 'free', a: 48000, b: 240000 }, bitDepth: 32, dither: 'none', split: 'channel', container: 'auto', markers: 'cue', includeBad: true, applyMuteSolo: false }), JSON.stringify(lastBody(m)));
  await p.locator('[data-export-range=markers]').check();
  await p.locator('[data-export-start]').click();
  ok('X5 marker to marker sends the marker ids', await until(async () => posts(m).length === 3) && JSON.stringify(lastBody(m).range) === '{"kind":"markers","from":"m1","to":"m2"}', JSON.stringify(lastBody(m).range));
  await p.locator('[data-export-range=sections]').check();
  await p.locator('[data-export-start]').click();
  ok('X5 sections between markers (the last marker has none)', await until(async () => posts(m).length === 4) && JSON.stringify(lastBody(m).range) === '{"kind":"sections","markers":["m1"]}', JSON.stringify(lastBody(m).range));
  await p.locator('[data-export-scope=group]').check(); await p.locator('[data-export-group]').selectOption('g1');
  await p.locator('[data-export-start]').click();
  ok('X5 a group sends groupId (and no tracks)', await until(async () => posts(m).length === 5) && lastBody(m).groupId === 'g1' && !('tracks' in lastBody(m)));
  // Aufräumen
  await until(async () => m.st.exports.every((j) => j.state === 'done'), 6000);
  for (const j of [...m.st.exports]) await fetch(m.url + 'api/v1/exports/' + j.id, { method: 'DELETE' });
  await until(async () => (await p.locator('[data-export-job]').count()) === 0);

  // Abbrechen
  m.st.exportMs = 20000;
  await p.locator('[data-export-scope=all]').check(); await p.locator('[data-export-range=all]').check();
  await p.locator('[data-export-start]').click();
  await until(async () => (await job().getAttribute('data-export-state')) === 'running');
  await job().locator('[data-export-cancel]').click();
  ok('X6 cancel: POST .../cancel, state cancelled, no download', await until(async () => (await job().getAttribute('data-export-state')) === 'cancelled') && m.log.some((r) => r.method === 'POST' && /\/cancel$/.test(r.path)) && (await job().locator('[data-export-download]').count()) === 0);
  ok('X6 a cancelled job can be deleted', await (async () => { await job().locator('[data-export-delete]').click(); return until(async () => (await p.locator('[data-export-job]').count()) === 0); })());

  // Job von aussen (anderer Client): erscheint über den WebSocket, Fehlerzustand verständlich
  m.st.exportMs = 300; m.st.exportFail = 'source_missing';
  await post(m, '/exports', { range: { kind: 'all' } });
  ok('X7 a job from elsewhere shows up (websocket) and its failure is readable', await until(async () => (await job().getAttribute('data-export-state')) === 'failed') && /Take fehlt|Quelle/.test(await job().innerText()), await job().innerText());
  m.st.exportFail = null;
  await fetch(m.url + 'api/v1/exports/' + m.st.exports[0].id, { method: 'DELETE' });
  await until(async () => (await p.locator('[data-export-job]').count()) === 0);

  // Fehlerfälle
  m.st.exportLimit = 0;
  await p.locator('[data-export-start]').click();
  ok('X8 409 export_queue_full as a readable message', await toastHas(p, /Warteschlange/));
  m.st.exportLimit = 5;
  for (const i of m.st.inputs) i.connection = { state: 'disconnected' };
  m.st.inputs.length = 0; // nichts zu exportieren
  await p.locator('[data-export-start]').click();
  ok('X8 400 nothing_to_export as a readable message', await toastHas(p, /Nichts zu exportieren/));
  // Show-Mode: Anlegen gesperrt, Jobliste bleibt
  await fetch(m.url + 'api/v1/mode', { method: 'PUT', headers: { 'content-type': 'application/json' }, body: '{"mode":"show"}' });
  await until(async () => (await p.locator('.showbanner').count()) === 1);
  ok('X9 show mode: creating is locked (note), the dialog stays open', (await p.locator('[data-export-start]').getAttribute('class')).includes('locked') && (await p.locator('[data-export-show-note]').count()) === 1 && (await p.locator('[data-live-export]').count()) === 1);
  await fetch(m.url + 'api/v1/mode', { method: 'PUT', headers: { 'content-type': 'application/json' }, body: '{"mode":"edit"}' });
  await p.keyboard.press('Escape');

  // Englisch
  const { harvest, WORDS, DEMO } = require('./en-check.cjs');
  await p.locator('.menuwrap .iconbtn').click(); await p.locator('[data-menu=lang]').selectOption('en'); await p.keyboard.press('Escape'); await p.mouse.click(5, 5);
  await post(m, '/inputs'); await p.waitForTimeout(200);
  m.st.exportMs = 400; await post(m, '/exports', { range: { kind: 'all' } });
  await btn.click(); await p.waitForTimeout(800);
  const bad = [];
  for (const it of await harvest(p)) { const txt = DEMO.reduce((a, d) => a.split(d).join(' '), it.slice(3)); if (WORDS.test(txt)) bad.push(it); }
  ok('E1 English: no German words in the export dialog', bad.length === 0, bad.slice(0, 5).join(' | '));
  await ctx.close(); m.close();

  // Token: Download mit Authorization (ein Link kann keinen Header senden)
  const mt = await startMock({ token: 'tok-A1b2C3d4E5f6G7h8' });
  for (let k = 0; k < 1; k++) await fetch(mt.url + 'api/v1/inputs', { method: 'POST', headers: { authorization: 'Bearer tok-A1b2C3d4E5f6G7h8' } });
  const c2 = await b.newContext({ viewport: { width: 1600, height: 900 }, acceptDownloads: true }); const q = await c2.newPage();
  await q.goto(mt.url); await q.locator('[data-token-input]').fill('tok-A1b2C3d4E5f6G7h8'); await q.locator('[data-token-ok]').click();
  await until(async () => (await q.locator('[data-track-id="in-1"]').count()) === 1);
  mt.st.exportMs = 300; await q.locator('[data-export-btn]').click(); await q.locator('[data-export-start]').click();
  await until(async () => (await q.locator('[data-export-job]').first().getAttribute('data-export-state')) === 'done');
  const [d2] = await Promise.all([q.waitForEvent('download', { timeout: 5000 }), q.locator('[data-export-download]').first().click()]);
  ok('X10 with a token the download carries Authorization and keeps the file name', require('fs').readFileSync(await d2.path()).slice(0, 2).toString() === 'PK' && /^export-[0-9a-f]{8}\.zip$/.test(d2.suggestedFilename()) && mt.log.some((r) => /\/download$/.test(r.path) && r.auth === 'Bearer tok-A1b2C3d4E5f6G7h8'));
  await c2.close(); mt.close();

  // Demo: der Export-Dialog bleibt die Simulation
  const md = await startMock(); const c3 = await b.newContext({ viewport: { width: 1600, height: 900 } }); const d = await c3.newPage();
  await d.goto(md.url + '?demo'); await d.waitForTimeout(500); await d.locator('[data-export-btn]').click(); await d.waitForTimeout(300);
  ok('D1 demo: export dialog is still the simulation, no request', (await d.locator('[data-live-export]').count()) === 0 && (await d.locator('[data-export-files]').count()) === 1 && !md.log.some((r) => r.path && r.path !== 'open'));
  await c3.close(); md.close(); await b.close();
  const real = errs.filter((e) => !/status of 40[0149]/.test(e));
  ok('Z0 no unexpected console errors', real.length === 0, real.slice(0, 3).join(' | '));
  console.log(fails ? `${fails} FAILED` : 'ALL PASSED'); process.exit(fails ? 1 : 0);
})().catch((e) => { console.error(e); process.exit(1); });
