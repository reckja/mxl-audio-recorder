import { useSyncExternalStore, type Dispatch } from 'react';
import type { Action } from '../store';
import type { State } from '../types';
import { api, ApiError, probeBackend, type BeInput, type BeLive, type BeRecording, type BeState, type BeStatus, type BeTake } from './api';
import { errMsg, SOON_TOAST } from './messages';
import { openWs, type WsStatus } from './ws';

/** Live-Modus (SPECIFICATION.md 13.2): eigene Schicht zwischen Oberfläche und Backend. Der Demo-Code bleibt unberührt; im Live-Modus
 *  werden Aktionen der Oberfläche hier abgefangen und an das Backend geschickt, der Zustand kommt vom Server zurück (live_state). */

export interface LiveSnap {
  conn: WsStatus; version: string | null; engine: BeState['engine'] | null; status: BeStatus | null;
  takes: BeTake[]; takesLoaded: boolean; gapEvents: number; gapFrames: number; lives: Record<string, BeLive | null>;
}
let snap: LiveSnap = { conn: 'connecting', version: null, engine: null, status: null, takes: [], takesLoaded: false, gapEvents: 0, gapFrames: 0, lives: {} };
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
  if (r) { liveOn = true; snap = { ...snap, version: r.version }; }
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
const push = () => { const now = performance.now(); rawDispatch?.({ type: 'live_state', inputs, mode, rec, elapsed: recElapsed(now), now }); };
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
  push();
}
function upsert(i: BeInput) {
  const k = inputs.findIndex((x) => x.id === i.id);
  if (k >= 0) inputs = inputs.map((x) => (x.id === i.id ? i : x)); else inputs = [...inputs, i].sort(byNumber);
}

async function refreshTakes() {
  try { const r = await api.takes(); set({ takes: r.takes, takesLoaded: true }); } catch (e) { if (!(e instanceof ApiError && e.code === 'network')) fail(e); }
}
function addTake(t: BeTake) { set({ takes: [...snap.takes.filter((x) => x.id !== t.id), t] }); }

function onMessage(m: { type: string; [k: string]: unknown }) {
  switch (m.type) {
    case 'state': applyState(m.state as BeState); void refreshTakes(); break;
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
      if (t) { addTake(t); void refreshTakes(); }
      push(); break;
    }
    case 'mode': mode = m.mode as 'edit' | 'show'; push(); break;
    case 'meters': {
      const now = performance.now(); const ins = (m.inputs ?? {}) as Record<string, { peakDb: number[]; rmsDb: number[] }>;
      for (const [id, v] of Object.entries(ins)) liveMeters.set(id, { peak: v.peakDb ?? [], rms: v.rmsDb ?? [], at: now });
      break;
    }
    case 'status': {
      const ins = (m.inputs ?? {}) as Record<string, { live: BeLive }>;
      let structural = false;
      inputs = inputs.map((i) => { const l = ins[i.id]?.live; if (!l) return i; if (lastErr(l) !== lastErr(i.live)) structural = true; return { ...i, live: l }; });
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
  api.state().then((st) => { if (!stopped) { applyState(st); void refreshTakes(); } }).catch(() => { /* der WebSocket liefert den Zustand nach dem Aufbau */ });
  const close = openWs({
    onMessage,
    onStatus: (s) => { set({ conn: s }); if (s !== 'connected') liveMeters.clear(); },
  });
  return () => { stopped = true; close(); rawDispatch = null; };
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
  deleteTake: (id: string) => cmd(async () => { await api.deleteTake(id); set({ takes: snap.takes.filter((t) => t.id !== id) }); }),
};

// ---------------------------------------------------------------- Abfangen der Aktionen
/** Aktionen, die im Live-Modus rein lokal (Ansicht, Auswahl) bleiben */
const LOCAL = new Set<string>(['set', 'set_settings', 'set_pps', 'toast', 'select_clips', 'select_clip', 'select_rect', 'select_marker', 'select_track', 'set_selection',
  'confirm_open', 'confirm_close', 'seek', 'goto', 'track_height', 'undo', 'redo', 'live_state']);
const LOCAL_TRACK_PATCH = new Set(['color', 'height']);

/** Umhüllt den Reducer-Dispatch: Backend-Aktionen gehen ans Backend, rein lokale Aktionen an den Reducer, alles andere wird
 *  mit dem Hinweis "folgt in einer späteren Version" abgelehnt (nie stillschweigend so tun als ob). */
export function makeLiveDispatch(raw: Dispatch<Action>, get: () => State): Dispatch<Action> {
  const soon = () => raw({ type: 'toast', msg: SOON_TOAST });
  return (a: Action) => {
    const s = get();
    if (LOCAL.has(a.type)) { raw(a); return; }
    switch (a.type) {
      case 'record': if (!s.recording) void liveCmd.record(); return;
      case 'stop':
        if (s.recording) { if (recSeenAt && performance.now() - recSeenAt < 1000) return; void liveCmd.stop(); } else raw(a);
        return;
      case 'set_mode': raw({ type: 'confirm_close' }); void liveCmd.setMode(a.mode); return;
      case 'arm_all': case 'group_flag':
        if (a.type === 'group_flag' && a.flag !== 'armed') { if (a.flag === 'collapsed') raw(a); else soon(); return; }
        if (s.recording) { raw(a); return; } // Scharfschalten während der Aufnahme bleibt gesperrt (Prototyp-Regel)
        void liveCmd.armAll(!(s.tracks.length > 0 && s.tracks.every((t) => t.armed))); return;
      case 'track_flag':
        if (a.flag === 'expanded' || a.flag === 'folded') { raw(a); return; }
        if (a.flag === 'armed') {
          if (s.recording) { raw(a); return; }
          const tr = s.tracks.find((t) => t.id === a.id); if (tr) void liveCmd.setArmed(a.id, !tr.armed); return;
        }
        soon(); return;
      case 'update_track': {
        const { name, ...rest } = a.patch;
        const other = Object.keys(rest);
        if (other.some((k) => !LOCAL_TRACK_PATCH.has(k))) { soon(); return; }
        if (typeof name === 'string') void liveCmd.rename(a.id, name);
        if (other.length) raw({ ...a, patch: rest });
        return;
      }
      case 'update_group': if (Object.keys(a.patch).every((k) => k === 'color')) raw(a); else soon(); return;
      default: soon();
    }
  };
}
