// Kleines Mock-Backend für die UI-Tests (nur node:http und node:crypto, keine Abhängigkeit): bildet die API-Formen aus
// docs/api.md nach (REST /api/v1 und WebSocket /api/v1/ws, nur Text-Frames vom Server zum Client) und liefert dist/index.html aus.
// Adressen: nur 127.0.0.1 (Loopback), Port 0.
const http = require('http');
const crypto = require('crypto');
const fs = require('fs');
const path = require('path');
const { createProject } = require('./mock-project.cjs');

const SR = 48000;
function frame(text) {
  const p = Buffer.from(text, 'utf8'); let h;
  if (p.length < 126) h = Buffer.from([0x81, p.length]);
  else if (p.length < 65536) { h = Buffer.alloc(4); h[0] = 0x81; h[1] = 126; h.writeUInt16BE(p.length, 2); }
  else { h = Buffer.alloc(10); h[0] = 0x81; h[1] = 127; h.writeBigUInt64BE(BigInt(p.length), 2); }
  return Buffer.concat([h, p]);
}

/** opts.noApi: alle Pfade ausser "/" liefern die HTML-Seite (wie ein SPA-Fallback ohne Backend); opts.token: API_TOKEN wie im Backend (401 ohne gültiges Token, auch beim WebSocket) */
function startMock(opts = {}) {
  const dist = path.resolve(__dirname, '..', 'dist', 'index.html');
  const st = {
    mode: 'edit', recording: null, inputs: [], takes: [], next: 1, takeN: 1, recStart: 0, gaps: 0,
    engine: { available: true, error: null, realtime: false }, freeBytes: 250e9, fill: 0.02,
    ring: { on: false, by: 'time', minutes: 240, gb: 100, protect: true },
    ringStatus: { active: false, takeId: null, segmentFrames: 0, segments: 0, windowFrames: 0, windowBytes: 0, prunedSegments: 0, prunedTakes: 0, limitExceeded: false, limitFrames: 240 * 60 * SR, limitBytes: null, rateBytesPerSecond: null, recordableFrames: 3600 * SR, freeBytes: 250e9 },
    exports: [], exportMs: 900, exportN: 1,
    project: { groups: [{ id: 'g1', name: 'Gruppe 1', color: '#4f8fd6', collapsed: false }], markers: [{ id: 'm1', t: 48000, name: 'Intro' }, { id: 'm2', t: 480000, name: 'Outro' }], clips: [] },
    monitor: { available: true, whepStatus: 201, sessions: {}, limit: 8, unsupportedNoChannel: true },
  };
  const log = []; const clients = new Set(); const timers = []; const clock0 = Date.now();
  const uuid = () => crypto.randomUUID();
  const mkInput = () => {
    const n = st.next++;
    return { id: `in-${n}`, number: n, nmosId: uuid(), label: `aRec Eingang ${n}`, name: null, nameUser: false, format: null, channels: 0, armed: false, armedUnconnected: false,
      connection: { state: 'disconnected' }, level: null, live: null, thru: true, thruLive: null };
  };
  const fmtOf = (c) => ({ 1: 'mono', 2: 'stereo', 3: '3.0', 4: '4.0', 6: '5.1', 8: '7.1', 10: '5.1.4', 12: '7.1.4' }[c] ?? `n${c}`);
  const live = (i) => ({ gapEvents: i.gapEvents ?? 0, gapFrames: i.gapFrames ?? 0, overrunFrames: 0, readErrors: 0, writeErrors: 0, recordedFrames: st.recording ? Math.round((Date.now() - st.recStart) / 1000 * SR) : 0, bufferFill: st.fill, lastError: i.lastError ?? null });
  const thruLive = (i) => ({ active: i.armed && i.thru && !i.thruError, domainId: null, flowId: null, frames: 0, errors: 0, lastError: i.thruError ?? null });
  const view = (i) => {
    const connected = i.connection.state === 'connected' || i.connection.state === 'no_signal';
    const o = { ...i, armedUnconnected: i.armed && !connected, live: connected ? live(i) : null, level: connected ? { peakDb: -12, rmsDb: -20 } : null, thruLive: connected ? thruLive(i) : null };
    delete o.gapEvents; delete o.gapFrames; delete o.lastError; delete o.thruError; return o;
  };
  const status = () => ({ connectedChannels: st.inputs.reduce((a, i) => a + i.channels, 0), armedUnconnected: st.inputs.filter((i) => i.armed && i.connection.state === 'disconnected').length, writeBufferFill: st.fill, freeBytes: st.freeBytes });
  const ringView = () => ({ config: st.ring, status: st.ringStatus });
  const jobView = (j) => ({ id: j.id, state: j.state, createdUnix: j.createdUnix, startedUnix: j.startedUnix ?? null, finishedUnix: j.finishedUnix ?? null, options: j.options,
    progress: { framesDone: Math.round(j.f * j.files.length * 480000), framesTotal: j.files.length * 480000, fraction: j.f, filesDone: j.state === 'done' ? j.files.length : 0, filesTotal: j.files.length, current: null },
    throttled: !!j.throttled, recording: !!st.recording, estimatedBytes: j.files.length * 2880044, files: j.files.map((f) => ({ ...f, state: j.state === 'done' ? 'done' : j.state === 'running' ? 'writing' : 'pending' })), skipped: j.skipped, clippedSamples: 0, error: j.error });
  const ejob = (j) => {
    setTimeout(() => { if (j.state !== 'queued') return; j.state = 'running'; j.startedUnix = Math.floor(Date.now() / 1000); bcast({ type: 'export', event: 'state', job: jobView(j) }); }, 80);
    j.timer = setInterval(() => {
      if (j.state !== 'running') return;
      j.f = Math.min(1, j.f + 120 / st.exportMs);
      if (st.exportFail) { j.state = 'failed'; j.error = { code: st.exportFail, message: 'x' }; clearInterval(j.timer); bcast({ type: 'export', event: 'state', job: jobView(j) }); return; }
      if (j.f >= 1) { j.state = 'done'; j.finishedUnix = Math.floor(Date.now() / 1000); clearInterval(j.timer); bcast({ type: 'export', event: 'state', job: jobView(j) }); } else bcast({ type: 'export', event: 'progress', job: jobView(j) });
    }, 120);
    timers.push(j.timer);
  };
  const state = () => ({ version: '0.0.0-test', mode: st.mode, engine: st.engine, recording: st.recording, inputs: st.inputs.map(view), status: status(), ring: ringView() });
  const send = (s, m) => { try { s.write(frame(JSON.stringify(m))); } catch { /* Client weg */ } };
  const bcast = (m) => clients.forEach((s) => send(s, m));
  const evt = (event, i) => bcast({ type: 'input', event, id: i.id, input: i ? view(i) : null });
  const takeView = (t) => ({ id: t.id, name: t.name, createdUnix: t.createdUnix, complete: t.complete, ring: !!t.ring, good: !!t.good, recovered: false, startIndex: t.startIndex ?? 0, sampleRate: SR, fileFormat: 'wav', durationFrames: t.complete ? t.frames : null,
    files: t.complete ? t.slots.flatMap((s) => Array.from({ length: s.ch }, (_, c) => ({ slot: s.id, channel: c, part: 0, file: `${s.id}-${c}.wav`, startIndex: t.startIndex ?? 0, frames: t.frames }))) : [] });

  const proj = createProject(st, { bcast, SR }); st.proj = proj;
  const json = (res, code, body) => { res.writeHead(code, { 'content-type': 'application/json' }); res.end(body === undefined ? '' : JSON.stringify(body)); };
  const err = (res, code, c, message = c) => json(res, code, { error: { code: c, message } });
  const body = (req) => new Promise((ok) => { let d = ''; req.on('data', (c) => (d += c)); req.on('end', () => { if (/sdp/.test(req.headers['content-type'] ?? '')) { ok({ sdp: d }); return; } try { ok(d ? JSON.parse(d) : {}); } catch { ok(null); } }); });

  const server = http.createServer(async (req, res) => {
    const url = new URL(req.url, 'http://x'); const p = url.pathname; const m = req.method;
    if (!p.startsWith('/api/v1') || opts.noApi) {
      if (fs.existsSync(dist)) { res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' }); res.end(fs.readFileSync(dist)); } else { res.writeHead(404); res.end(); }
      return;
    }
    const b = m === 'GET' || m === 'DELETE' ? {} : await body(req);
    log.push({ method: m, path: p.slice(7), body: b, auth: req.headers.authorization ?? null });
    if (opts.token && req.headers.authorization !== `Bearer ${opts.token}`) { res.writeHead(401, { 'content-type': 'application/json', 'www-authenticate': 'Bearer' }); res.end(JSON.stringify({ error: { code: 'unauthorized', message: 'missing or invalid token' } })); return; }
    const r = p.slice(7); let mm;
    if (b === null) return err(res, 400, 'invalid_request');
    if (r === '/version' && m === 'GET') return json(res, 200, { name: 'mxl-audio-recorder', version: '0.0.0-test', apiVersion: 1 });
    if (r === '/state' && m === 'GET') return json(res, 200, state());
    if (r === '/inputs' && m === 'GET') return json(res, 200, { inputs: st.inputs.map(view) });
    if (r === '/inputs' && m === 'POST') { const i = mkInput(); st.inputs.push(i); evt('created', i); return json(res, 201, view(i)); }
    if (r === '/inputs/arm' && m === 'POST') {
      if (st.recording) return err(res, 409, 'recording', 'locked while recording');
      let changed = 0; for (const i of st.inputs) if (i.armed !== !!b.armed) { i.armed = !!b.armed; changed++; evt('armed', i); }
      return json(res, 200, { changed, unconnected: st.inputs.filter((i) => i.armed && i.connection.state === 'disconnected').length });
    }
    if ((mm = /^\/inputs\/([\w-]+)$/.exec(r))) {
      const i = st.inputs.find((x) => x.id === mm[1]); if (!i) return err(res, 404, 'not_found');
      if (m === 'GET') return json(res, 200, view(i));
      if (m === 'PATCH') {
        if ('name' in b) { i.name = b.name === null ? null : String(b.name).trim(); i.nameUser = b.name !== null; }
        if ('armed' in b) i.armed = !!b.armed;
        if ('thru' in b) i.thru = !!b.thru;
        evt('thru' in b ? 'thru' : 'armed' in b ? 'armed' : 'renamed', i); return json(res, 200, view(i));
      }
      if (m === 'DELETE') {
        if (st.mode === 'show') return err(res, 409, 'show_mode');
        if (st.recording) return err(res, 409, 'recording');
        if (i.armed) return err(res, 409, 'armed');
        st.inputs = st.inputs.filter((x) => x !== i); bcast({ type: 'input', event: 'removed', id: i.id, input: null }); return json(res, 204);
      }
    }
    if (r === '/mode') { if (m === 'GET') return json(res, 200, { mode: st.mode }); if (m === 'PUT') { if (b.mode !== 'edit' && b.mode !== 'show') return err(res, 400, 'invalid_request'); st.mode = b.mode; bcast({ type: 'mode', mode: st.mode }); return json(res, 200, { mode: st.mode }); } }
    if (r === '/transport' && m === 'GET') return json(res, 200, { recording: st.recording });
    if (r === '/transport/record' && m === 'POST') {
      if (!st.engine.available) return err(res, 503, 'engine_unavailable');
      if (st.recording) return err(res, 409, 'already_recording');
      const slots = st.inputs.filter((i) => i.armed && (i.connection.state === 'connected' || i.connection.state === 'no_signal'));
      if (!slots.length) return err(res, 409, 'nothing_armed', 'no armed input is connected');
      const id = crypto.randomBytes(16).toString('hex'); st.recStart = Date.now();
      st.recording = { takeId: id, name: b.name || `Take ${id.slice(0, 8)}`, startIndex: 1000000 + Math.round((Date.now() - clock0) / 1000 * SR), ring: st.ring.on };
      bcast({ type: 'recording', recording: st.recording, take: null }); return json(res, 201, { recording: st.recording });
    }
    if (r === '/transport/stop' && m === 'POST') {
      if (!st.recording) return err(res, 409, 'not_recording');
      const slots = st.inputs.filter((i) => i.armed && i.connection.state !== 'disconnected').map((i) => ({ id: i.id, ch: i.channels }));
      const t = { id: st.recording.takeId, name: st.recording.name, createdUnix: Math.floor(st.recStart / 1000), complete: true, frames: Math.round((Date.now() - st.recStart) / 1000 * SR), slots, ring: st.recording.ring, good: false, startIndex: st.recording.startIndex };
      st.takes.push(t); st.recording = null; bcast({ type: 'recording', recording: null, take: takeView(t) }); proj.placeTake(t); return json(res, 200, { take: takeView(t) });
    }
    if (r === '/takes' && m === 'GET') return json(res, 200, { takes: [...st.takes, ...(st.recording ? [{ id: st.recording.takeId, name: st.recording.name, createdUnix: Math.floor(st.recStart / 1000), complete: false, slots: [] }] : [])].map(takeView) });
    if (proj.handle(m, r, b, res, json, err)) return;
    if ((mm = /^\/takes\/([\w-]+)\/peaks$/.exec(r)) && m === 'GET') {
      const t = st.takes.find((x) => x.id === mm[1]); if (!t) return err(res, 404, 'not_found');
      if (!t.complete) return err(res, 409, 'take_incomplete');
      const q = Object.fromEntries(url.searchParams); const cols = Number(q.columns); const from = Number(q.from), to = Number(q.to);
      (st.peakLog ??= []).push({ takeId: t.id, slot: q.slot, channel: Number(q.channel), columns: cols, from, to });
      const min = [], max = []; for (let c = 0; c < cols; c++) { const v = 0.5 + 0.4 * Math.sin((from / 4800 + c) * 0.7 + Number(q.channel)); min.push(-v); max.push(v); }
      return json(res, 200, { takeId: t.id, slot: q.slot, channel: Number(q.channel), from, to, columns: cols, framesPerColumn: (to - from) / cols, min, max });
    }
    if (r === '/exports' && m === 'GET') return json(res, 200, { exports: st.exports.map(jobView) });
    if (r === '/exports' && m === 'POST') {
      if (st.mode === 'show') return err(res, 409, 'show_mode');
      const known = ['range', 'tracks', 'groupId', 'bitDepth', 'dither', 'split', 'container', 'markers', 'includeBad', 'applyMuteSolo', 'includeRunning'];
      if (!b.range || Object.keys(b).some((k) => !known.includes(k))) return err(res, 400, 'invalid_request');
      const tr = b.tracks ?? st.inputs.map((i) => i.id);
      if (!tr.length) return err(res, 400, 'nothing_to_export');
      if (st.exports.filter((j) => j.state === 'queued' || j.state === 'running').length >= (st.exportLimit ?? 5)) return err(res, 409, 'export_queue_full');
      const id = crypto.randomBytes(16).toString('hex');
      const j = { id, state: 'queued', createdUnix: Math.floor(Date.now() / 1000), options: b, f: 0, files: tr.map((t) => ({ name: `Session_${t}.wav`, track: t, section: 'Session', channels: 2, bitDepth: b.bitDepth ?? 24, frames: 480000, bytes: 2880044, rf64: false, state: 'pending' })), skipped: [], error: null };
      st.exports.push(j); ejob(j); return json(res, 201, jobView(j));
    }
    if ((mm = /^\/exports\/([0-9a-f]{32})(\/cancel|\/download|\/files\/.+)?$/.exec(r))) {
      const j = st.exports.find((x) => x.id === mm[1]); if (!j) return err(res, 404, 'not_found');
      if (!mm[2] && m === 'GET') return json(res, 200, jobView(j));
      if (!mm[2] && m === 'DELETE') { clearInterval(j.timer); st.exports = st.exports.filter((x) => x !== j); bcast({ type: 'export', event: 'state', job: { ...jobView(j), state: 'deleted' } }); return json(res, 204); }
      if (mm[2] === '/cancel' && m === 'POST') {
        if (j.state !== 'queued' && j.state !== 'running') return err(res, 409, 'export_finished');
        clearInterval(j.timer); j.state = 'cancelled'; j.finishedUnix = Math.floor(Date.now() / 1000); bcast({ type: 'export', event: 'state', job: jobView(j) }); return json(res, 200, jobView(j));
      }
      if (mm[2] === '/download' && m === 'GET') {
        if (j.state !== 'done') return err(res, 409, 'export_not_done');
        res.writeHead(200, { 'content-type': 'application/zip', 'content-disposition': `attachment; filename="export-${j.id.slice(0, 8)}.zip"` }); res.end(Buffer.from('PK\x03\x04mock-zip')); return;
      }
    }
    if (r === '/ring' && m === 'GET') return json(res, 200, ringView());
    if (r === '/ring' && m === 'PUT') {
      if (st.mode === 'show') return err(res, 409, 'show_mode');
      if (st.recording) return err(res, 409, 'recording');
      const bad = Object.keys(b).some((k) => !['on', 'by', 'minutes', 'gb', 'protect'].includes(k)) || ('by' in b && !['time', 'size'].includes(b.by)) || ('minutes' in b && !(b.minutes >= 1 && b.minutes <= 525600)) || ('gb' in b && !(b.gb >= 1 && b.gb <= 1000000));
      if (bad) return err(res, 400, 'invalid_request');
      Object.assign(st.ring, b); st.ringStatus.limitFrames = st.ring.by === 'time' ? st.ring.minutes * 60 * SR : null; st.ringStatus.limitBytes = st.ring.by === 'size' ? st.ring.gb * 1e9 : null;
      bcast({ type: 'ring', event: 'config', ring: ringView() }); return json(res, 200, ringView());
    }
    if (r === '/monitor' && m === 'GET') return json(res, 200, { available: st.monitor.available, mediamtx: { builtin: true, running: true, restarts: 0, lastExit: null }, whep: true, maxSessions: st.monitor.limit, sessions: Object.values(st.monitor.sessions).map((x) => ({ session: x.session, state: x.state })) });
    if ((mm = /^\/monitor\/([a-z0-9-]{1,40})(\/keepalive)?$/.exec(r))) {
      const sid = mm[1]; const cur = st.monitor.sessions[sid];
      if (mm[2]) { if (m !== 'POST') return err(res, 404, 'not_found'); if (!cur) return err(res, 404, 'not_found'); cur.keepalives++; return json(res, 204); }
      if (m === 'GET') return cur ? json(res, 200, cur) : err(res, 404, 'not_found');
      if (m === 'DELETE') { if (!cur) return err(res, 404, 'not_found'); delete st.monitor.sessions[sid]; return json(res, 204); }
      if (m === 'PUT') {
        const sel = b.select; if (!Array.isArray(sel)) return err(res, 400, 'invalid_request');
        if (!sel.length) { delete st.monitor.sessions[sid]; return json(res, 200, { session: sid, state: 'stopped' }); }
        if (!cur && Object.keys(st.monitor.sessions).length >= st.monitor.limit) return err(res, 409, 'monitor_limit');
        const selection = [];
        for (const e of sel) {
          const i = st.inputs.find((x) => x.id === e.input); if (!i) return err(res, 404, 'not_found');
          const ch = i.channels;
          if (e.channel === undefined && ch > 0 && ![1, 2, 3, 4, 6, 8, 10, 12].includes(ch)) return err(res, 400, 'unsupported_format');
          if (e.channel !== undefined && (e.channel < 1 || e.channel > Math.max(ch, 1))) return err(res, 400, 'invalid_request');
          selection.push({ input: e.input, channel: e.channel ?? null, connected: i.connection.state !== 'disconnected', channels: ch, format: i.format, mode: e.channel !== undefined ? 'channel' : ch >= 3 ? 'downmix' : ch === 2 ? 'stereo' : 'mono' });
        }
        const s2 = { session: sid, path: `stack/audio-recorder/${sid}`, whepUrl: `/api/v1/whep/stack/audio-recorder/${sid}`, state: 'playing', error: null, keepaliveSeconds: st.monitor.keepaliveSeconds ?? 15, selection, downmix: selection.some((x) => x.mode === 'downmix'), keepalives: cur ? cur.keepalives : 0, puts: (cur ? cur.puts : 0) + 1 };
        st.monitor.sessions[sid] = s2; return json(res, 200, s2);
      }
    }
    if ((mm = /^\/whep\/(.+)$/.exec(r)) && m === 'POST') {
      st.monitor.whepPosts = (st.monitor.whepPosts ?? 0) + 1;
      const code = typeof st.monitor.whepStatus === 'function' ? st.monitor.whepStatus(st.monitor.whepPosts) : st.monitor.whepStatus;
      if (code !== 201) return err(res, code, code === 404 ? 'not_found' : 'engine_unavailable');
      res.writeHead(201, { 'content-type': 'application/sdp' }); res.end('v=0\r\no=mock 1 1 IN IP4 192.0.2.1\r\ns=mock\r\n'); return;
    }
    if ((mm = /^\/takes\/([\w-]+)$/.exec(r))) {
      if (m === 'PATCH') {
        const t = st.takes.find((x) => x.id === mm[1]);
        if (st.recording && st.recording.takeId === mm[1]) return err(res, 409, 'take_running');
        if (!t) return err(res, 404, 'not_found'); if (typeof b.good !== 'boolean') return err(res, 400, 'invalid_request');
        t.good = b.good; return json(res, 200, takeView(t));
      }
      if (m === 'DELETE') {
        if (st.recording && st.recording.takeId === mm[1]) return err(res, 409, 'take_running');
        const k = st.takes.findIndex((t) => t.id === mm[1]); if (k < 0) return err(res, 404, 'not_found');
        st.takes.splice(k, 1); proj.forgetTake(mm[1]); return json(res, 204);
      }
    }
    return err(res, 404, 'not_found');
  });

  server.on('upgrade', (req, socket) => {
    if (new URL(req.url, 'http://x').pathname !== '/api/v1/ws' || opts.noApi) { socket.destroy(); return; }
    const protos = String(req.headers['sec-websocket-protocol'] ?? '').split(',').map((x) => x.trim()).filter(Boolean);
    log.push({ method: 'WS', path: 'upgrade', protocols: protos.map((x) => (x.startsWith('arec.token.') ? 'arec.token.<redacted>' : x)) });
    if (opts.token && !(req.headers.authorization === `Bearer ${opts.token}` || protos.includes('arec.token.' + opts.token))) { socket.write('HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Bearer\r\nContent-Length: 0\r\nConnection: close\r\n\r\n'); socket.destroy(); return; }
    const key = req.headers['sec-websocket-key'];
    const acc = crypto.createHash('sha1').update(key + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11').digest('base64');
    socket.write(`HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${acc}\r\n${protos.includes('arec.v1') ? 'Sec-WebSocket-Protocol: arec.v1\r\n' : ''}\r\n`);
    clients.add(socket); log.push({ method: 'WS', path: 'open' });
    socket.on('data', (d) => { if ((d[0] & 0x0f) === 8) socket.end(); }); // Clients senden nichts Wichtiges; Close beantworten
    socket.on('close', () => clients.delete(socket)); socket.on('error', () => clients.delete(socket));
    send(socket, { type: 'state', state: state() });
  });

  const wsCount = () => clients.size;
  // Pegel (20 Hz) und Status (statusMs) wie im Backend; Pegel nur für verbundene Eingänge
  let ph = 0;
  timers.push(setInterval(() => {
    ph += 0.3; const ins = {};
    for (const i of st.inputs) if (i.connection.state === 'connected') ins[i.id] = { peakDb: Array.from({ length: i.channels }, (_, c) => -20 + 10 * Math.sin(ph + c)), rmsDb: Array.from({ length: i.channels }, () => -30) };
    if (Object.keys(ins).length) bcast({ type: 'meters', inputs: ins });
  }, 50));
  timers.push(setInterval(() => {
    const ins = {}; for (const i of st.inputs) if (i.connection.state !== 'disconnected') ins[i.id] = { live: live(i), thruLive: thruLive(i) };
    bcast({ type: 'status', status: status(), inputs: ins, ring: st.ringStatus });
  }, opts.statusMs ?? 400));

  return new Promise((ok) => server.listen(0, '127.0.0.1', () => {
    const port = server.address().port;
    ok({
      port, url: `http://127.0.0.1:${port}/`, log, st, wsCount,
      /** Verbindung per NMOS (IS-05) von aussen: Format und Kanäle folgen dem Sender */
      connect(id, { channels = 2, name = null, state = 'connected' } = {}) {
        const i = st.inputs.find((x) => x.id === id); i.connection = { state, domainId: uuid(), flowId: uuid(), senderId: uuid() }; i.channels = channels; i.format = fmtOf(channels);
        if (name && !i.nameUser) i.name = name; evt('connected', i);
      },
      setInput(id, patch) { const i = st.inputs.find((x) => x.id === id); Object.assign(i, patch); evt('state', i); },
      /** Fertigen Take anlegen (wie nach einer Aufnahme): Bibliothek, WebSocket, Clips auf die Spuren */
      addTake({ id, name = id, slots, frames, startIndex, createdUnix }) {
        const t = { id, name, createdUnix: createdUnix ?? Math.floor(Date.now() / 1000), complete: true, frames, slots, ring: false, good: false, startIndex };
        st.takes.push(t); bcast({ type: 'recording', recording: null, take: takeView(t) }); st.proj.placeTake(t); return t;
      },
      setEngine(e) { Object.assign(st.engine, e); },
      setRingStatus(p) { Object.assign(st.ringStatus, p); bcast({ type: 'ring', event: 'segment', ring: ringView() }); },
      send(m2) { bcast(m2); },
      setToken(t) { opts.token = t; },
      dropClients() { clients.forEach((s) => s.destroy()); clients.clear(); },
      close() { timers.forEach(clearInterval); clients.forEach((s) => s.destroy()); server.close(); st.exports.forEach((j) => clearInterval(j.timer)); },
    });
  }));
}
module.exports = { startMock };
