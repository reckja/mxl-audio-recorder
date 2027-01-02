import { useSyncExternalStore, type Dispatch } from 'react';
import type { Action } from '../store';
import { FORMAT_CH, type State } from '../types';
import { api, ApiError, type BeOutcome, probeBackend, type BeExport, type BeInput, type BeLive, type BeRecording, type BeRing, type BeRingStatus, type BeState, type BeStatus, type BeTake, type BeThruLive } from './api';
import { closeMonitor, setMonitor, type MonSel } from './monitor';
import { errMsg, SOON_TOAST } from './messages';
import { openWs, type WsStatus } from './ws';
import { handleEdit } from './edit';
import { applyOutcome, buildView, clearLive, noteOrigin, resetProject, setProject, toUi } from './project';

/** Live-Modus (SPECIFICATION.md 13.2): eigene Schicht zwischen Oberfläche und Backend. Der Demo-Code bleibt unberührt; im Live-Modus
 *  werden Aktionen der Oberfläche hier abgefangen und an das Backend geschickt, der Zustand kommt vom Server zurück (live_state). */

export interface LiveSnap {
  conn: WsStatus; version: string | null; engine: BeState['engine'] | null; status: BeStatus | null;
  takes: BeTake[]; takesLoaded: boolean; gapEvents: number; gapFrames: number; lives: Record<string, BeLive | null>; ring: BeRing | null; exports: BeExport[]; canUndo: boolean; canRedo: boolean; projectLoaded: boolean;
}
let snap: LiveSnap = { conn: 'connecting', version: null, engine: null, status: null, takes: [], takesLoaded: false, gapEvents: 0, gapFrames: 0, lives: {}, ring: null, exports: [], canUndo: false, canRedo: false, projectLoaded: false };
const subs = new Set<() => void>();
const set = (p: Partial<LiveSnap>) => { snap = { ...snap, ...p }; subs.forEach((f) => f()); };
export const useLive = (): LiveSnap => useSyncExternalStore((l) => { subs.add(l); return () => { subs.delete(l); }; }, () => snap);

let liveOn = false;
/** Live-Modus aktiv (nach detectLive; gilt bis zum Neuladen) */
export const isLive = () => liveOn;
/** Fragt das Backend auf demselben Origin; `?demo` erzwingt den Demo-Modus */
export async function detectLive(): Promise<boolean> {
  if (typeof location !== 'undefined' && new URLSearchParams(location.search).has('demo')) return false;
  const r = await probeBackend();
  if (r) { liveOn = true; snap = { ...snap, version: r.version || null }; }
  return liveOn;
}

/** Pegel je Eingang (dBFS je Kanal, 20 Hz), veränderlich und ohne React: die Meter lesen sie im Animationsframe */
export const liveMeters = new Map<string, { peak: number[]; rms: number[]; at: number }>();

// ---------------------------------------------------------------- Zustand des Servers
let rawDispatch: Dispatch<Action> | null = null;
let inputs: BeInput[] = [];
let mode: 'edit' | 'show' = 'edit';
let rec: BeRecording | null = null;
let recBase = 0, recBaseAt = 0; // Aufnahmezeit (s) und lokale Zeit (ms) des letzten Abgleichs
let recSeenAt = 0; // lokale Zeit, als der Start beobachtet wurde (0 = schon beim Laden aktiv)
const SR = 48000;
const recElapsed = (now: number) => (rec ? Math.max(0, recBase + (now - recBaseAt) / 1000) : 0);

const byNumber = (a: BeInput, b: BeInput) => a.number - b.number;
const push = () => {
  const now = performance.now();
  if (rec) noteOrigin(rec.startIndex);
  const view = buildView(snap.takes, inputs);
  if (view && (view.canUndo !== snap.canUndo || view.canRedo !== snap.canRedo || !snap.projectLoaded)) set({ canUndo: view.canUndo, canRedo: view.canRedo, projectLoaded: true });
  rawDispatch?.({ type: 'live_state', inputs, mode, rec, elapsed: recElapsed(now), now, view, recStart: rec ? Math.max(0, toUi(rec.startIndex)) : 0 });
};
/** Der Serverzustand gilt wieder (verwirft lokale Vorschauen, z. B. nach einem abgelehnten Kommando) */
export const resync = () => push();
export const getTakes = () => snap.takes;
export { toast };
/** Projekt neu laden (Start, Wiederverbinden, Lücke in der Revision, Aufnahmestart für die virtuellen Clips) */
let loading: Promise<void> | null = null;
let loadAgain = false;
export function loadProject(): Promise<void> {
  // Läuft schon eine Anfrage, könnte ihre Antwort älter sein als die Änderung, die zum neuen Aufruf führt: danach noch einmal laden
  if (loading) { loadAgain = true; return loading; }
  loading = api.project().then((p) => { setProject(p); push(); }).catch((e) => { if (!(e instanceof ApiError && (e.code === 'network' || e.status === 404))) fail(e); }).finally(() => {
    loading = null;
    if (loadAgain) { loadAgain = false; void loadProject(); }
  });
  return loading;
}
/** Ein Kommando der Projekt-API: die Antwort wird angewendet (Revision geprüft), danach `after`; bei Fehler Meldung und Serverzustand */
export async function runCmd(f: () => Promise<BeOutcome>, after?: (o: BeOutcome) => void): Promise<void> {
  try {
    const o = await f();
    if (!applyOutcome(o)) await loadProject(); else push();
    after?.(o);
  } catch (e) { fail(e); push(); }
}
const lastErr = (l: BeInput['live']) => !!l?.lastError;
const toast = (msg: string, ms = 5000) => rawDispatch?.({ type: 'toast', msg, ms });
const fail = (e: unknown) => toast(errMsg(e));

function setRec(r: BeRecording | null, now = performance.now()) {
  if (r && !rec) { recBase = 0; recBaseAt = now; recSeenAt = firstState ? now : 0; }
  rec = r;
}
let firstState = false;
function lives(): Record<string, BeLive | null> { return Object.fromEntries(inputs.map((i) => [i.id, i.live])); }
function sumGaps() { let e = 0, f = 0; for (const i of inputs) { e += i.live?.gapEvents ?? 0; f += i.live?.gapFrames ?? 0; } return { gapEvents: e, gapFrames: f }; }

function applyState(st: BeState) {
  inputs = [...st.inputs].sort(byNumber); mode = st.mode; setRec(st.recording);
  if (st.recording) { const fr = Math.max(0, ...inputs.map((i) => i.live?.recordedFrames ?? 0)); if (fr > 0) { recBase = fr / SR; recBaseAt = performance.now(); } }
  firstState = true;
  set({ version: st.version, engine: st.engine, status: st.status, lives: lives(), ...sumGaps() });
  if (st.ring) setRing(st.ring);
  push();
}
/** Einstellung der Ringaufnahme: Anzeige im Dialog kommt aus den Einstellungen der Oberfläche, der Wert gehört dem Backend */
function setRing(r: BeRing) {
  set({ ring: r });
  rawDispatch?.({ type: 'set_settings', patch: { ring: r.config, bitDepth: 32 } });
}
function mergeRingStatus(st: BeRingStatus) { if (snap.ring) set({ ring: { ...snap.ring, status: st } }); }
function upsert(i: BeInput) {
  const k = inputs.findIndex((x) => x.id === i.id);
  if (k >= 0) inputs = inputs.map((x) => (x.id === i.id ? i : x)); else inputs = [...inputs, i].sort(byNumber);
}

async function refreshExports() {
  try { set({ exports: (await api.exports()).exports }); } catch (e) { if (!(e instanceof ApiError && (e.code === 'network' || e.status === 404))) fail(e); }
}
function upsertExport(j: BeExport) {
  if (j.state === 'deleted') { set({ exports: snap.exports.filter((x) => x.id !== j.id) }); return; }
  set({ exports: snap.exports.some((x) => x.id === j.id) ? snap.exports.map((x) => (x.id === j.id ? j : x)) : [...snap.exports, j] });
}
async function refreshTakes() {
  try { const r = await api.takes(); set({ takes: r.takes, takesLoaded: true }); push(); } catch (e) { if (!(e instanceof ApiError && e.code === 'network')) fail(e); }
}
function addTake(t: BeTake) { set({ takes: [...snap.takes.filter((x) => x.id !== t.id), t] }); push(); }

function onMessage(m: { type: string; [k: string]: unknown }) {
  switch (m.type) {
    case 'state': applyState(m.state as BeState); void refreshTakes(); void refreshExports(); void loadProject(); break;
    case 'project': { const ok = m.event !== 'replaced' && applyOutcome(m as never); if (ok) push(); else void loadProject(); break; }
    case 'export': if (m.job) upsertExport(m.job as BeExport); break;
    case 'input': {
      const i = m.input as BeInput | null; const ev = m.event as string;
      if (ev === 'removed' || !i) { inputs = inputs.filter((x) => x.id !== (m.id as string)); liveMeters.delete(m.id as string); } else {
        upsert(i);
      }
      set({ lives: lives(), ...sumGaps() }); push(); break;
    }
    case 'recording': {
      const r = m.recording as BeRecording | null; const t = m.take as BeTake | null;
      setRec(r);
      if (r) void loadProject(); else clearLive();
      if (t) { addTake(t); void refreshTakes(); }
      push(); break;
    }
    case 'mode': mode = m.mode as 'edit' | 'show'; push(); break;
    case 'ring': if (m.ring) setRing(m.ring as BeRing); break;
    case 'meters': {
      const now = performance.now(); const ins = (m.inputs ?? {}) as Record<string, { peakDb: number[]; rmsDb: number[] }>;
      for (const [id, v] of Object.entries(ins)) liveMeters.set(id, { peak: v.peakDb ?? [], rms: v.rmsDb ?? [], at: now });
      break;
    }
    case 'status': {
      const ins = (m.inputs ?? {}) as Record<string, { live: BeLive; thruLive?: BeThruLive | null }>;
      let structural = false;
      inputs = inputs.map((i) => {
        const l = ins[i.id]?.live; if (!l) return i;
        if (lastErr(l) !== lastErr(i.live)) structural = true;
        const tl = ins[i.id].thruLive; const tlNew = tl === undefined ? i.thruLive : tl;
        if ((tlNew?.active ?? false) !== (i.thruLive?.active ?? false) || (tlNew?.lastError ?? null) !== (i.thruLive?.lastError ?? null)) structural = true;
        return { ...i, live: l, thruLive: tlNew };
      });
      if (m.ring) mergeRingStatus(m.ring as BeRingStatus);
      if (rec) { const fr = Math.max(0, ...Object.values(ins).map((v) => v.live?.recordedFrames ?? 0)); if (fr > 0) { recBase = fr / SR; recBaseAt = performance.now(); } }
      set({ status: m.status as BeStatus, lives: lives(), ...sumGaps() });
      if (structural || rec) push();
      break;
    }
  }
}

/** Startet Zustand (GET /state) und WebSocket; gibt die Stop-Funktion zurück */
export function startLive(raw: Dispatch<Action>): () => void {
  rawDispatch = raw;
  let stopped = false;
  let close: () => void = () => {}; let checking = false;
  // Erst der Zustand (ein 401 fragt hier nach dem Token), dann der WebSocket mit dem Token als Unterprotokoll
  void api.state().then((st) => { if (!stopped) { applyState(st); void refreshTakes(); void loadProject(); } }).catch(() => { /* der WebSocket liefert den Zustand nach dem Aufbau */ }).then(() => {
    if (stopped) return;
    close = openWs({
      onMessage,
      onStatus: (s) => { set({ conn: s }); if (s !== 'connected') liveMeters.clear(); },
      // Der Browser meldet bei 401 nur "geschlossen": mit einer REST-Anfrage prüfen, ob das Token fehlt oder abgelehnt wurde
      onRejected: () => { if (checking) return; checking = true; void api.state().catch(() => {}).finally(() => { checking = false; }); },
    });
  });
  return () => { stopped = true; close(); closeMonitor(); rawDispatch = null; resetProject(); };
}

// ---------------------------------------------------------------- Befehle (Oberfläche -> Backend)
const cmd = async (f: () => Promise<void>) => { try { await f(); } catch (e) { fail(e); } };
export const liveCmd = {
  createInput: () => cmd(async () => { const i = await api.createInput(); upsert(i); push(); toast(`Spur erstellt: Receiver „${i.label}“, jetzt per NMOS (IS-05) verbinden`, 4000); }),
  deleteInput: (id: string) => cmd(async () => { await api.deleteInput(id); inputs = inputs.filter((x) => x.id !== id); liveMeters.delete(id); set({ lives: lives(), ...sumGaps() }); push(); }),
  rename: (id: string, name: string) => cmd(async () => { upsert(await api.patchInput(id, { name })); push(); }),
  setArmed: (id: string, armed: boolean) => cmd(async () => { upsert(await api.patchInput(id, { armed })); push(); }),
  armAll: (armed: boolean) => cmd(async () => {
    const r = await api.armAll(armed);
    inputs = (await api.inputs()).inputs.sort(byNumber); push();
    if (armed && r.unconnected > 0) toast(`Alle scharf: ${r.unconnected} ${r.unconnected === 1 ? 'Spur ist' : 'Spuren sind'} nicht verbunden (Aufnahme startet trotzdem)`, 4000);
  }),
  setMode: (m: 'edit' | 'show') => cmd(async () => { mode = (await api.setMode(m)).mode; push(); }),
  record: () => cmd(async () => { const r = await api.record(); setRec(r.recording); push(); }),
  stop: () => cmd(async () => { const r = await api.stop(); setRec(null); addTake(r.take); push(); void refreshTakes(); }),
  setThru: (id: string, thru: boolean) => cmd(async () => { upsert(await api.patchInput(id, { thru })); push(); }),
  putRing: (patch: Partial<BeRing['config']>) => cmd(async () => {
    try { setRing(await api.putRing(patch)); } catch (e) { try { setRing(await api.ring()); } catch { /* */ } throw e; } // abgelehnt: die Anzeige zeigt wieder den Stand des Backends
  }),
  createExport: async (body: Record<string, unknown>): Promise<boolean> => { try { upsertExport(await api.createExport(body)); return true; } catch (e) { fail(e); return false; } },
  cancelExport: (id: string) => cmd(async () => { upsertExport(await api.cancelExport(id)); }),
  deleteExport: (id: string) => cmd(async () => { await api.deleteExport(id); upsertExport({ id, state: 'deleted' } as BeExport); }),
  setGood: (id: string, good: boolean) => cmd(async () => { addTake(await api.patchTake(id, { good })); }),
  deleteTake: (id: string) => cmd(async () => { await api.deleteTake(id); set({ takes: snap.takes.filter((t) => t.id !== id) }); }),
};

// ---------------------------------------------------------------- Mithören
let goodListen: State['listen'] = {};
/** Kanalwahl der Oberfläche als Auswahl des Backends: sind alle Kanäle einer Spur gewählt, ein Eintrag für den Block, sonst je Kanal (1-basiert) */
export function selectOf(s: State, listen: State['listen']): MonSel[] {
  const by = new Map<string, Set<number>>();
  for (const k of Object.keys(listen)) { const [tid, ch] = k.split('~'); if (!by.has(tid)) by.set(tid, new Set()); by.get(tid)!.add(Number(ch)); }
  const out: MonSel[] = [];
  for (const tr of s.tracks) {
    const chs = by.get(tr.id); if (!chs) continue;
    const n = FORMAT_CH[tr.format].length;
    if (chs.size >= n) out.push({ input: tr.id }); else for (const c of [...chs].sort((x, y) => x - y)) out.push({ input: tr.id, channel: c + 1 });
  }
  return out;
}
function applyListen(raw: Dispatch<Action>, s: State, listen: State['listen']) {
  setMonitor(selectOf(s, listen), {
    ok: () => { goodListen = listen; },
    fail: (e) => { raw({ type: 'set', patch: { listen: goodListen } }); toast(errMsg(e)); },
  });
}

// ---------------------------------------------------------------- Abfangen der Aktionen
/** Aktionen, die im Live-Modus rein lokal (Ansicht, Auswahl) bleiben */
const LOCAL = new Set<string>(['set', 'set_settings', 'set_pps', 'toast', 'select_clips', 'select_clip', 'select_rect', 'select_marker', 'select_track', 'set_selection',
  'confirm_open', 'confirm_close', 'seek', 'goto', 'live_state', 'clip_edit']);
const LOCAL_TRACK_PATCH = new Set(['color', 'height']);

/** Umhüllt den Reducer-Dispatch: Backend-Aktionen gehen ans Backend, rein lokale Aktionen an den Reducer, alles andere wird
 *  mit dem Hinweis "folgt in einer späteren Version" abgelehnt (nie stillschweigend so tun als ob). */
export function makeLiveDispatch(raw: Dispatch<Action>, get: () => State): Dispatch<Action> {
  const soon = () => raw({ type: 'toast', msg: SOON_TOAST });
  // Mehrere Aktionen im selben Ereignis (Menü: erst Auswahl, dann Befehl): der Reducer hat die Auswahl noch nicht übernommen, sie gilt aber schon
  let pendingSel: string[] | null = null;
  return (a: Action) => {
    let s = get();
    if (pendingSel) s = { ...s, selClips: pendingSel };
    if (a.type === 'select_clips' && !a.additive) { pendingSel = a.ids; setTimeout(() => { pendingSel = null; }, 0); }
    if (handleEdit(a, s, raw)) return;
    if (LOCAL.has(a.type)) { raw(a); return; }
    switch (a.type) {
      case 'record': if (!s.recording) void liveCmd.record(); return;
      case 'stop':
        if (s.recording) { if (recSeenAt && performance.now() - recSeenAt < 1000) return; void liveCmd.stop(); } else raw(a);
        return;
      case 'set_mode': raw({ type: 'confirm_close' }); void liveCmd.setMode(a.mode); return;
      case 'arm_all': case 'group_flag':
        if (s.recording) { raw(a); return; } // Scharfschalten während der Aufnahme bleibt gesperrt (Prototyp-Regel)
        void liveCmd.armAll(!(s.tracks.length > 0 && s.tracks.every((t) => t.armed))); return;
      case 'track_flag':
        if (a.flag === 'armed') {
          if (s.recording) { raw(a); return; }
          const tr = s.tracks.find((t) => t.id === a.id); if (tr) void liveCmd.setArmed(a.id, !tr.armed); return;
        }
        if (a.flag === 'thru') { const tr = s.tracks.find((t) => t.id === a.id); if (tr) void liveCmd.setThru(a.id, !tr.thru); return; }
        soon(); return;
      case 'update_track': {
        const { name, ...rest } = a.patch;
        const other = Object.keys(rest);
        if (other.some((k) => !LOCAL_TRACK_PATCH.has(k))) { soon(); return; }
        if (typeof name === 'string') void liveCmd.rename(a.id, name);
        if (other.length) raw({ ...a, patch: rest });
        return;
      }
      case 'set_ring': void liveCmd.putRing(a.patch); return;
      case 'listen_toggle': {
        const on = a.keys.every((k) => k in s.listen); const listen = { ...s.listen };
        for (const k of a.keys) { if (on) delete listen[k]; else if (!(k in listen)) listen[k] = { lvl: 0, pan: 0 }; }
        raw({ type: 'set', patch: { listen } }); applyListen(raw, s, listen); return;
      }
      case 'update_group': if (Object.keys(a.patch).every((k) => k === 'color')) raw(a); else soon(); return;
      default: soon();
    }
  };
}
