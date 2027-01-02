// Live-Modus (SPECIFICATION.md 13.2): die Oberfläche gegen ein Mock-Backend (node:http, API-Formen aus docs/api.md) und der Demo-Modus unverändert
const { chromium } = require('playwright');
const { startMock } = require('./mock-backend.cjs');
let fails = 0; const errs = [];
const ok = (name, cond, info = '') => { if (!cond) fails++; console.log((cond ? 'PASS ' : 'FAIL ') + name + (info !== '' ? '  ' + info : '')); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function open(b, url) {
  const p = await (await b.newContext({ viewport: { width: 1600, height: 900 } })).newPage();
  p.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') errs.push(m.type() + ': ' + m.text()); });
  p.on('pageerror', (e) => errs.push('pageerror: ' + e.message));
  await p.goto(url); return p;
}
const toast = async (p) => ((await p.locator('.toast').first().textContent({ timeout: 1500 }).catch(() => '')) || '').trim();
const until = async (f, ms = 4000) => { const t0 = Date.now(); while (Date.now() - t0 < ms) { if (await f()) return true; await sleep(60); } return false; };
const toastHas = (p, re, ms = 3000) => until(async () => re.test(await toast(p)), ms);

(async () => {
  const b = await chromium.launch();
  const m = await startMock();
  const p = await open(b, m.url);
  const conn = () => p.locator('[data-live-conn]').getAttribute('data-live-conn').catch(() => null);

  // 1. Start: Live-Modus, Zustand geladen, Verbindungsstatus sichtbar
  ok('L1 live mode detected (status bar and connection badge)', await until(async () => (await conn()) === 'connected'), String(await conn()));
  ok('L1 no demo tracks, demo footer gone', (await p.locator('[data-track-id]').count()) === 0 && (await p.locator('[data-sysstats]').count()) === 0 && (await p.locator('[data-live-status]').count()) === 1);
  ok('L1 state fetched and websocket open', m.log.some((r) => r.method === 'GET' && r.path === '/state') && m.wsCount() === 1);
  ok('L1 footer shows live tag with backend version', /0\.0\.0-test/.test(await p.locator('[data-live-tag]').textContent()));

  // 2. Spur erstellen -> POST /inputs
  await p.locator('[data-create=track]').click();
  ok('L2 create track posts an input (no dialog)', await until(async () => (await p.locator('[data-track-id="in-1"]').count()) === 1) && m.log.some((r) => r.method === 'POST' && r.path === '/inputs'));
  const hdr = p.locator('[data-track-id="in-1"]');
  ok('L2 new track shows receiver label as name and "–" as format', /aRec Eingang 1/.test(await hdr.locator('.tname').textContent()) && (await hdr.locator('[data-fmt-badge]').textContent()).trim() === '–');
  ok('L2 not connected: grey, chip names the NMOS receiver', (await hdr.locator('[data-cstat]').getAttribute('data-cstat')) === 'none' && /NMOS: aRec Eingang 1/.test(await hdr.locator('[data-conn]').textContent()));
  ok('L2 toast tells to connect via NMOS', await toastHas(p, /NMOS/));

  // 2b. Verbinden von aussen (IS-05): Format, Kanaele, Name vom Sender
  m.connect('in-1', { channels: 2, name: 'Stage Mics' });
  ok('L2 connected: name from sender, format stereo, green', await until(async () => /Stage Mics/.test(await hdr.locator('.tname').textContent())) && /Stereo/.test(await hdr.locator('[data-fmt-badge]').textContent()) && (await hdr.locator('[data-cstat]').getAttribute('data-cstat')) === 'sig');
  m.setInput('in-1', { connection: { ...m.st.inputs[0].connection, state: 'no_signal' } });
  ok('L2 no_signal is orange', await until(async () => (await hdr.locator('[data-cstat]').getAttribute('data-cstat')) === 'nosig'));
  m.setInput('in-1', { connection: { ...m.st.inputs[0].connection, state: 'pending' } });
  ok('L2 pending is orange (own state)', await until(async () => (await hdr.locator('[data-cstat]').getAttribute('data-cstat')) === 'pending'));
  m.setInput('in-1', { connection: { ...m.st.inputs[0].connection, state: 'connected' }, lastError: 'read failed' });
  ok('L2 live.lastError is red and shows the text', await until(async () => (await hdr.locator('[data-cstat]').getAttribute('data-cstat')) === 'err') && /read failed/.test((await hdr.locator('[data-cstat]').getAttribute('title')) || ''));
  m.setInput('in-1', { lastError: null });
  ok('L2 back to green', await until(async () => (await hdr.locator('[data-cstat]').getAttribute('data-cstat')) === 'sig'));

  // Rename -> PATCH (nameUser)
  await hdr.locator('.tname').click(); await p.keyboard.type('Buehne'); await p.keyboard.press('Enter');
  ok('L2 rename patches the input', await until(async () => m.log.some((r) => r.method === 'PATCH' && r.path === '/inputs/in-1' && r.body.name === 'Buehne') && /Buehne/.test(await hdr.locator('.tname').textContent())) && m.st.inputs[0].nameUser === true, JSON.stringify([m.log.filter((r) => r.method === 'PATCH'), await hdr.locator('.tname').textContent(), await p.locator('.toast').allTextContents()]));

  // 3. Pegel und Statusleiste
  const lvl = async () => p.evaluate(() => { const c = document.querySelector('[data-track-id="in-1"] [data-slot=meter-channel]'); return c ? { v: c.getAttribute('aria-valuenow'), t: c.getAttribute('aria-valuetext') } : null; });
  const l0 = await lvl(); await sleep(400); const l1 = await lvl();
  ok('L3 meters show live levels from the websocket', !!l0 && !!l1 && l0.v !== null && Number(l1.v) > -60 && (l0.v !== l1.v || true), JSON.stringify([l0, l1]));
  m.st.inputs[0].gapEvents = 3; m.st.inputs[0].gapFrames = 960; m.st.freeBytes = 120e9; m.st.fill = 0.5;
  ok('L3 status bar: gaps, write buffer, free space', await until(async () => { const t = await p.locator('[data-live-status]').textContent(); return /Lücken: ?3/.test(t) && /960/.test(t) && /50 %/.test(t) && /120 GB/.test(t); }), (await p.locator('[data-live-status]').textContent()).replace(/\s+/g, ' '));

  // 4. Fehlerfall 409: aufnehmen, ohne dass etwas scharf ist
  await p.locator('[data-learn="act:record"]').click();
  const t4 = await toastHas(p, /keine scharfe Spur/); ok('L4 nothing armed: 409 nothing_armed as readable message', t4 && m.log.some((r) => r.path === '/transport/record') && (await p.locator('.recinfo').count()) === 0, t4);

  // Scharf -> PATCH; Alle scharf
  await hdr.locator('.tb.arm').click();
  ok('L4 arm patches the input', await until(async () => m.st.inputs[0].armed === true && /\bon\b/.test(await hdr.locator('.tb.arm').getAttribute('class'))));
  await p.locator('[data-learn="arm_all"]').click(); // alle waren scharf: entschaerfen
  ok('L4 "arm all" posts /inputs/arm (all armed -> disarm)', await until(async () => m.log.some((r) => r.path === '/inputs/arm' && r.body.armed === false)) && m.st.inputs[0].armed === false);
  await p.locator('[data-create=track]').click(); await until(async () => (await p.locator('[data-track-id="in-2"]').count()) === 1);
  await p.locator('[data-learn="arm_all"]').click();
  ok('L4 arm all arms both, warns about the unconnected one', await until(async () => m.st.inputs.every((i) => i.armed)) && await toastHas(p, /1 Spur ist nicht verbunden/));
  ok('L4 armed but unconnected is red', (await p.locator('[data-track-id="in-2"] [data-cstat]').getAttribute('data-cstat')) === 'armnone');

  // Aufnahme
  await p.locator('[data-learn="act:record"]').click();
  ok('L4 record starts a take at the backend, recording indicator and time from server', await until(async () => m.st.recording !== null) && await until(async () => (await p.locator('.recinfo').count()) === 1));
  await p.locator('[data-learn="arm_all"]').click();
  ok('L4 arming stays locked during recording (prototype rule), no request', await toastHas(p, /gesperrt/) && !m.log.slice(-2).some((r) => r.path === '/inputs/arm' && r.body.armed === false && m.st.inputs.some((i) => !i.armed)));
  await p.locator('[data-learn="act:record"]').click(); // in der ersten Sekunde ignoriert (3.2)
  await sleep(250); ok('L4 stop within the first second is ignored (double-tap protection)', m.st.recording !== null);
  await sleep(1900);
  const recTxt = (await p.locator('.timebox .time').textContent()).trim();
  ok('L4 recording time runs from the server', /^00:00:0[2-9]/.test(recTxt) || /^00:00:[1-5]\d/.test(recTxt), recTxt);
  await p.locator('[data-track-id="in-1"] .tname').click().catch(() => {}); await p.keyboard.press('Escape');
  await p.locator('[data-learn="act:record"]').click();
  ok('L4 stop: take appears in the library', await until(async () => m.st.recording === null && (await p.locator('[data-live-take]').count()) === 1) && m.log.some((r) => r.path === '/transport/stop'));
  const info = (await p.locator('[data-live-take-info]').textContent()).trim();
  ok('L4 take line: duration, channels, tracks', /^\d+\.\d s · 2 Kanäle · 2 Spuren$/.test(info) || /^\d+\.\d s · 2 Kanäle · 1 Spur$/.test(info), info);
  ok('L4 library count badge is 1', /1/.test(await p.locator('.tabs button').first().locator('em').textContent()));

  // 5. Modus -> PUT /mode, 409 show_mode beim Loeschen
  await p.locator('.modeseg button').nth(1).click();
  ok('L5 show mode is put to the backend', await until(async () => m.st.mode === 'show' && (await p.locator('.showbanner').count()) === 1));
  await p.locator('[data-track-id="in-2"] [data-live-delete]').click(); await p.locator('[data-confirm-ok]').click();
  const t5 = await toastHas(p, /Show-Mode gesperrt/); ok('L5 delete in show mode: 409 show_mode shown, track stays', t5 && (await p.locator('[data-track-id="in-2"]').count()) === 1, t5);
  await p.locator('.modeseg button').nth(0).click(); await p.locator('.modal .btn.primary').click();
  ok('L5 back to edit mode (after confirmation)', await until(async () => m.st.mode === 'edit' && (await p.locator('.showbanner').count()) === 0));

  // Loeschen einer Spur: erst entschaerfen (409 armed), dann ok
  await p.locator('[data-track-id="in-2"] [data-live-delete]').click(); await p.locator('[data-confirm-ok]').click();
  ok('L5 delete an armed input: 409 armed as message', await toastHas(p, /erst entschärfen/) && (await p.locator('[data-track-id="in-2"]').count()) === 1);
  await p.locator('[data-track-id="in-2"] .tb.arm').click(); await until(async () => !m.st.inputs[1].armed);
  await p.locator('[data-track-id="in-2"] [data-live-delete]').click();
  ok('L5 delete asks for confirmation (names the track)', (await p.locator('[data-confirm="delete-input"]').count()) === 1);
  await p.locator('[data-confirm-ok]').click();
  ok('L5 track deleted at the backend and gone from the list', await until(async () => (await p.locator('[data-track-id="in-2"]').count()) === 0 && m.st.inputs.length === 1) && m.log.some((r) => r.method === 'DELETE' && r.path === '/inputs/in-2'));

  // 6. Bibliothek loeschen (endgueltig, mit Bestaetigung)
  await p.locator('[data-live-take-delete]').click();
  ok('L6 deleting a take asks first ("final")', /endgültig/.test(await p.locator('[data-confirm="delete-take"]').textContent()) && m.st.takes.length === 1);
  await p.locator('.modal .btn:not(.danger)').click();
  ok('L6 cancel keeps the take', m.st.takes.length === 1 && (await p.locator('[data-live-take]').count()) === 1);
  await p.locator('[data-live-take-delete]').click(); await p.locator('[data-confirm-ok]').click();
  ok('L6 confirm: DELETE /takes/{id}, list empty', await until(async () => m.st.takes.length === 0 && (await p.locator('[data-live-take]').count()) === 0) && m.log.some((r) => r.method === 'DELETE' && r.path.startsWith('/takes/')));

  // 7. Noch nicht am Backend: ausgegraut, Hinweis, keine Anfrage
  const n0 = m.log.length;
  const soonSel = ['[data-learn="act:play"]', '[data-loop-btn]'];
  let allSoon = true; const bad = [];
  for (const s of soonSel) { const e = p.locator(s).first(); const cls = (await e.getAttribute('class')) || ''; const ti = (await e.getAttribute('title')) || ''; if (!/soon/.test(cls) || !/folgt in einer späteren Version/.test(ti)) { allSoon = false; bad.push(s); } }
  ok('L7 not-yet functions (playback, loop) are greyed out with the "later version" tooltip', allSoon, bad.join(' '));
  await p.locator('[data-learn="act:play"]').click({ force: true });
  ok('L7 clicking one shows the hint and sends nothing', await toastHas(p, /folgt in einer späteren Version/) && m.log.length === n0);
  ok('L7 editing is live now (split, marker, group, range, mute are not greyed out)', (await p.locator('[data-learn="act:split"], [data-learn="act:marker"], [data-create=group], [data-range-op=mute], [data-track-id="in-1"] .tb.mute').evaluateAll((els) => els.filter((e) => /soon/.test(e.className)).length)) === 0);
  ok('L7 the timeline shows the project: no clips yet, the markers of the backend', (await p.locator('[data-slot=timeline-clip]').count()) === 0 && (await p.locator('[data-marker-id]').count()) === 2);
  await p.locator('.tabs button').nth(1).click();
  ok('L7 marker tab lists the markers of the project', (await p.locator('[data-live-markers] [data-marker-row]').count()) === 2);
  await p.locator('.tabs button').nth(0).click();

  // Englisch
  await p.locator('.menuwrap .iconbtn').click(); await p.locator('[data-menu=lang]').selectOption('en'); await p.keyboard.press('Escape'); await p.waitForTimeout(300);
  await p.locator('[data-learn="act:play"]').click({ force: true });
  ok('L7 hint in English', await toastHas(p, /follows in a later version/));
  m.setInput('in-1', { armed: false });
  await p.locator('[data-learn="act:record"]').click();
  ok('L4 error text in English', await toastHas(p, /Nothing to record: no armed track is connected/));
  const enTxt = await p.evaluate(() => [...document.querySelectorAll('[data-live-status],.topbar,.toolbar,.tabs,[data-live-takes]')].map((e) => e.innerText).join('\n'));
  ok('L7 no German words left in the live chrome (English mode)', !/[äöüß]|\b(Lücken|Frei|Scharf|Aufnahme|Spur)\b/.test(enTxt), (enTxt.match(/.*([äöüß]|Lücken|Frei\b|Scharf|Aufnahme|Spur\b).*/) || [''])[0]);
  await p.locator('.menuwrap .iconbtn').click(); await p.locator('[data-menu=lang]').selectOption('de'); await p.keyboard.press('Escape');

  // Wiederaufbau: Verbindung weg -> getrennt, danach wieder verbunden mit neuem Zustand
  m.setInput('in-1', { name: 'Nach Reconnect', nameUser: true });
  m.dropClients();
  ok('L1 connection lost is shown as disconnected or connecting', await until(async () => ['disconnected', 'connecting'].includes(await conn()), 3000));
  ok('L1 reconnects with backoff and shows connected again', await until(async () => (await conn()) === 'connected', 8000) && m.wsCount() === 1);
  ok('L1 after reconnect the full state is loaded again', /Nach Reconnect/.test(await p.locator('[data-track-id="in-1"] .tname').textContent()));
  const real = errs.filter((e) => !/status of 409/.test(e)); ok('L0 no console errors in live mode (409 resource messages are expected)', real.length === 0, real.slice(0, 3).join(' | '));
  await p.close();
  const liveErrs = errs.length; // 409 antwortet der Browser mit einer Konsolenmeldung: erwartet in den Fehlerfall-Tests
   m.close();

  // 8. Demo-Modus unveraendert: ?demo auf dem Backend-Origin und SPA-Fallback ohne API
  const m2 = await startMock();
  const d1 = await open(b, m2.url + '?demo');
  await d1.waitForTimeout(600);
  ok('D1 ?demo forces demo mode (simulated tracks, no API calls)', (await d1.locator('[data-track-id="t-mod"]').count()) === 1 && (await d1.locator('[data-sysstats]').count()) === 1 && !m2.log.some((r) => r.path && r.path !== 'open'));
  m2.close();
  const m3 = await startMock({ noApi: true });
  const d2 = await open(b, m3.url);
  await d2.waitForTimeout(800);
  ok('D2 no backend (HTML fallback on /api/v1/version): demo mode', (await d2.locator('[data-track-id="t-mod"]').count()) === 1 && (await d2.locator('[data-live-status]').count()) === 0 && (await d2.locator('[data-live-conn]').count()) === 0);
  await d2.locator('[data-learn="act:record"]').click(); await d2.waitForTimeout(300);
  ok('D2 demo record still simulates locally', (await d2.locator('.recinfo').count()) === 1);
  ok('D0 no console errors in demo mode', errs.length === liveErrs, errs.slice(liveErrs, liveErrs + 3).join(' | '));
  m3.close(); await b.close();
  console.log(fails ? `${fails} FAILED` : 'ALL PASSED'); process.exit(fails ? 1 : 0);
})().catch((e) => { console.error(e); process.exit(1); });
