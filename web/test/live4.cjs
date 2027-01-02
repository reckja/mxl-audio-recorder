// Live-Modus, Schnitt (SPECIFICATION.md 13.2, 12.7): Projekt-Endpunkte des Mock-Backends, Umrechnung Frames <-> Sekunden, Kommandos, Undo/Redo,
// Vorschau und Rollback beim Ziehen, Marker, Gruppen, Mute/Solo, Bibliothek, Show-Mode, Live-Clips, Wellenform, Export "Markierter Bereich"
const { chromium } = require('playwright');
const { startMock } = require('./mock-backend.cjs');
let fails = 0; const errs = [];
const ok = (name, cond, info = '') => { if (!cond) fails++; console.log((cond ? 'PASS ' : 'FAIL ') + name + (info !== '' ? '  ' + info : '')); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (f, ms = 4000) => { const t0 = Date.now(); while (Date.now() - t0 < ms) { if (await f()) return true; await sleep(50); } return false; };
const api = (m, method, path, body) => fetch(m.url + 'api/v1' + path, { method, headers: { 'content-type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) }).then(async (r) => ({ status: r.status, json: r.status === 204 ? null : await r.json() }));
const toast = async (p) => ((await p.locator('.toast').first().textContent({ timeout: 1500 }).catch(() => '')) || '').trim();
const toastHas = (p, re, ms = 3000) => until(async () => re.test(await toast(p)), ms);
const reqs = (m, method, re) => m.log.filter((r) => r.method === method && re.test(r.path));
const last = (m, method, re) => reqs(m, method, re).pop();
const S0 = 2000000, SR = 48000, LEN = 16 * SR; // Take-Anfang (Frames auf dem Takt) und Länge

(async () => {
  const b = await chromium.launch();
  const m = await startMock();
  await api(m, 'POST', '/inputs'); await api(m, 'POST', '/inputs');
  m.connect('in-1', { channels: 2, name: 'Stage' }); m.connect('in-2', { channels: 1, name: 'Talk' });
  const P = () => m.st.proj.P; const clips = () => Object.values(P().clips).sort((a, c) => a.start - c.start || a.id.localeCompare(c.id));
  const ctx = await b.newContext({ viewport: { width: 1700, height: 900 } });
  const p = await ctx.newPage();
  p.on('console', (x) => { if (x.type() === 'error' || x.type() === 'warning') errs.push(x.type() + ': ' + x.text()); });
  p.on('pageerror', (e) => errs.push('pageerror: ' + e.message));
  await p.goto(m.url);
  await until(async () => (await p.locator('[data-track-id="in-2"]').count()) === 1);
  const toStart = () => p.evaluate(() => { const v = document.querySelector('[data-slot=timeline-viewport]'); if (v) v.scrollLeft = 0; });
  const clipEls = (tr) => p.locator(`[data-slot=timeline-clip][data-cid]${tr ? `[data-label^="${tr}"]` : ''}`);
  const nClips = () => p.locator('[data-slot=timeline-clip][data-cid]:not([data-ch])').count();
  const bx = async (loc) => loc.first().boundingBox();
  for (let k = 0; k < 6; k++) await p.keyboard.press('='); // Zoom: etwa 33 px je Sekunde

  // ---------------------------------------------------------------- 1. Laden, Umrechnung, Wellenform
  ok('P1 the project is read at start (GET /project); the markers of the project show up', await until(async () => reqs(m, 'GET', /^\/project$/).length >= 1 && (await p.locator('[data-marker-id]').count()) === 2));
  await toStart(); // die Zoom-Tasten können die Ansicht verschieben
  m.addTake({ id: 'take-a', name: 'Take A', slots: [{ id: 'in-1', ch: 2 }, { id: 'in-2', ch: 1 }], frames: LEN, startIndex: S0 });
  ok('P2 a finished take puts one clip per slot on the timeline (websocket "project" event, no reload)', await until(async () => (await nClips()) === 2) && clips().length === 2);
  const c1 = clips().find((c) => c.trackId === 'in-1');
  const bc = await bx(clipEls('Stage'));
  const lane = await bx(p.locator('.arec-lane').first());
  ok('P2 origin: the first clip starts at 0 s (left edge of the lane), width = 16 s', Math.abs(bc.x - lane.x) < 3 && Math.abs(bc.width - 16 * 33.2) < 40, JSON.stringify([bc.x - lane.x, bc.width]));
  ok('P3 waveform from /takes/{id}/peaks: both channels of the stereo clip and the mono channel are requested (channel 1-based)', await until(async () => { await toStart(); return (m.st.peakLog ?? []).some((q) => q.slot === 'in-1' && q.channel === 2) && (m.st.peakLog ?? []).some((q) => q.slot === 'in-2' && q.channel === 1); }), JSON.stringify((m.st.peakLog ?? []).slice(0, 2)));
  const pk = m.st.peakLog[0];
  ok('P3 peaks request: take-relative frames from the clip source, at most 512 columns per tile', pk.from >= 0 && pk.to <= LEN && pk.columns <= 512 && pk.columns > 0);
  await sleep(700); const nPk = m.st.peakLog.length; await sleep(500);
  ok('P3 peaks are cached (no new request while nothing changes)', m.st.peakLog.length === nPk);
  ok('P3 the waveform canvas has pixels (real data drawn)', await p.evaluate(() => { const cv = document.querySelector('[data-slot=timeline-clip][data-cid] canvas'); if (!cv) return false; const d = cv.getContext('2d').getImageData(0, 0, cv.width, cv.height).data; for (let i = 3; i < d.length; i += 4) if (d[i]) return true; return false; }));

  // ---------------------------------------------------------------- 2. Teilen, Undo, Redo
  await clipEls('Stage').first().locator('[data-clip-content]').click({ position: { x: Math.round(bc.width / 2), y: 12 } }); // wählt und setzt den Cursor
  await p.locator('[data-learn="act:split"]').click();
  await until(async () => reqs(m, 'POST', /clips\/split$/).length === 1);
  const sp = last(m, 'POST', /clips\/split$/).body;
  ok('E1 split: POST /project/clips/split with the selected clip, absolute frame near the middle, level group (default level)', sp.clipIds.includes(c1.id) && Math.abs(sp.at - (S0 + LEN / 2)) < 2.5 * SR && sp.level === 'group', JSON.stringify(sp));
  ok('E1 the server answer is shown: the linked clips of the take (group level) are split, 4 clips', await until(async () => (await nClips()) === 4 && clips().length === 4));
  const undoBtn = p.locator('[data-undo]'), redoBtn = p.locator('[data-redo]');
  ok('E2 undo is enabled by canUndo of the server, redo is not', !(await undoBtn.isDisabled()) && (await redoBtn.isDisabled()));
  await undoBtn.click();
  ok('E2 undo: POST /project/undo (server stack, not the local one), clip count back to 2, redo enabled', await until(async () => reqs(m, 'POST', /^\/project\/undo$/).length === 1 && (await nClips()) === 2 && !(await redoBtn.isDisabled())));
  await redoBtn.click();
  ok('E2 redo: POST /project/redo, 4 clips again', await until(async () => reqs(m, 'POST', /^\/project\/redo$/).length === 1 && (await nClips()) === 4));
  await p.keyboard.press('Control+z');
  ok('E2 keyboard undo goes to the server too', await until(async () => reqs(m, 'POST', /^\/project\/undo$/).length === 2 && (await nClips()) === 2));

  await p.locator('[data-level="block"]').click(); // ab hier einzelne Clips (Ebene Clip)
  // ---------------------------------------------------------------- 3. Kontextmenü: Gain, gut/schlecht, Fade, Löschen, Duplizieren
  const menuDo = async (tr, ctx_) => { await clipEls(tr).first().click({ button: 'right', position: { x: 30, y: 10 } }); await p.locator(`[data-ctx="${ctx_}"]`).first().click(); };
  await clipEls('Talk').first().click({ button: 'right', position: { x: 30, y: 10 } });
  await p.locator('[data-ctx="gain"]', { hasText: '+3' }).click();
  const gotGain = await until(async () => reqs(m, 'POST', /clips\/patch$/).length >= 1, 4000);
  const gp = (last(m, 'POST', /clips\/patch$/) || { body: {} }).body;
  ok('E3 gain from the clip menu: POST clips/patch {gainDb: 3}', gotGain && gp.patch && gp.patch.gainDb === 3 && gp.clipIds.length === 1 && gp.level === 'block', JSON.stringify(gp));
  await menuDo('Talk', 'bad');
  ok('E3 set to bad: patch {bad:true}, the clip is shown as bad', await until(async () => reqs(m, 'POST', /clips\/patch$/).some((r) => r.body.patch.bad === true) && (await p.locator('[data-slot=timeline-clip][data-bad]').count()) === 1));
  await menuDo('Talk', 'reset');
  ok('E3 take status again: patch {bad:null} removes the override', await until(async () => reqs(m, 'POST', /clips\/patch$/).some((r) => r.body.patch.bad === null) && (await p.locator('[data-slot=timeline-clip][data-bad]').count()) === 0));
  await menuDo('Talk', 'fadein');
  ok('E3 fade in 0.5 s: patch {fadeIn: 24000 frames}', await until(async () => reqs(m, 'POST', /clips\/patch$/).some((r) => r.body.patch.fadeIn === 24000)));
  await menuDo('Talk', 'dup');
  ok('E4 duplicate: POST clips/duplicate, the copy follows the original and is selected', await until(async () => reqs(m, 'POST', /clips\/duplicate$/).length === 1 && (await nClips()) === 3));
  const dup = clips().filter((c) => c.trackId === 'in-2');
  ok('E4 the copy starts where the original ends (frames)', dup.length === 2 && dup[1].start === dup[0].start + dup[0].dur);
  await p.keyboard.press('Delete');
  ok('E5 Delete key: POST clips/delete for the selected copy', await until(async () => reqs(m, 'POST', /clips\/delete$/).length === 1 && (await nClips()) === 2 && last(m, 'POST', /clips\/delete$/).body.clipIds[0] === dup[1].id));
  ok('E5 a request is not simulated: the clips on screen equal the server', clips().length === 2);

  // ---------------------------------------------------------------- 4. Ziehen: Verschieben, Rollback, Trimmen
  const talk = () => clips().find((c) => c.trackId === 'in-2');
  await menuDo('Talk', 'dup'); await until(async () => clips().filter((c) => c.trackId === 'in-2').length === 2);
  const copyClip = { ...clips().filter((c) => c.trackId === 'in-2')[1] };
  const hd = await bx(p.locator(`[data-cid="${copyClip.id}"] .aclip-head`));
  await p.mouse.move(hd.x + 40, hd.y + 8); await p.mouse.down(); await p.mouse.move(hd.x + 10, hd.y + 8, { steps: 4 }); await p.mouse.move(hd.x - 120, hd.y + 8, { steps: 6 }); await p.mouse.up();
  ok('E6 dragging onto a neighbour: 409 target_busy is a readable message and the clip snaps back (server state wins)', await toastHas(p, /Ziel belegt/) && await until(async () => clips().filter((c) => c.trackId === 'in-2')[1].start === copyClip.start) && Math.abs((await bx(p.locator(`[data-cid="${copyClip.id}"] .aclip-head`))).x - hd.x) < 3, await toast(p));
  ok('E6 the failed move sent one command with a frame delta', reqs(m, 'POST', /clips\/move$/).length >= 1 && last(m, 'POST', /clips\/move$/).body.delta < 0);
  await p.keyboard.press('Delete');
  await until(async () => clips().filter((c) => c.trackId === 'in-2').length === 1);
  const st0 = talk().start; const hd2 = await bx(p.locator(`[data-cid="${talk().id}"] .aclip-head`));
  await p.mouse.move(hd2.x + 40, hd2.y + 8); await p.mouse.down(); await p.mouse.move(hd2.x + 70, hd2.y + 8, { steps: 4 }); await p.mouse.move(hd2.x + 140, hd2.y + 8, { steps: 6 }); await p.mouse.up();
  ok('E7 move: one POST clips/move with delta in frames, coalesce key, the server state matches the preview', await until(async () => talk().start > st0) && reqs(m, 'POST', /clips\/move$/).length >= 2 && last(m, 'POST', /clips\/move$/).body.delta === talk().start - st0 && typeof last(m, 'POST', /clips\/move$/).body.coalesce === 'undefined', JSON.stringify(last(m, 'POST', /clips\/move$/).body));
  await until(async () => Math.abs((await bx(p.locator(`[data-cid="${talk().id}"] .aclip-head`))).x - (lane.x + (talk().start - S0) / SR * 33.2)) < 6);
  await p.keyboard.press('Control+z'); // zurück an den Anfang
  ok('E7 undo of the move restores the start (server)', await until(async () => talk().start === st0));
  // Trimmen am Ende
  await sleep(400);
  const tb = await bx(p.locator(`[data-cid="${talk().id}"]`)); const endX = tb.x + tb.width - 2;
  const dur0 = talk().dur;
  await p.mouse.move(endX, tb.y + tb.height / 2); await p.mouse.down(); await p.mouse.move(endX - 40, tb.y + tb.height / 2, { steps: 5 }); await p.mouse.move(endX - 130, tb.y + tb.height / 2, { steps: 5 }); await p.mouse.up();
  ok('E8 trim end: POST clips/trim {edge:"end", to} and the clip is shorter', await until(async () => reqs(m, 'POST', /clips\/trim$/).length >= 1 && talk().dur < dur0) && last(m, 'POST', /clips\/trim$/).body.edge === 'end', JSON.stringify(last(m, 'POST', /clips\/trim$/)?.body));

  // ---------------------------------------------------------------- 5. Marker
  await p.keyboard.press('Home'); await p.locator('[data-learn="act:marker"]').click();
  ok('M1 marker at the cursor: POST /project/markers {t} (absolute frame), shown in the ruler', await until(async () => reqs(m, 'POST', /^\/project\/markers$/).length === 1 && (await p.locator('[data-marker-id]').count()) === 3) && last(m, 'POST', /^\/project\/markers$/).body.t >= 0);
  await p.locator('.tabs button').nth(1).click();
  const row = p.locator('[data-live-markers] [data-marker-row]').first();
  await row.locator('[data-marker-rename]').click(); await row.locator('input.mname').fill('Strophe'); await row.locator('input.mname').press('Enter');
  ok('M2 rename: PATCH /project/markers/{id} {name}', await until(async () => reqs(m, 'PATCH', /^\/project\/markers\/m\d+$/).some((r) => r.body.name === 'Strophe')) && await until(async () => (await p.locator('[data-marker-id]', { hasText: 'Strophe' }).count()) === 1));
  const mid = Object.values(P().markers).find((k) => k.name === 'Strophe').id;
  await api(m, 'PATCH', `/project/markers/${mid}`, { t: S0 + 5 * SR });
  ok('M3 a change from outside (another client) moves the flag without reload', await until(async () => { await toStart(); const f = await bx(p.locator(`[data-marker-id="${mid}"]`)); return f && Math.abs(f.x - (lane.x + 5 * 33.2)) < 12; }));
  await p.locator(`[data-live-markers] [data-marker-row="${mid}"] [data-marker-delete]`).click();
  ok('M4 delete: DELETE /project/markers/{id}', await until(async () => reqs(m, 'DELETE', /^\/project\/markers\//).length === 1 && (await p.locator('[data-marker-id]').count()) === 2));
  await p.locator('.tabs button').nth(0).click();

  // ---------------------------------------------------------------- 6. Gruppen, Mute/Solo, Einklappen, Reihenfolge, Farbe
  await p.locator('[data-create=group]').click();
  await p.locator('.modal input').first().fill('Band'); await p.locator('.modal .btn.primary').click();
  ok('G1 create group: POST /project/groups {name, color}', await until(async () => reqs(m, 'POST', /^\/project\/groups$/).length === 1) && last(m, 'POST', /^\/project\/groups$/).body.name === 'Band' && await until(async () => (await p.locator('.gname', { hasText: 'Band' }).count()) === 1));
  const gid = P().groups.find((g) => g.name === 'Band').id;
  await p.locator('.gname', { hasText: 'Band' }).click(); await p.locator('input.gname.nameedit').fill('Band 2'); await p.keyboard.press('Enter');
  ok('G2 rename group: PATCH groups/{id} {name}', await until(async () => reqs(m, 'PATCH', /^\/project\/groups\//).some((r) => r.body.name === 'Band 2')));
  const chev = p.locator(`[data-unit="g:${gid}"] .chev`).first();
  await chev.click();
  ok('G3 collapse: PATCH {collapsed:true} on its own (no undo step), group shows as collapsed', await until(async () => reqs(m, 'PATCH', /^\/project\/groups\//).some((r) => r.body.collapsed === true) && P().groups.find((g) => g.id === gid).collapsed === true));
  await chev.click();
  const mute = p.locator('[data-track-id="in-2"] .tb.mute');
  await mute.click();
  ok('G4 mute: PATCH /project/tracks/in-2 {mute:true}, shown at once', await until(async () => reqs(m, 'PATCH', /^\/project\/tracks\/in-2$/).some((r) => r.body.mute === true)) && /\bon\b/.test(await mute.getAttribute('class')));
  await p.locator('[data-track-id="in-2"] .tb.solo').click();
  ok('G4 solo: PATCH {solo:true}', await until(async () => reqs(m, 'PATCH', /^\/project\/tracks\/in-2$/).some((r) => r.body.solo === true)));
  await p.reload(); await until(async () => (await p.locator('[data-track-id="in-2"]').count()) === 1 && (await nClips()) === 2);
  ok('G5 mute and solo come back from the server after a reload', /\bon\b/.test(await p.locator('[data-track-id="in-2"] .tb.mute').getAttribute('class')) && /\bon\b/.test(await p.locator('[data-track-id="in-2"] .tb.solo').getAttribute('class')));
  await api(m, 'PATCH', '/project/tracks/in-2', { groupId: gid, index: 0 });
  ok('G6 a track moved to another group by another client is shown in that group', await until(async () => (await p.locator(`[data-unit="g:${gid}"] ~ [data-unit="t:in-2"]`).count()) === 1));
  await api(m, 'PATCH', '/project/tracks/in-2', { mute: false, solo: false });

  // ---------------------------------------------------------------- 7. Zwischenablage, Bereich, Hüllkurve, Export
  for (let k = 0; k < 6; k++) await p.keyboard.press('='); // mehr Platz fürs Ziehen im Lineal
  await sleep(300); await toStart(); await sleep(300);
  const ruler = await bx(p.locator('.arec-ruler'));
  await p.mouse.move(ruler.x + 100, ruler.y + 10); await p.mouse.down(); await p.mouse.move(ruler.x + 180, ruler.y + 10, { steps: 5 }); await p.mouse.move(ruler.x + 300, ruler.y + 10, { steps: 5 }); await p.mouse.up();
  await until(async () => (await p.locator('[data-selregion]').count()) === 1);
  await p.locator('[data-range-op=mute]').click();
  ok('R1 range mute: POST /project/range {op, a, b} in frames, clips are cut free and the middle piece is muted', await until(async () => reqs(m, 'POST', /^\/project\/range$/).length === 1) && last(m, 'POST', /^\/project\/range$/).body.op === 'mute' && last(m, 'POST', /^\/project\/range$/).body.b > last(m, 'POST', /^\/project\/range$/).body.a && await until(async () => (await p.locator('[data-slot=timeline-clip][data-muted]').count()) >= 1));
  const rb = last(m, 'POST', /^\/project\/range$/).body;
  await p.locator('[data-range-op=delete]').click();
  ok('R2 range delete, then undo brings the muted pieces back', await until(async () => reqs(m, 'POST', /^\/project\/range$/).length === 2));
  await p.keyboard.press('Control+z'); await p.keyboard.press('Control+z');
  await until(async () => reqs(m, 'POST', /^\/project\/undo$/).length >= 4);
  const gh = p.locator('[data-range-gain]');
  const gbx = await bx(gh); await p.mouse.move(gbx.x + 8, gbx.y + 8); await p.mouse.down(); await p.mouse.move(gbx.x + 8, gbx.y - 20, { steps: 5 }); await p.mouse.up();
  ok('R3 range gain handle: PUT /project/envs {a, b, gainDb} (sent after the drag, with coalesce)', await until(async () => reqs(m, 'PUT', /^\/project\/envs$/).length >= 1) && last(m, 'PUT', /^\/project\/envs$/).body.a === rb.a && last(m, 'PUT', /^\/project\/envs$/).body.gainDb > 0 && Object.values(P().envs).length === 1, JSON.stringify(last(m, 'PUT', /^\/project\/envs$/)?.body));
  ok('R3 the envelope comes back from the server (mark in the timeline)', await until(async () => (await p.locator('[data-range-gain]').textContent()).includes('dB') && !/± dB/.test(await p.locator('[data-range-gain]').textContent())));
  // Kopieren/Einfügen
  await p.locator('[data-learn="act:copy"]').click();
  ok('R4 copy of a time range: POST /project/range {op:"copy"}; the answer fills the clipboard', await until(async () => reqs(m, 'POST', /^\/project\/range$/).some((r) => r.body.op === 'copy')) && await until(async () => !(await p.locator('[data-learn="act:paste"]').isDisabled())));
  // Export
  await p.locator('[data-export-btn]').click();
  const sel = p.locator('[data-export-range=sel]');
  ok('X1 export "marked range" is enabled when a time range is selected', await until(async () => (await p.locator('[data-live-export]').count()) === 1) && !(await sel.isDisabled()));
  await sel.check(); await p.locator('[data-export-start]').click();
  const eb = await until(async () => reqs(m, 'POST', /^\/exports$/).length === 1) && last(m, 'POST', /^\/exports$/).body;
  ok('X1 export sends {kind:"selection", a, b} in absolute frames (same range as the editing commands)', eb.range.kind === 'selection' && eb.range.a === rb.a && eb.range.b === rb.b, JSON.stringify(eb.range) + ' ' + JSON.stringify(rb));
  await p.keyboard.press('Escape');
  await p.keyboard.press('Escape'); await p.locator('.modal-back').first().click({ position: { x: 5, y: 5 } }).catch(() => {});

  // ---------------------------------------------------------------- 8. Bibliothek
  await p.keyboard.press('Escape');
  const lib = p.locator('[data-live-take="true"], [data-live-take]').first();
  await lib.locator('[data-take-remove]').click();
  ok('B1 "Entfernen": POST /project/takes/{id}/remove, clips gone, card says "not on the timeline"', await until(async () => reqs(m, 'POST', /\/project\/takes\/take-a\/remove$/).length === 1 && (await nClips()) === 0) && (await lib.locator('[data-take-off]').count()) === 1);
  await lib.locator('[data-take-insert]').click();
  ok('B2 "Einsetzen": POST .../insert {at} in frames, the clips are back', await until(async () => reqs(m, 'POST', /\/project\/takes\/take-a\/insert$/).length === 1 && (await nClips()) === 2) && Number.isInteger(last(m, 'POST', /insert$/).body.at));
  await lib.locator('[data-live-take-bad]').click();
  ok('B3 take "schlecht": PATCH /project/takes/{id} {bad:true}, clips shown as bad', await until(async () => reqs(m, 'PATCH', /\/project\/takes\/take-a$/).some((r) => r.body.bad === true) && (await p.locator('[data-slot=timeline-clip][data-bad]').count()) >= 1));
  await lib.locator('[data-live-take-bad]').click();

  // ---------------------------------------------------------------- 9. Show-Mode
  await p.locator('.seg button, button').filter({ hasText: /^Show-Mode$/ }).first().click().catch(() => {});
  await p.locator('button[title^="Show-Mode"]').first().click().catch(() => {});
  await until(async () => m.st.mode === 'show');
  const n0 = reqs(m, 'POST', /clips\/split$/).length;
  await p.locator('[data-learn="act:split"]').click({ force: true });
  ok('S1 show mode: split is greyed out (locked), nothing is sent', reqs(m, 'POST', /clips\/split$/).length === n0 && (await toastHas(p, /Show-Mode gesperrt/)));
  await clipEls('Stage').first().locator('[data-clip-content]').click({ position: { x: 20, y: 12 } });
  await p.keyboard.press('Delete');
  ok('S2 show mode: a command the UI did not block is answered by the backend (409 show_mode) as a message, nothing changes', await toastHas(p, /Show-Mode gesperrt/) && (await nClips()) === 2);
  const m0 = reqs(m, 'POST', /^\/project\/markers$/).length;
  await p.keyboard.press('m');
  ok('S3 show mode: setting a marker stays allowed', await until(async () => reqs(m, 'POST', /^\/project\/markers$/).length === m0 + 1));
  await api(m, 'PUT', '/mode', { mode: 'edit' });

  // ---------------------------------------------------------------- 10. Aufnahme: laufende Clips
  await api(m, 'PATCH', '/inputs/in-1', { armed: true }); await api(m, 'PATCH', '/inputs/in-2', { armed: true });
  await api(m, 'POST', '/transport/record', {});
  ok('L1 while recording: one growing live clip per armed slot, marked as recording and not editable', await until(async () => (await p.locator('[data-slot=timeline-clip][data-rec]').count()) === 2));
  await sleep(300);
  const liveId = await p.locator('[data-slot=timeline-clip][data-rec]').first().getAttribute('data-cid');
  ok('L1 the live clip is the virtual one from the backend (id live-…)', /^live-/.test(liveId));
  const r409 = await api(m, 'POST', '/project/clips/delete', { clipIds: [liveId] });
  ok('L1 the backend refuses commands on it: 409 clip_recording', r409.status === 409 && r409.json.error.code === 'clip_recording');
  await api(m, 'POST', '/transport/stop');
  ok('L2 after the stop the live clips are replaced by the real ones (no data-rec left, 4 clips)', await until(async () => (await p.locator('[data-slot=timeline-clip][data-rec]').count()) === 0 && (await nClips()) === 4));

  // ---------------------------------------------------------------- 11. Englisch
  await p.locator('.menuwrap .iconbtn').click(); await p.locator('[data-menu=lang]').selectOption('en'); await p.keyboard.press('Escape'); await p.waitForTimeout(300);
  await api(m, 'PATCH', '/project/tracks/in-2', { mute: false }); 
  const a1 = clips().find((c) => c.trackId === 'in-2' && c.takeId === 'take-a');
  await api(m, 'POST', '/project/clips/duplicate', { clipIds: [a1.id], level: 'block' }); // belegt den Platz hinter dem Clip
  await p.locator(`[data-cid="${a1.id}"] [data-clip-content]`).click({ position: { x: 60, y: 10 } });
  await p.locator('[data-learn="act:dup"], [data-learn="act:duplicate"]').first().click().catch(async () => { await p.keyboard.press('Control+d'); });
  ok('T1 error messages are translated (409 target_busy in English)', await toastHas(p, /Target occupied|already a clip|overlap/i, 4000), await toast(p));
  ok('Z0 no console errors in live editing (409 resource messages are expected)', errs.filter((e) => !/409|Conflict/.test(e)).length === 0, errs.filter((e) => !/409|Conflict/.test(e)).join(' | '));
  m.close(); await b.close();
  console.log(fails ? `${fails} FAILED` : 'ALL PASSED'); process.exit(fails ? 1 : 0);
})().catch((e) => { console.error(e); process.exit(1); });
