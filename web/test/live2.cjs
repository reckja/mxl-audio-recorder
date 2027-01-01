// Live-Modus, zweiter Teil (SPECIFICATION.md 13.2): Token, Ringaufnahme, Take "gut", Durchschleifen, Mithören per WebRTC (RTCPeerConnection ersetzt)
const { chromium } = require('playwright');
const { startMock } = require('./mock-backend.cjs');
let fails = 0; const errs = [];
const ok = (name, cond, info = '') => { if (!cond) fails++; console.log((cond ? 'PASS ' : 'FAIL ') + name + (info !== '' ? '  ' + info : '')); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (f, ms = 4000) => { const t0 = Date.now(); while (Date.now() - t0 < ms) { if (await f()) return true; await sleep(60); } return false; };
const TOKEN = 'tok-A1b2C3d4E5f6G7h8';

// Ersatz für RTCPeerConnection: headless Chromium kann kein echtes WHEP gegen das Mock-Backend; der Ablauf (Offer, POST, Answer, Zustand) wird aufgezeichnet
const RTC_STUB = () => {
  window.__rtc = { pcs: [] };
  class FakePC {
    constructor(cfg) { this.cfg = cfg; this.connectionState = 'new'; this.iceGatheringState = 'new'; this.localDescription = null; this.closed = false; this.ls = {}; window.__rtc.pcs.push(this); }
    addTransceiver(kind, init) { this.tr = { kind, direction: init && init.direction }; return {}; }
    async createOffer() { return { type: 'offer', sdp: 'v=0\r\no=fake 1 1 IN IP4 192.0.2.1\r\ns=offer\r\n' }; }
    async setLocalDescription(d) { this.localDescription = d; this.iceGatheringState = 'complete'; this.fire('icegatheringstatechange'); }
    async setRemoteDescription(d) { this.remote = d; this.connectionState = 'connected'; this.fire('connectionstatechange'); }
    addEventListener(t, f) { (this.ls[t] = this.ls[t] || []).push(f); }
    removeEventListener(t, f) { this.ls[t] = (this.ls[t] || []).filter((x) => x !== f); }
    fire(t) { (this.ls[t] || []).forEach((f) => f({})); }
    close() { this.closed = true; this.connectionState = 'closed'; }
  }
  window.RTCPeerConnection = FakePC;
};

async function open(b, url, { rtc = false, ctx } = {}) {
  const c = ctx ?? await b.newContext({ viewport: { width: 1600, height: 900 } });
  if (rtc) await c.addInitScript(RTC_STUB);
  const p = await c.newPage();
  p.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') errs.push(m.type() + ': ' + m.text()); });
  p.on('pageerror', (e) => errs.push('pageerror: ' + e.message));
  p.__ctx = c;
  await p.goto(url); return p;
}
const toast = async (p) => ((await p.locator('.toast').first().textContent({ timeout: 1500 }).catch(() => '')) || '').trim();
const toastHas = (p, re, ms = 3000) => until(async () => re.test(await toast(p)), ms);
const conn = (p) => p.locator('[data-live-conn]').getAttribute('data-live-conn').catch(() => null);
const post = (m, path, body) => fetch(m.url + 'api/v1' + path, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body ?? {}) }).then((r) => r.json());
const menu = async (p) => { await p.locator('.menuwrap .iconbtn').click(); };
const setSw = async (p, sel, v) => { if ((await p.locator(sel).isChecked()) !== v) await p.locator(sel + ' ~ .sw-track').click(); };
const enterToken = async (p, t) => { await p.locator('[data-token-input]').fill(t); await p.locator('[data-token-ok]').click(); };

(async () => {
  const b = await chromium.launch();

  // ------------------------------------------------------------------ 1. Token
  {
    const m = await startMock({ token: TOKEN });
    const p = await open(b, m.url);
    ok('A1 401 on /version is still a backend: live mode, token dialog (password field)', await until(async () => (await p.locator('[data-token-dialog]').count()) === 1) && (await p.locator('[data-token-input]').getAttribute('type')) === 'password');
    ok('A1 nothing but the probe was sent without a token, no WebSocket yet', m.log.every((r) => r.method !== 'WS' && r.auth === null) && m.wsCount() === 0);
    await enterToken(p, 'wrong-token-123456789');
    ok('A2 wrong token: dialog stays and says so', await until(async () => (await p.locator('[data-token-error]').count()) === 1 && (await p.locator('[data-token-dialog]').count()) === 1));
    await enterToken(p, TOKEN);
    ok('A3 right token: dialog closes, live mode connected', await until(async () => (await p.locator('[data-token-dialog]').count()) === 0 && (await conn(p)) === 'connected', 6000));
    ok('A3 REST sends Authorization: Bearer', m.log.some((r) => r.path === '/state' && r.auth === `Bearer ${TOKEN}`));
    const wsUp = m.log.filter((r) => r.method === 'WS' && r.path === 'upgrade').pop();
    ok('A3 WebSocket sub-protocols arec.v1 and arec.token.<token>', !!wsUp && JSON.stringify(wsUp.protocols) === JSON.stringify(['arec.v1', 'arec.token.<redacted>']) && m.wsCount() === 1);
    ok('A3 token only in sessionStorage (not localStorage, not in the URL)', await p.evaluate((t) => sessionStorage.length === 1 && Object.values(sessionStorage).includes(t) && !JSON.stringify(localStorage).includes(t) && !location.href.includes(t), TOKEN));
    ok('A3 token never in the page text or the console', !(await p.evaluate(() => document.body.innerText + document.documentElement.outerHTML)).includes(TOKEN) && !errs.some((e) => e.includes(TOKEN)));
    await p.reload();
    ok('A4 reload in the same tab: no dialog again, connected', await until(async () => (await conn(p)) === 'connected', 6000) && (await p.locator('[data-token-dialog]').count()) === 0);
    // Token beim Backend geändert: WebSocket-Aufbau scheitert (nur eine geschlossene Verbindung) -> erneut fragen
    m.setToken('tok-B-0123456789abcdef'); m.dropClients();
    ok('A5 socket rejected with the old token: dialog again (no REST action needed)', await until(async () => (await p.locator('[data-token-dialog]').count()) === 1, 9000));
    ok('A5 the dialog names the expired token', /abgelehnt|ungültig/.test(await p.locator('[data-token-dialog]').innerText()));
    await enterToken(p, 'tok-B-0123456789abcdef');
    ok('A5 new token: reconnected', await until(async () => (await conn(p)) === 'connected' && m.wsCount() === 1, 9000));
    // Token ändert sich erneut: eine REST-Aktion bekommt 401, fragt, und wird danach einmal wiederholt
    m.setToken('tok-C-0123456789abcdef');
    const n0 = m.log.filter((r) => r.method === 'POST' && r.path === '/inputs').length;
    await p.locator('[data-create=track]').click();
    ok('A6 REST 401: dialog (no toast about a backend error)', await until(async () => (await p.locator('[data-token-dialog]').count()) === 1) && !/Backend-Fehler/.test(await toast(p)));
    await enterToken(p, 'tok-C-0123456789abcdef');
    ok('A6 the refused action is repeated once and succeeds', await until(async () => (await p.locator('[data-track-id="in-1"]').count()) === 1) && m.log.filter((r) => r.method === 'POST' && r.path === '/inputs').length === n0 + 2 && m.st.inputs.length === 1);
    const real = errs.filter((e) => !/status of 40[19]/.test(e) && !/WebSocket connection .* failed/.test(e));
    ok('A0 no unexpected console errors (401 resource messages are expected)', real.length === 0, real.slice(0, 3).join(' | '));
    ok('A0 token never appears in any console message', !errs.some((e) => /tok-[ABC]/.test(e)));
    await p.__ctx.close(); m.close();
    // ohne API_TOKEN nie ein Dialog
    const m0 = await startMock(); const p0 = await open(b, m0.url);
    ok('A7 no token set at the backend: never a dialog', await until(async () => (await conn(p0)) === 'connected') && (await p0.locator('[data-token-dialog]').count()) === 0);
    await p0.__ctx.close(); m0.close();
  }

  // ------------------------------------------------------------------ 2. Ring, Take "gut", Durchschleifen
  const m = await startMock();
  for (let k = 0; k < 2; k++) await post(m, '/inputs');
  m.connect('in-1', { channels: 2, name: 'Stage Mics' }); m.connect('in-2', { channels: 6, name: 'Surround' });
  const p = await open(b, m.url);
  await until(async () => (await p.locator('[data-track-id="in-2"]').count()) === 1);
  const ringBtn = p.locator('[data-menu=ring]');
  await menu(p);
  ok('R1 menu entry "Ringaufnahme" is not greyed out in live', !/soon/.test((await ringBtn.getAttribute('class')) || '') && /aus/.test(await ringBtn.textContent()));
  await ringBtn.click();
  ok('R1 dialog opens with the backend setting (off, 4 h, by time, protect)', (await p.locator('[data-ring-on]').isChecked()) === false && (await p.locator('[data-ring-h]').inputValue()) === '4' && (await p.locator('[data-ring-by=time]').isChecked()) && (await p.locator('[data-ring-protect]').isChecked()));
  ok('R1 no mock fields in live (bit depth, free space)', (await p.locator('[data-bitdepth]').count()) === 0 && (await p.locator('[data-freegb]').count()) === 0);
  await setSw(p, '[data-ring-on]', true);
  ok('R2 switching on puts {on:true} only', await until(async () => m.log.some((r) => r.method === 'PUT' && r.path === '/ring' && JSON.stringify(r.body) === '{"on":true}') && m.st.ring.on));
  await p.locator('[data-ring-by=size]').click();
  await p.locator('[data-ring-gb]').fill('50');
  ok('R2 by size and gb are put, shown again from the answer', await until(async () => m.st.ring.by === 'size' && m.st.ring.gb === 50) && (await p.locator('[data-ring-gb]').inputValue()) === '50');
  await p.locator('[data-ring-by=time]').click(); await p.locator('[data-ring-h]').fill('2');
  ok('R2 time: minutes put (2 h = 120)', await until(async () => m.st.ring.by === 'time' && m.st.ring.minutes === 120));
  await setSw(p, '[data-ring-protect]', false);
  ok('R2 protect put', await until(async () => m.st.ring.protect === false));
  m.setRingStatus({ active: true, segments: 3, segmentFrames: 600 * 48000, windowFrames: 1800 * 48000, windowBytes: 3.4e9, limitFrames: 7200 * 48000, limitBytes: 5.5e10, rateBytesPerSecond: 384000, recordableFrames: 5400 * 48000 });
  ok('R3 status from the backend: window, segments, limit in both units, free-space time', await until(async () => { const t = await p.locator('[data-ring-status]').innerText(); return /30 min/.test(t) && /3 Segmente/.test(t) && /2 h/.test(t) && /55 GB/.test(t) && /1 h 30 min/.test(t); }), (await p.locator('[data-ring-status]').innerText().catch(() => '')).replace(/\s+/g, ' '));
  ok('R3 no limit-exceeded warning yet', (await p.locator('[data-ring-exceeded]').count()) === 0);
  m.setRingStatus({ limitExceeded: true });
  ok('R3 limitExceeded is shown as a warning', await until(async () => (await p.locator('[data-ring-exceeded]').count()) === 1));
  // 409 vom Backend (Aufnahme läuft), während die Oberfläche es noch nicht weiss: Meldung und Einstellung zurück
  m.st.recording = { takeId: 'x', name: 'x', startIndex: 0 };
  await setSw(p, '[data-ring-protect]', true);
  ok('R4 409 recording: readable message, setting stays as the backend has it', await toastHas(p, /Während der Aufnahme gesperrt/) && await until(async () => (await p.locator('[data-ring-protect]').isChecked()) === false));
  m.st.recording = null;
  await p.keyboard.press('Escape');
  await p.locator('[data-ring-on]').count().then(async (n) => { if (n) await p.locator('.modal .btn, .modal button').first().click().catch(() => {}); });
  ok('R5 status bar shows RING while on, with the window', await until(async () => /RING/.test((await p.locator('[data-live-ring]').textContent().catch(() => '')) || '') && /30 min/.test((await p.locator('[data-live-ring]').textContent().catch(() => '')) || '')));
  // Aufnahme: Dialog gesperrt, Ring-Take gekennzeichnet
  await p.locator('[data-track-id="in-1"] .tb.arm').click(); await until(async () => m.st.inputs[0].armed);
  await p.locator('[data-learn="act:record"]').click();
  await until(async () => m.st.recording !== null);
  await menu(p); await p.locator('[data-menu=ring]').click();
  ok('R6 during recording the dialog is display only (locked, note)', (await p.locator('[data-ring-on]').isDisabled()) && (await p.locator('[data-ring-recnote]').count()) === 1 && (await p.locator('[data-ring-status]').count()) === 1);
  await p.keyboard.press('Escape'); await p.waitForTimeout(150);
  if (await p.locator('[data-ring-recnote]').count()) await p.mouse.click(5, 5);
  await sleep(1100); await p.locator('[data-learn="act:record"]').click();
  ok('R7 a ring take is marked in the library', await until(async () => (await p.locator('[data-live-take-ring]').count()) === 1));
  const good = p.locator('[data-live-take-good]').first();
  ok('R8 take is not good by default', (await good.getAttribute('aria-pressed')) === 'false');
  await good.click();
  ok('R8 "good" patches the take and the button shows it', await until(async () => m.log.some((r) => r.method === 'PATCH' && /^\/takes\//.test(r.path) && r.body.good === true) && m.st.takes[0].good === true && (await good.getAttribute('aria-pressed')) === 'true'));
  await good.click();
  ok('R8 toggling back sends good:false', await until(async () => m.st.takes[0].good === false && (await good.getAttribute('aria-pressed')) === 'false'));
  // Show-Mode: Ring-Dialog gesperrt
  await p.locator('.modeseg button').nth(1).click(); await until(async () => m.st.mode === 'show');
  await menu(p); await p.locator('[data-menu=ring]').click();
  ok('R9 show mode: ring dialog locked', (await p.locator('[data-ring-on]').isDisabled()));
  await p.mouse.click(5, 5); await p.keyboard.press('Escape');

  // ---- Durchschleifen (in Show-Mode, der Schalter bleibt bedienbar)
  const thru = p.locator('[data-thru="in-1"]');
  ok('T1 thru button is live (not greyed out), on by default', !/soon/.test(await thru.getAttribute('class')) && (await thru.getAttribute('aria-pressed')) === 'true');
  ok('T1 armed, connected, thru on: output active', await until(async () => (await thru.getAttribute('data-thru-state')) === 'active'), String(await thru.getAttribute('data-thru-state')));
  await thru.click();
  ok('T2 click patches thru:false (works in show mode)', await until(async () => m.log.some((r) => r.method === 'PATCH' && r.path === '/inputs/in-1' && r.body.thru === false) && m.st.inputs[0].thru === false && (await thru.getAttribute('aria-pressed')) === 'false'));
  await thru.click();
  ok('T2 back on', await until(async () => m.st.inputs[0].thru === true && (await thru.getAttribute('aria-pressed')) === 'true'));
  m.setInput('in-1', { thruError: 'no output domain is configured' });
  ok('T3 thruLive.lastError: red state and the text in the tooltip', await until(async () => (await thru.getAttribute('data-thru-state')) === 'err' && /no output domain is configured/.test((await thru.getAttribute('title')) || '')));
  m.setInput('in-1', { thruError: null });
  ok('T3 error gone', await until(async () => (await thru.getAttribute('data-thru-state')) === 'active'));
  await p.locator('.modeseg button').nth(0).click(); await p.locator('.modal .btn.primary').click(); await until(async () => m.st.mode === 'edit');
  await p.close(); await p.__ctx.close(); m.close();

  // ------------------------------------------------------------------ 3. Mithören (WebRTC, WHEP)
  const mm = await startMock();
  mm.st.monitor.keepaliveSeconds = 1.5; // Keepalive etwa jede Sekunde statt alle 9 s
  for (let k = 0; k < 3; k++) await post(mm, '/inputs');
  mm.connect('in-1', { channels: 2, name: 'Stereo' }); mm.connect('in-2', { channels: 6, name: 'Surround' }); mm.connect('in-3', { channels: 5, name: 'Odd 5' });
  const q = await open(b, mm.url, { rtc: true });
  await until(async () => (await q.locator('[data-track-id="in-3"]').count()) === 1);
  const lstat = q.locator('[data-listen-status]');
  const sessions = () => Object.values(mm.st.monitor.sessions);
  const pcs = () => q.evaluate(() => window.__rtc.pcs.map((x) => ({ closed: x.closed, dir: x.tr && x.tr.direction, off: x.localDescription && x.localDescription.sdp, rem: x.remote && x.remote.sdp })));
  ok('M1 headphone buttons are live (not greyed out)', !/soon/.test(await q.locator('[data-listen="in-1"]').getAttribute('class')));
  ok('M1 idle: status says 0 channels, no session', /0 Kanäle/.test(await lstat.textContent()) && sessions().length === 0);
  await q.locator('[data-listen="in-1"]').click();
  ok('M2 selecting a track puts the session with the block (no channel)', await until(async () => sessions().length === 1 && JSON.stringify(sessions()[0].selection.map((x) => [x.input, x.channel])) === '[["in-1",null]]'));
  const sid = sessions()[0]?.session ?? '';
  ok('M2 session id is ui-<8 hex>', /^ui-[0-9a-f]{8}$/.test(sid), sid);
  ok('M2 WHEP offer posted to the whepUrl of the answer, answer applied, receive only', await until(async () => mm.log.some((r) => r.method === 'POST' && r.path === `/whep/stack/audio-recorder/${sid}` && /^v=0/.test(r.body.sdp)) && (await pcs()).length === 1 && /v=0/.test((await pcs())[0].rem || '') && (await pcs())[0].dir === 'recvonly'), JSON.stringify(await pcs()));
  ok('M2 status: playing, "Mithören: 2 Kanäle"', await until(async () => (await lstat.getAttribute('data-listen-state')) === 'playing' && /2 Kanäle/.test(await lstat.textContent())), String(await lstat.getAttribute('data-listen-state')));
  ok('M2 stereo: no downmix tag', (await q.locator('[data-downmix-tag]').count()) === 0);
  await q.locator('[data-listen="in-2"]').click();
  ok('M3 second track: one more entry, the same session and connection (no second WebRTC)', await until(async () => sessions()[0].selection.length === 2 && sessions()[0].puts >= 2) && (await pcs()).length === 1 && mm.log.filter((r) => r.path.startsWith('/whep/')).length === 1);
  ok('M3 downmix shown in the status line (5.1 block)', await until(async () => (await q.locator('[data-downmix-tag]').count()) === 1) && /8 Kanäle/.test(await lstat.textContent()));
  await q.locator('[data-track-id="in-1"] .chev').click();
  await q.locator('[data-listen="in-1~1"]').click();
  ok('M4 deselecting one channel of a listened track: block gives way to the remaining channel (1-based)', await until(async () => JSON.stringify(sessions()[0].selection.filter((x) => x.input === 'in-1').map((x) => x.channel)) === '[1]'), JSON.stringify(sessions()[0].selection));
  await q.locator('[data-listen-status]').click();
  ok('M5 dialog: rows per channel, mode from the backend (downmix / channel)', await until(async () => (await q.locator('[data-listen-row]').count()) === 7) && /Downmix/.test(await q.locator('[data-monitor-sel="in-2"]').innerText()) && /Kanal/.test(await q.locator('[data-monitor-sel="in-1~1"]').innerText()), await q.locator('[data-monitor-sel]').allInnerTexts().then((a) => a.join(' | ')));
  ok('M5 dialog: no test/preview notes, source "Aufnahme" is greyed out', (await q.locator('[data-listen-preview]').count()) === 0 && /soon/.test(await q.locator('[data-listen-src=rec]').getAttribute('class')));
  await q.locator('.listenpop .pop-title .mini').click();
  const k0 = sessions()[0].keepalives;
  ok('M6 keepalive is sent regularly (well below 15 s)', await until(async () => (sessions()[0]?.keepalives ?? 0) >= k0 + 2, 5000));
  // Sitzung beim Backend weg (404 auf Keepalive): neu starten
  const puts0 = sessions()[0].puts; mm.st.monitor.sessions = {};
  ok('M6 keepalive 404: session is put again', await until(async () => sessions().length === 1 && sessions()[0].puts === 1 && puts0 >= 1, 5000) && (await q.locator('[data-listen-status]').getAttribute('data-listen-state')) !== 'error');
  // Format ohne Block-Hören: unsupported_format
  await q.locator('[data-listen="in-3"]').click();
  ok('M7 unsupported_format: readable message, the track is not left selected', await toastHas(q, /nur kanalweise/) && await until(async () => !/\bon\b/.test(await q.locator('[data-listen="in-3"]').getAttribute('class'))) && sessions()[0].selection.every((x) => x.input !== 'in-3'));
  // Alles abwählen: Sitzung beendet, Verbindung zu
  await q.locator('[data-listen="in-2"]').click(); await q.locator('[data-listen="in-1~0"]').click();
  ok('M8 nothing selected: DELETE on the session, peer connection closed, status idle', await until(async () => sessions().length === 0 && mm.log.some((r) => r.method === 'DELETE' && r.path === `/monitor/${sid}`) && (await pcs()).every((x) => x.closed)) && /0 Kanäle/.test(await lstat.textContent()), JSON.stringify([sessions().length, await pcs(), await lstat.textContent()]));
  // WHEP 404, bis der Strom da ist
  mm.st.monitor.whepPosts = 0; mm.st.monitor.whepStatus = (n) => (n < 3 ? 404 : 201);
  await q.locator('[data-listen="in-1"]').click();
  ok('M9 WHEP 404: "Hören nicht bereit" while waiting, then playing (retry)', await until(async () => /nicht bereit/.test((await lstat.getAttribute('title')) || '') || (await lstat.getAttribute('data-listen-state')) === 'waiting', 3000) && await until(async () => (await lstat.getAttribute('data-listen-state')) === 'playing', 6000) && mm.st.monitor.whepPosts >= 3, String(await lstat.getAttribute('data-listen-state')));
  // WHEP 503: MediaMTX fehlt
  await q.locator('[data-listen="in-1"]').click(); await until(async () => sessions().length === 0);
  mm.st.monitor.whepPosts = 0; mm.st.monitor.whepStatus = 503;
  await q.locator('[data-listen="in-1"]').click();
  ok('M10 WHEP 503: "Mithören nicht bereit", error state, readable', await until(async () => (await lstat.getAttribute('data-listen-state')) === 'error' && /Mithören nicht bereit/.test(await lstat.textContent())) && /MediaMTX/.test((await lstat.getAttribute('title')) || ''), String(await lstat.getAttribute('title')));
  ok('M10 the headphone button is marked not ready', /notready/.test(await q.locator('[data-listen="in-1"]').getAttribute('class')));
  mm.st.monitor.whepStatus = 201;
  ok('M10 it recovers by itself when MediaMTX is there', await until(async () => (await lstat.getAttribute('data-listen-state')) === 'playing', 9000));
  // Monitor-Limit
  await q.locator('[data-listen="in-1"]').click(); await until(async () => sessions().length === 0);
  mm.st.monitor.limit = 0;
  await q.locator('[data-listen="in-1"]').click();
  ok('M11 409 monitor_limit: readable message, selection dropped', await toastHas(q, /Zu viele Hörsitzungen/) && await until(async () => !/\bon\b/.test(await q.locator('[data-listen="in-1"]').getAttribute('class'))));
  mm.st.monitor.limit = 8;
  ok('M12 monitoring works in show mode too (not a lock function)', await (async () => { await q.locator('.modeseg button').nth(1).click(); await until(async () => mm.st.mode === 'show'); await q.locator('[data-listen="in-1"]').click(); return until(async () => sessions().length === 1); })());

  // Englisch: keine deutschen Wörter in den neuen Dialogen
  const { harvest, WORDS, DEMO } = require('./en-check.cjs');
  await menu(q); await q.locator('[data-menu=lang]').selectOption('en'); await q.keyboard.press('Escape'); await q.waitForTimeout(300);
  await q.mouse.click(5, 5);
  const bad = new Map();
  const scan = async (name) => { for (const it of await harvest(q)) { const txt = DEMO.reduce((a, d) => a.split(d).join(' '), it.slice(3)); if (WORDS.test(txt)) bad.set(it, name); } };
  await q.locator('[data-listen-status]').click(); await q.waitForTimeout(250); await scan('listen'); await q.keyboard.press('Escape'); await q.mouse.click(5, 5);
  await menu(q); await q.locator('[data-menu=ring]').click(); await q.waitForTimeout(250); await scan('ring'); await q.keyboard.press('Escape'); await q.mouse.click(5, 5);
  await scan('main');
  ok('E1 English: no German words in the listen dialog, ring dialog and the live chrome', bad.size === 0, [...bad].slice(0, 5).map(([k, v]) => `${v}:${k}`).join(' | '));
  await menu(q); await q.locator('[data-menu=lang]').selectOption('de'); await q.keyboard.press('Escape');

  // Demo-Modus: Mithören bleibt eine Vorschau ohne Anfragen
  const md = await startMock(); const d = await open(b, md.url + '?demo', { rtc: true }); await d.waitForTimeout(500);
  await d.locator('[data-listen="t-mod"]').click(); await d.waitForTimeout(400);
  ok('D1 demo: listening stays a local preview (no request, no WebRTC)', !md.log.some((r) => r.path && r.path !== 'open') && (await d.evaluate(() => window.__rtc.pcs.length)) === 0);
  await d.__ctx.close(); md.close();

  await q.__ctx.close(); mm.close(); await b.close();
  const real = errs.filter((e) => !/status of 40[149]/.test(e) && !/status of 503/.test(e) && !/status of 409/.test(e) && !/status of 400/.test(e) && !/WebSocket connection .* failed/.test(e));
  ok('Z0 no unexpected console errors (HTTP error resource messages are expected)', real.length === 0, real.slice(0, 3).join(' | '));
  console.log(fails ? `${fails} FAILED` : 'ALL PASSED'); process.exit(fails ? 1 : 0);
})().catch((e) => { console.error(e); process.exit(1); });
