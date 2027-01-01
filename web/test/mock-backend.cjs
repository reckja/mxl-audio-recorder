// Kleines Mock-Backend für die UI-Tests (nur node:http und node:crypto, keine Abhängigkeit): bildet die API-Formen aus
// docs/api.md nach (REST /api/v1 und WebSocket /api/v1/ws, nur Text-Frames vom Server zum Client) und liefert dist/index.html aus.
// Adressen: nur 127.0.0.1 (Loopback), Port 0.
const http = require('http');
const crypto = require('crypto');
const fs = require('fs');
const path = require('path');

const SR = 48000;
function frame(text) {
  const p = Buffer.from(text, 'utf8'); let h;
  if (p.length < 126) h = Buffer.from([0x81, p.length]);
  else if (p.length < 65536) { h = Buffer.alloc(4); h[0] = 0x81; h[1] = 126; h.writeUInt16BE(p.length, 2); }
  else { h = Buffer.alloc(10); h[0] = 0x81; h[1] = 127; h.writeBigUInt64BE(BigInt(p.length), 2); }
  return Buffer.concat([h, p]);
}

/** opts.noApi: alle Pfade ausser "/" liefern die HTML-Seite (wie ein SPA-Fallback ohne Backend) */
function startMock(opts = {}) {
  const dist = path.resolve(__dirname, '..', 'dist', 'index.html');
  const st = {
    mode: 'edit', recording: null, inputs: [], takes: [], next: 1, takeN: 1, recStart: 0, gaps: 0,
    engine: { available: true, error: null, realtime: false }, freeBytes: 250e9, fill: 0.02,
  };
  const log = []; const clients = new Set(); const timers = [];
  const uuid = () => crypto.randomUUID();
  const mkInput = () => {
    const n = st.next++;
    return { id: `in-${n}`, number: n, nmosId: uuid(), label: `aRec Eingang ${n}`, name: null, nameUser: false, format: null, channels: 0, armed: false, armedUnconnected: false,
      connection: { state: 'disconnected' }, level: null, live: null };
  };
  const fmtOf = (c) => ({ 1: 'mono', 2: 'stereo', 3: '3.0', 4: '4.0', 6: '5.1', 8: '7.1', 10: '5.1.4', 12: '7.1.4' }[c] ?? `n${c}`);
  const live = (i) => ({ gapEvents: i.gapEvents ?? 0, gapFrames: i.gapFrames ?? 0, overrunFrames: 0, readErrors: 0, writeErrors: 0, recordedFrames: st.recording ? Math.round((Date.now() - st.recStart) / 1000 * SR) : 0, bufferFill: st.fill, lastError: i.lastError ?? null });
  const view = (i) => {
    const connected = i.connection.state === 'connected' || i.connection.state === 'no_signal';
    const o = { ...i, armedUnconnected: i.armed && !connected, live: connected ? live(i) : null, level: connected ? { peakDb: -12, rmsDb: -20 } : null };
    delete o.gapEvents; delete o.gapFrames; delete o.lastError; return o;
  };
  const status = () => ({ connectedChannels: st.inputs.reduce((a, i) => a + i.channels, 0), armedUnconnected: st.inputs.filter((i) => i.armed && i.connection.state === 'disconnected').length, writeBufferFill: st.fill, freeBytes: st.freeBytes });
  const state = () => ({ version: '0.0.0-test', mode: st.mode, engine: st.engine, recording: st.recording, inputs: st.inputs.map(view), status: status() });
  const send = (s, m) => { try { s.write(frame(JSON.stringify(m))); } catch { /* Client weg */ } };
  const bcast = (m) => clients.forEach((s) => send(s, m));
  const evt = (event, i) => bcast({ type: 'input', event, id: i.id, input: i ? view(i) : null });
  const takeView = (t) => ({ id: t.id, name: t.name, createdUnix: t.createdUnix, complete: t.complete, startIndex: 0, sampleRate: SR, fileFormat: 'wav', durationFrames: t.complete ? t.frames : null,
    files: t.complete ? t.slots.flatMap((s) => Array.from({ length: s.ch }, (_, c) => ({ slot: s.id, channel: c, part: 0, file: `${s.id}-${c}.wav`, startIndex: 0, frames: t.frames }))) : [] });

  const json = (res, code, body) => { res.writeHead(code, { 'content-type': 'application/json' }); res.end(body === undefined ? '' : JSON.stringify(body)); };
  const err = (res, code, c, message = c) => json(res, code, { error: { code: c, message } });
  const body = (req) => new Promise((ok) => { let d = ''; req.on('data', (c) => (d += c)); req.on('end', () => { try { ok(d ? JSON.parse(d) : {}); } catch { ok(null); } }); });

  const server = http.createServer(async (req, res) => {
    const url = new URL(req.url, 'http://x'); const p = url.pathname; const m = req.method;
    if (!p.startsWith('/api/v1') || opts.noApi) {
      if (fs.existsSync(dist)) { res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' }); res.end(fs.readFileSync(dist)); } else { res.writeHead(404); res.end(); }
      return;
    }
    const b = m === 'GET' || m === 'DELETE' ? {} : await body(req);
    log.push({ method: m, path: p.slice(7), body: b });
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
        evt('armed' in b ? 'armed' : 'renamed', i); return json(res, 200, view(i));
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
      st.recording = { takeId: id, name: b.name || `Take ${id.slice(0, 8)}`, startIndex: 1000 };
      bcast({ type: 'recording', recording: st.recording, take: null }); return json(res, 201, { recording: st.recording });
    }
    if (r === '/transport/stop' && m === 'POST') {
      if (!st.recording) return err(res, 409, 'not_recording');
      const slots = st.inputs.filter((i) => i.armed && i.connection.state !== 'disconnected').map((i) => ({ id: i.id, ch: i.channels }));
      const t = { id: st.recording.takeId, name: st.recording.name, createdUnix: Math.floor(st.recStart / 1000), complete: true, frames: Math.round((Date.now() - st.recStart) / 1000 * SR), slots };
      st.takes.push(t); st.recording = null; bcast({ type: 'recording', recording: null, take: takeView(t) }); return json(res, 200, { take: takeView(t) });
    }
    if (r === '/takes' && m === 'GET') return json(res, 200, { takes: [...st.takes, ...(st.recording ? [{ id: st.recording.takeId, name: st.recording.name, createdUnix: Math.floor(st.recStart / 1000), complete: false, slots: [] }] : [])].map(takeView) });
    if ((mm = /^\/takes\/([\w-]+)$/.exec(r))) {
      if (m === 'DELETE') {
        if (st.recording && st.recording.takeId === mm[1]) return err(res, 409, 'take_running');
        const k = st.takes.findIndex((t) => t.id === mm[1]); if (k < 0) return err(res, 404, 'not_found');
        st.takes.splice(k, 1); return json(res, 204);
      }
    }
    return err(res, 404, 'not_found');
  });

  server.on('upgrade', (req, socket) => {
    if (new URL(req.url, 'http://x').pathname !== '/api/v1/ws' || opts.noApi) { socket.destroy(); return; }
    const key = req.headers['sec-websocket-key'];
    const acc = crypto.createHash('sha1').update(key + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11').digest('base64');
    socket.write(`HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${acc}\r\n\r\n`);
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
    const ins = {}; for (const i of st.inputs) if (i.connection.state !== 'disconnected') ins[i.id] = { live: live(i) };
    bcast({ type: 'status', status: status(), inputs: ins });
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
      setEngine(e) { Object.assign(st.engine, e); },
      dropClients() { clients.forEach((s) => s.destroy()); clients.clear(); },
      close() { timers.forEach(clearInterval); clients.forEach((s) => s.destroy()); server.close(); },
    });
  }));
}
module.exports = { startMock };
