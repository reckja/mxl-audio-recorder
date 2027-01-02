// Projekt-Endpunkte des Mock-Backends (docs/api.md "Project", SPECIFICATION.md 12.7): einfacher Schnittzustand in Frames mit Undo/Redo,
// Deltas, Show-Mode-Sperre und den Fehlercodes des Backends. Kein Anspruch auf Vollständigkeit, aber gleiche Formen und Codes.
const EPS = 480, MIN = 2400;
const clone = (x) => JSON.parse(JSON.stringify(x));
const eq = (a, b) => JSON.stringify(a) === JSON.stringify(b);
class Fail extends Error { constructor(status, code, msg) { super(msg || code); this.status = status; this.code = code; } }

function createProject(st, { bcast, SR }) {
  const P = {
    groups: clone(st.project.groups), tflags: {}, order: [], takes: {}, clips: {}, markers: Object.fromEntries(st.project.markers.map((m) => [m.id, { ...m }])), envs: {}, nextId: 10,
  };
  let revision = 1; const undo = []; const redo = []; let lastCo = { key: null, at: 0 };
  const can = () => ({ canUndo: undo.length > 0, canRedo: redo.length > 0 });
  const fmtCh = (f) => ({ mono: 1, stereo: 2, '3.0': 3, '4.0': 4, '5.1': 6, '7.1': 8, '5.1.4': 10, '7.1.4': 12 }[f] ?? Number(String(f).replace('n', '')) ?? 1);
  const trackOf = (id) => tracks().find((t) => t.id === id);
  const tracks = () => {
    const ids = st.inputs.map((i) => i.id);
    for (const id of ids) if (!P.order.includes(id)) P.order.push(id);
    return P.order.filter((id) => ids.includes(id)).map((id) => {
      const i = st.inputs.find((x) => x.id === id); const f = P.tflags[id] ?? {};
      const t = { id, name: i.name ?? i.label, format: i.format ?? 'mono', nmosId: i.nmosId, groupId: f.groupId ?? P.groups[0].id, mute: !!f.mute, solo: !!f.solo, expanded: !!f.expanded && (i.format ?? 'mono') !== 'mono', folded: !!f.folded };
      if (f.color) t.color = f.color; if (f.height) t.height = f.height;
      return t;
    });
  };
  const data = () => ({ groups: P.groups, tracks: tracks(), takes: Object.values(P.takes), clips: Object.values(P.clips).sort((a, b) => a.start - b.start || a.id.localeCompare(b.id)), markers: Object.values(P.markers).sort((a, b) => a.t - b.t || a.id.localeCompare(b.id)), envs: Object.values(P.envs) });
  const snap = () => clone({ groups: P.groups, tflags: P.tflags, order: P.order, takes: P.takes, clips: P.clips, markers: P.markers, envs: P.envs, nextId: P.nextId });
  const load = (s) => { Object.assign(P, clone(s)); };
  const nid = (p) => `${p}${++P.nextId}`;
  const coll = (b, a, key) => {
    const up = [], rm = [];
    for (const [k, v] of Object.entries(a)) if (!eq(b[k], v)) up.push(v);
    for (const k of Object.keys(b)) if (!(k in a)) rm.push(k);
    return { upsert: up, remove: rm };
  };
  const delta = (b, a) => {
    const d = {};
    const arr = (o) => Object.fromEntries(o.map((x) => [x.id, x]));
    const put = (k, c) => { if (c.upsert.length || c.remove.length) d[k] = c; };
    put('groups', coll(arr(b.groups), arr(a.groups))); put('clips', coll(b.clips, a.clips)); put('markers', coll(b.markers, a.markers)); put('envs', coll(b.envs, a.envs)); put('takes', coll(b.takes, a.takes));
    const tb = b.tracksView, ta = a.tracksView; put('tracks', coll(arr(tb), arr(ta)));
    const o = {};
    if (!eq(b.groups.map((g) => g.id), a.groups.map((g) => g.id))) o.groups = a.groups.map((g) => g.id);
    if (!eq(tb.map((t) => t.id), ta.map((t) => t.id))) o.tracks = ta.map((t) => t.id);
    if (o.groups || o.tracks) d.order = o;
    return d;
  };
  const view = () => ({ ...snap(), tracksView: clone(tracks()), groups: clone(P.groups) });
  const show = () => st.mode === 'show';
  const liveClips = () => (st.recording ? st.inputs.filter((i) => i.armed && (i.connection.state === 'connected' || i.connection.state === 'no_signal')).map((i) => ({
    id: `live-${st.recording.takeId}-${i.id}`, trackId: i.id, takeId: st.recording.takeId, start: st.recording.startIndex, dur: Math.round((Date.now() - st.recStart) / 1000 * SR), srcOffset: 0, gainDb: 0,
    refAlign: st.recording.startIndex, chOffset: new Array(i.channels).fill(0), fadeIn: 0, fadeOut: 0, fadeInShape: 'linear', fadeOutShape: 'linear', live: true })) : []);
  const full = () => ({ format: 'arec-project', version: 1, nextId: P.nextId, revision, ...can(), ...(() => { const d = data(); return { ...d, clips: [...d.clips, ...liveClips()] }; })() });

  const takeOf = (id) => st.takes.find((t) => t.id === id);
  const rows = (c) => { const n = c.fmt ? fmtCh(c.fmt) : fmtCh((trackOf(c.trackId) ?? { format: 'mono' }).format); return Array.from({ length: n }, (_, k) => k).filter((k) => !(c.chTaken ?? []).includes(k)); };
  const get = (id) => { if (String(id).startsWith('live-')) throw new Fail(409, 'clip_recording'); const c = P.clips[id]; if (!c) throw new Fail(404, 'not_found'); return c; };
  const groupOf = (c) => (trackOf(c.trackId) ?? {}).groupId;
  const expand = (ids, level) => {
    if (!ids || !ids.length) throw new Fail(400, 'invalid_request', 'clipIds must not be empty');
    const out = new Set();
    for (const id of ids) {
      const c = get(id); out.add(id);
      if (level === 'group') for (const o of Object.values(P.clips)) if (o.takeId === c.takeId && groupOf(o) === groupOf(c) && o.start < c.start + c.dur && o.start + o.dur > c.start) out.add(o.id);
    }
    return [...out];
  };
  const mk = (c, patch) => ({ ...clone(c), id: nid('clip'), ...patch });
  const splitOut = (a, b, filter) => {
    const mids = [];
    for (const o of Object.values(P.clips).filter((c) => filter(c) && c.start + c.dur > a + EPS && c.start < b - EPS)) {
      const ia = a <= o.start + EPS ? o.start : a, ib = b >= o.start + o.dur - EPS ? o.start + o.dur : b;
      const spans = []; if (o.start < ia) spans.push([o.start, ia, false]); spans.push([ia, ib, true]); if (ib < o.start + o.dur) spans.push([ib, o.start + o.dur, false]);
      spans.forEach(([s, e, mid], i) => {
        const piece = i === 0 ? o : mk(o, {}); piece.start = s; piece.dur = e - s; piece.srcOffset = o.srcOffset + (s - o.start); P.clips[piece.id] = piece;
        if (mid) mids.push(piece.id);
      });
    }
    return mids;
  };
  const dropRule = (c, ch, to, toRow) => {
    const from = trackOf(c.trackId), tt = trackOf(to); if (!tt) return 'no track';
    const mono = ch != null || (c.fmt ?? from.format) === 'mono' || !!c.src;
    if (tt.id === from.id) return null;
    if (toRow != null) return mono && toRow < fmtCh(tt.format) ? null : 'row';
    if (mono && tt.format !== 'mono') return 'mono';
    if (!mono && tt.format !== from.format) return 'block';
    return null;
  };

  /** Führt ein Kommando aus; fn(out) verändert P und darf Fail werfen */
  function apply(fn, { lock = true, undoable = true, co = null, event = 'changed' } = {}) {
    if (lock && show()) throw new Fail(409, 'show_mode');
    const before = view(); const sb = snap(); const out = { created: [] };
    try { fn(out); } catch (e) { load(sb); throw e; }
    const after = view(); const d = delta(before, after);
    if (!Object.keys(d).length) return { revision, ...can(), changed: false, created: [], delta: {}, ...(out.removed ? { removed: out.removed } : {}) };
    // Überlappung für geänderte Clips (nicht für den Überschreib-Schnitt)
    for (const c of d.clips?.upsert ?? []) for (const o of Object.values(P.clips)) {
      if (o.id === c.id || o.trackId !== c.trackId) continue;
      if (o.start < c.start + c.dur - EPS && o.start + o.dur > c.start + EPS && rows(o).some((r) => rows(c).includes(r))) { load(sb); throw new Fail(409, 'target_busy'); }
    }
    if (undoable) {
      const now = Date.now();
      if (!(co && lastCo.key === co && now - lastCo.at < 1000)) undo.push(sb);
      lastCo = { key: co, at: now }; redo.length = 0;
    }
    revision++;
    const res = { revision, ...can(), changed: true, created: out.created, delta: d };
    if (out.removed) res.removed = out.removed; if (out.clamped) res.clamped = true;
    bcast({ type: 'project', event, revision, ...can(), delta: d });
    return res;
  }
  function step(fromStack, toStack, event) {
    if (show()) throw new Fail(409, 'show_mode');
    if (!fromStack.length) return { revision, ...can(), changed: false, created: [], delta: {} };
    const before = view(); toStack.push(snap()); load(fromStack.pop()); const d = delta(before, view()); revision++;
    bcast({ type: 'project', event, revision, ...can(), delta: d });
    return { revision, ...can(), changed: true, created: [], delta: d };
  }
  /** Ein Take ist fertig: Clips je Slot auf die Spur legen (kein Undo-Schritt) */
  function placeTake(t) {
    const before = view();
    for (const s of t.slots) {
      if (!trackOf(s.id)) continue;
      const id = nid('clip');
      P.clips[id] = { id, trackId: s.id, takeId: t.id, start: t.startIndex, dur: t.frames, srcOffset: 0, gainDb: 0, refAlign: t.startIndex, chOffset: new Array(s.ch).fill(0), fadeIn: 0, fadeOut: 0, fadeInShape: 'linear', fadeOutShape: 'linear' };
    }
    const d = delta(before, view()); if (Object.keys(d).length) { revision++; bcast({ type: 'project', event: 'system', revision, ...can(), delta: d }); }
  }

  function forgetTake(id) {
    const before = view(); for (const c of Object.values(P.clips)) if (c.takeId === id) delete P.clips[c.id]; delete P.takes[id];
    const d = delta(before, view()); if (Object.keys(d).length) { revision++; bcast({ type: 'project', event: 'system', revision, ...can(), delta: d }); }
  }
  const ops = {
    split: (b, o) => { for (const id of expand(b.clipIds, b.level)) { const c = P.clips[id]; if (c.start + EPS < b.at && b.at + EPS < c.start + c.dur) { const r = mk(c, { start: b.at, srcOffset: c.srcOffset + (b.at - c.start), dur: c.start + c.dur - b.at, fadeIn: 0 }); c.dur = b.at - c.start; c.fadeOut = 0; P.clips[r.id] = r; o.created.push(r.id); } } },
    delete: (b) => { for (const id of expand(b.clipIds, b.level)) delete P.clips[id]; },
    duplicate: (b, o) => { const set = expand(b.clipIds, b.level).map((i) => P.clips[i]); const t0 = Math.min(...set.map((c) => c.start)), t1 = Math.max(...set.map((c) => c.start + c.dur)); for (const c of set) { const n = mk(c, { start: c.start + (t1 - t0), refAlign: c.refAlign + (t1 - t0) }); P.clips[n.id] = n; o.created.push(n.id); } },
    move: (b, o) => {
      const set = expand(b.clipIds, b.level); const min = Math.min(...set.map((i) => P.clips[i].start)); const d = Math.max(b.delta, -min); o.clamped = d !== b.delta;
      for (const id of set) { const c = P.clips[id]; if (b.copy) { const n = mk(c, { start: c.start + d }); if (b.level === 'group') n.refAlign += d; P.clips[n.id] = n; o.created.push(n.id); } else { c.start += d; if (b.level === 'group') c.refAlign += d; } }
    },
    drop: (b, o) => {
      const c = get(b.clipId); const to = trackOf(b.trackId); if (!to) throw new Fail(404, 'not_found');
      const r = dropRule(c, b.ch, b.trackId, b.toRow); if (r) throw new Fail(409, 'drop_refused', r);
      const start = Math.max(0, b.start);
      if (b.trackId === c.trackId) { c.start = start; return; }
      if (b.copy) { const n = mk(c, { trackId: b.trackId, start, refAlign: start - c.srcOffset, chOffset: new Array(fmtCh(to.format)).fill(0), chTaken: [] }); P.clips[n.id] = n; o.created.push(n.id); }
      else { c.trackId = b.trackId; c.start = start; c.refAlign = start - c.srcOffset; c.chOffset = new Array(fmtCh(to.format)).fill(0); }
    },
    trim: (b, o) => {
      const set = expand([b.clipId], b.level); const c = P.clips[b.clipId]; const tk = takeOf(c.takeId); let lo = -Infinity, hi = Infinity;
      if (b.edge === 'start') { const want = b.to - c.start; for (const id of set) { const x = P.clips[id]; lo = Math.max(lo, -x.srcOffset, -x.start); hi = Math.min(hi, x.dur - MIN); } const got = Math.min(Math.max(want, lo), Math.max(hi, lo)); o.clamped = got !== want; for (const id of set) { const x = P.clips[id]; x.start += got; x.dur -= got; x.srcOffset += got; } }
      else { const want = b.to - (c.start + c.dur); for (const id of set) { const x = P.clips[id]; lo = Math.max(lo, MIN - x.dur); if (tk) hi = Math.min(hi, tk.frames - (x.srcOffset + x.dur)); } const got = Math.min(Math.max(want, lo), Math.max(hi, lo)); o.clamped = got !== want; for (const id of set) P.clips[id].dur += got; }
    },
    patch: (b) => { for (const id of expand(b.clipIds, b.level)) { const c = P.clips[id]; const p = b.patch; if ('gainDb' in p) { if (p.gainDb < -48 || p.gainDb > 12) throw new Fail(400, 'invalid_request'); c.gainDb = p.gainDb; } if ('muted' in p) c.muted = p.muted || undefined; if ('bad' in p) { if (p.bad === null) delete c.bad; else c.bad = p.bad; } if ('color' in p) { if (p.color === null) delete c.color; else c.color = p.color; } for (const k of ['fadeIn', 'fadeOut', 'fadeInShape', 'fadeOutShape', 'chOffset']) if (k in p) c[k] = p[k]; c.fadeIn = Math.min(c.fadeIn, c.dur / 2 | 0); c.fadeOut = Math.min(c.fadeOut, c.dur / 2 | 0); } },
    paste: (b, o) => {
      const use = b.clips.filter((c) => trackOf(c.trackId)); if (!use.length) throw new Fail(404, 'not_found'); const t0 = Math.min(...use.map((c) => c.start)); const sh = b.at - t0;
      for (const c of use) { const n = { ...clone(c), id: nid('clip'), start: c.start + sh, refAlign: c.refAlign + sh }; delete n.live; P.clips[n.id] = n; o.created.push(n.id); }
    },
  };
  const range = (b, o) => {
    if (b.a < 0 || b.b <= b.a) throw new Fail(400, 'invalid_request');
    const f = (c) => !b.trackIds || b.trackIds.includes(c.trackId);
    const pieces = () => Object.values(P.clips).filter((c) => f(c) && c.start + c.dur > b.a + EPS && c.start < b.b - EPS).map((c) => { const ia = Math.max(b.a, c.start), ib = Math.min(b.b, c.start + c.dur); return { ...clone(c), start: ia, dur: ib - ia, srcOffset: c.srcOffset + (ia - c.start) }; });
    if (b.op === 'copy') { o.removed = pieces(); return; }
    if (b.op === 'duplicate') { for (const c of pieces()) { c.id = nid('clip'); c.start += b.b - b.a; P.clips[c.id] = c; o.created.push(c.id); } return; }
    const mids = splitOut(b.a, b.b, f);
    for (const id of mids) {
      if (b.op === 'delete' || b.op === 'cut') { if (b.op === 'cut') (o.removed ??= []).push(clone(P.clips[id])); delete P.clips[id]; }
      else if (b.op === 'mute') { P.clips[id].muted = true; o.created.push(id); }
      else if (b.op === 'normalize') { if (st.noAudio) throw new Fail(409, 'audio_unavailable'); P.clips[id].gainDb = -3.5; delete P.clips[id].muted; o.created.push(id); }
    }
  };

  /** Anfragen; true = behandelt */
  function handle(m, r, b, res, json, err) {
    let mm;
    try {
      if (r === '/project' && m === 'GET') { json(res, 200, full()); return true; }
      if (!r.startsWith('/project/') && !(/^\/takes\/[\w-]+\/peaks$/.test(r))) return false;
      if (r === '/project/undo' && m === 'POST') { json(res, 200, step(undo, redo, 'undo')); return true; }
      if (r === '/project/redo' && m === 'POST') { json(res, 200, step(redo, undo, 'redo')); return true; }
      const co = typeof b.coalesce === 'string' ? b.coalesce : null; if (b && 'coalesce' in b) delete b.coalesce;
      const done = (o, code = 200) => json(res, code, o);
      if (r === '/project/groups' && m === 'POST') return done(apply((o) => { const id = nid('g'); P.groups.push({ id, name: b.name ?? `Gruppe ${P.groups.length + 1}`, color: b.color ?? '#3fb6a8', collapsed: false }); o.created.push(id); }), 201), true;
      if ((mm = /^\/project\/groups\/([\w-]+)$/.exec(r))) {
        const g = P.groups.find((x) => x.id === mm[1]); if (!g) throw new Fail(404, 'not_found');
        if (m === 'DELETE') return done(apply(() => { if (tracks().some((t) => t.groupId === g.id)) throw new Fail(409, 'group_not_empty'); P.groups = P.groups.filter((x) => x !== g); })), true;
        if ('collapsed' in b) return done(apply(() => { g.collapsed = !!b.collapsed; }, { lock: false, undoable: false })), true;
        return done(apply(() => { if (b.name !== undefined) { if (!String(b.name).trim()) throw new Fail(400, 'invalid_request'); g.name = String(b.name).trim(); } if (b.color) g.color = b.color; if (b.index !== undefined) { P.groups = P.groups.filter((x) => x !== g); P.groups.splice(Math.min(b.index, P.groups.length), 0, g); } }, { co })), true;
      }
      if ((mm = /^\/project\/tracks\/([\w-]+)$/.exec(r)) && m === 'PATCH') {
        const t = trackOf(mm[1]); if (!t) throw new Fail(404, 'not_found'); const f = (P.tflags[t.id] ??= {});
        const flags = ['mute', 'solo', 'expanded', 'folded'].some((k) => k in b);
        if (flags) return done(apply(() => { for (const k of ['mute', 'solo', 'expanded', 'folded']) if (k in b) f[k] = !!b[k]; }, { lock: false, undoable: false })), true;
        return done(apply(() => {
          if ('color' in b) { if (b.color === null) delete f.color; else f.color = b.color; } if ('height' in b) { if (b.height === null) delete f.height; else f.height = b.height; }
          if (b.groupId || b.index !== undefined) {
            const g = b.groupId ?? t.groupId; if (!P.groups.some((x) => x.id === g)) throw new Fail(404, 'not_found'); f.groupId = g;
            P.order = P.order.filter((x) => x !== t.id); const ing = P.order.filter((x) => (trackOf(x)?.groupId) === g);
            const at = b.index !== undefined && b.index < ing.length ? P.order.indexOf(ing[b.index]) : ing.length ? P.order.indexOf(ing[ing.length - 1]) + 1 : P.order.length; P.order.splice(at, 0, t.id);
          }
        }, { co })), true;
      }
      if ((mm = /^\/project\/clips\/(split|delete|duplicate|move|drop|trim|patch|paste)$/.exec(r)) && m === 'POST') { const op = mm[1]; b.level ??= 'block'; return done(apply((o) => ops[op](b, o), { co })), true; }
      if ((mm = /^\/project\/clips\/([\w-]+)\/sync$/.exec(r)) && m === 'POST') return done(apply(() => { const c = get(mm[1]); c.start = c.refAlign + c.srcOffset; c.chOffset = c.chOffset.map(() => 0); })), true;
      if ((mm = /^\/project\/clips\/([\w-]+)$/.exec(r))) { if (m === 'GET') { json(res, 200, { ...get(mm[1]), sources: [] }); return true; } if (m === 'PATCH') return done(apply(() => ops.patch({ clipIds: [mm[1]], level: 'block', patch: b }), { co })), true; }
      if (r === '/project/range' && m === 'POST') return done(apply((o) => range(b, o), { co })), true;
      if (r === '/project/envs' && m === 'PUT') return done(apply((o) => {
        if (b.a < 0 || b.b <= b.a) throw new Fail(400, 'invalid_request');
        let e = Object.values(P.envs).find((x) => x.a === b.a && x.b === b.b); if (!e) { e = { id: nid('env'), a: b.a, b: b.b, gainDb: 0, fadeIn: 0, fadeOut: 0, inShape: 'linear', outShape: 'linear' }; P.envs[e.id] = e; o.created.push(e.id); }
        for (const k of ['gainDb', 'fadeIn', 'fadeOut', 'inShape', 'outShape']) if (k in b) e[k] = b[k];
      }, { co })), true;
      if ((mm = /^\/project\/envs\/([\w-]+)$/.exec(r)) && m === 'DELETE') return done(apply(() => { if (!P.envs[mm[1]]) throw new Fail(404, 'not_found'); delete P.envs[mm[1]]; })), true;
      if (r === '/project/markers' && m === 'POST') return done(apply((o) => { if (!(b.t >= 0)) throw new Fail(400, 'invalid_request'); const id = nid('m'); P.markers[id] = { id, t: b.t, name: b.name ?? `Marker ${Object.keys(P.markers).length + 1}` }; o.created.push(id); }, { lock: false }), 201), true;
      if ((mm = /^\/project\/markers\/([\w-]+)$/.exec(r))) {
        const k = P.markers[mm[1]]; if (!k) throw new Fail(404, 'not_found');
        if (m === 'DELETE') return done(apply(() => { delete P.markers[k.id]; })), true;
        return done(apply(() => { if (b.name !== undefined) k.name = String(b.name).trim(); if (b.t !== undefined) k.t = b.t; }, { lock: b.t !== undefined, co })), true;
      }
      if ((mm = /^\/project\/takes\/([\w-]+)$/.exec(r)) && m === 'PATCH') return done(apply(() => { const x = (P.takes[mm[1]] ??= { id: mm[1], note: '', bad: false }); for (const k of ['name', 'note', 'bad', 'color']) if (k in b) { if (b[k] === null) delete x[k]; else x[k] = b[k]; } })), true;
      if ((mm = /^\/project\/takes\/([\w-]+)\/insert$/.exec(r)) && m === 'POST') return done(apply((o) => {
        const t = takeOf(mm[1]); if (!t) throw new Fail(409, 'take_missing'); if (!t.complete) throw new Fail(409, 'take_incomplete');
        const sl = t.slots.filter((s) => trackOf(s.id) && (!b.trackIds || b.trackIds.includes(s.id))); if (!sl.length) throw new Fail(409, 'tracks_missing');
        for (const s of sl) { const id = nid('clip'); P.clips[id] = { id, trackId: s.id, takeId: t.id, start: b.at, dur: t.frames, srcOffset: 0, gainDb: 0, refAlign: b.at, chOffset: new Array(s.ch).fill(0), fadeIn: 0, fadeOut: 0, fadeInShape: 'linear', fadeOutShape: 'linear' }; o.created.push(id); }
      })), true;
      if ((mm = /^\/project\/takes\/([\w-]+)\/remove$/.exec(r)) && m === 'POST') return done(apply(() => { for (const c of Object.values(P.clips)) if (c.takeId === mm[1]) delete P.clips[c.id]; })), true;
      if ((mm = /^\/takes\/([\w-]+)\/peaks$/.exec(r)) && m === 'GET') return false;
      return false;
    } catch (e) { if (e instanceof Fail) { err(res, e.status, e.code, e.message); return true; } throw e; }
  }
  return { handle, placeTake, forgetTake, P, full, undo, redo, revisionNow: () => revision, Fail };
}
module.exports = { createProject };
