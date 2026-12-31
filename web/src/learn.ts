import { useSyncExternalStore, type Dispatch } from 'react';
import type { LearnBinding, State } from './types';
import type { Action } from './store';
import { KEY_ACTIONS, comboLabel, comboOf, getKeymap } from './keymap';
import { effLevel } from './store';
import { clock } from './clock';
import { zoomBy } from './zoomstore';
import { FORMAT_CH } from './types';
const chKeys = (s: State, tid: string) => { const tr = s.tracks.find((x) => x.id === tid); return tr ? FORMAT_CH[tr.format].map((_, i) => `${tid}~${i}`) : []; };

/**
 * Lernen für beliebige Funktionen (Edit-Mode): Lernmodus an, Bedienelement anklicken (data-learn), Taste oder MIDI drücken,
 * Zuordnung wird gespeichert. Ausführen geht immer (auch im Show-Mode), Anlegen/Ändern nur im Edit-Mode.
 * Web MIDI nur mit Feature-Erkennung und erst auf Knopfdruck (der Browser fragt dann nach der Berechtigung).
 */
const KEY = 'arec.learn.v1';
export interface LearnState { on: boolean; pending: null | { fn: string; label: string }; bindings: LearnBinding[]; midi: 'off' | 'unsupported' | 'on' | 'denied'; midiInputs: number; msg: null | { ok: boolean; t: string } }
function load(): LearnBinding[] {
  try { const o = JSON.parse(localStorage.getItem(KEY) ?? 'null'); if (Array.isArray(o)) return o.filter((b) => b && typeof b.fn === 'string' && typeof b.combo === 'string' && (b.kind === 'key' || b.kind === 'midi')); } catch { /* ignorieren */ }
  return [];
}
const hasMidi = typeof navigator !== 'undefined' && typeof (navigator as Navigator & { requestMIDIAccess?: unknown }).requestMIDIAccess === 'function';
let st: LearnState = { on: false, pending: null, bindings: load(), midi: hasMidi ? 'off' : 'unsupported', midiInputs: 0, msg: null };
const ls = new Set<() => void>();
const set = (p: Partial<LearnState>) => { st = { ...st, ...p }; try { localStorage.setItem(KEY, JSON.stringify(st.bindings)); } catch { /* ignorieren */ } ls.forEach((l) => l()); };
export const getLearn = () => st;
export const useLearn = () => useSyncExternalStore((l) => { ls.add(l); return () => { ls.delete(l); }; }, getLearn);
export const midiSupported = hasMidi;

let ctx: { get: () => State; dispatch: Dispatch<Action> } | null = null;
export const bindLearnCtx = (c: typeof ctx) => { ctx = c; };

export function startLearn() { set({ on: true, pending: null, msg: null }); }
export function stopLearn() { set({ on: false, pending: null }); }
export function pickFn(fn: string, label: string) { set({ pending: { fn, label }, msg: null }); }
export function cancelPending() { set({ pending: null }); }

/** Gleiche Funktion kann nur eine Zuordnung haben; Doppelbelegung eines Auslösers wird gemeldet und nicht übernommen */
export function assign(fn: string, label: string, kind: 'key' | 'midi', combo: string): { ok: boolean; t: string } {
  const other = st.bindings.find((b) => b.combo === combo && b.kind === kind && b.fn !== fn);
  if (other) return { ok: false, t: `${kind === 'key' ? comboLabel(combo) : combo} ist bereits belegt durch «${other.label}» (nichts geändert)` };
  if (kind === 'key') {
    const km = getKeymap(); const a = KEY_ACTIONS.find((x) => km[x.id] === combo && `act:${x.id}` !== fn);
    if (a) return { ok: false, t: `${comboLabel(combo)} ist bereits belegt durch das Tastaturkürzel «${a.label}» (nichts geändert)` };
  }
  const b: LearnBinding = { id: `${fn}`, kind, combo, fn, label };
  set({ bindings: [...st.bindings.filter((x) => x.fn !== fn), b] });
  return { ok: true, t: `«${label}» = ${kind === 'key' ? comboLabel(combo) : combo}` };
}
export function removeBinding(fn: string) { set({ bindings: st.bindings.filter((b) => b.fn !== fn), msg: { ok: true, t: 'Zuordnung gelöscht' } }); }
export function clearBindings() { set({ bindings: [], msg: { ok: true, t: 'Alle Zuordnungen gelöscht' } }); }
export const exportLearn = () => JSON.stringify({ format: 'arec-learn', version: 1, bindings: st.bindings }, null, 2);
export function importLearn(text: string): { ok: boolean; t: string } {
  let o: { format?: string; version?: number; bindings?: unknown };
  try { o = JSON.parse(text); } catch (e) { return { ok: false, t: 'Kein gültiges JSON: ' + (e as Error).message }; }
  if (!o || o.format !== 'arec-learn') return { ok: false, t: 'Kein aRec-Lern-Export (format ≠ arec-learn)' };
  if (o.version !== 1) return { ok: false, t: `Nicht unterstützte Version ${String(o.version)}` };
  if (!Array.isArray(o.bindings)) return { ok: false, t: 'bindings fehlt' };
  const list = (o.bindings as LearnBinding[]).filter((b) => b && typeof b.fn === 'string' && typeof b.combo === 'string' && typeof b.label === 'string' && (b.kind === 'key' || b.kind === 'midi'));
  const seen = new Map<string, string>();
  for (const b of list) { const k = `${b.kind}:${b.combo}`; if (seen.has(k) && seen.get(k) !== b.fn) return { ok: false, t: `Doppelt belegt in der Datei: ${b.combo}` }; seen.set(k, b.fn); }
  set({ bindings: list.map((b) => ({ id: b.fn, kind: b.kind, combo: b.combo, fn: b.fn, label: b.label })) });
  return { ok: true, t: `${list.length} Zuordnung(en) importiert` };
}

/** Label einer Funktion; leer = unbekannt */
export function labelOf(fn: string, s: State): string {
  const [k, id] = fn.split(':');
  const tr = s.tracks.find((x) => x.id === id), g = s.groups.find((x) => x.id === id);
  switch (k) {
    case 'act': return KEY_ACTIONS.find((a) => a.id === id)?.label ?? '';
    case 'stop': return 'Stop'; case 'arm_all': return 'Alle scharf'; case 'toggle_loop': return 'Loop an/aus'; case 'follow': return 'Folgen an/aus'; case 'center': return 'Mitte halten an/aus';
    case 'arm_group': return g ? `Gruppe ${g.name} scharf schalten` : '';
    case 'mute_group': return g ? `Gruppe ${g.name} stumm` : ''; case 'solo_group': return g ? `Gruppe ${g.name} solo` : ''; case 'listen_group': return g ? `Gruppe ${g.name} mithören` : '';
    case 'arm_track': return tr ? `Spur ${tr.name} scharf schalten` : ''; case 'mute_track': return tr ? `Spur ${tr.name} stumm` : ''; case 'solo_track': return tr ? `Spur ${tr.name} solo` : '';
    case 'listen_track': return tr ? `Spur ${tr.name} mithören` : ''; case 'thru_track': return tr ? `Spur ${tr.name} durchschleifen` : '';
  }
  return '';
}
/** Alle Funktionen für die Auswahlliste im Dialog */
export function allFns(s: State): { fn: string; label: string }[] {
  const out = [...KEY_ACTIONS.map((a) => ({ fn: `act:${a.id}`, label: a.label })), { fn: 'stop', label: 'Stop' }, { fn: 'arm_all', label: 'Alle scharf' }, { fn: 'toggle_loop', label: 'Loop an/aus' }];
  for (const g of s.groups) out.push({ fn: `arm_group:${g.id}`, label: labelOf(`arm_group:${g.id}`, s) });
  for (const t of s.tracks) out.push({ fn: `arm_track:${t.id}`, label: labelOf(`arm_track:${t.id}`, s) });
  return out;
}

/** Aktion ausführen (gemeinsam für Tastenkürzel-Tabelle, Lernen und MIDI) */
export function runAction(act: string, s: State, dispatch: Dispatch<Action>, single: boolean) {
  switch (act) {
    case 'play': if (s.playing || s.recording) dispatch({ type: 'stop', t: clock.t }); else dispatch({ type: 'play', now: performance.now() }); break;
    case 'record': s.recording ? dispatch({ type: 'stop', t: clock.t }) : dispatch({ type: 'record', now: performance.now(), t: clock.t }); break;
    case 'split': dispatch({ type: 'split', single }); break;
    case 'delete':
      if (s.selMarker && !s.selClips.length) dispatch({ type: 'del_marker', id: s.selMarker });
      else dispatch({ type: 'delete_clips', single });
      break;
    case 'marker': dispatch({ type: 'add_marker', t: clock.t }); break;
    case 'zoomIn': zoomBy(dispatch, 1.4); break;
    case 'zoomOut': zoomBy(dispatch, 1 / 1.4); break;
    case 'home': dispatch({ type: 'seek', t: 0, now: performance.now() }); break;
    case 'loop': dispatch({ type: 'loop_from_selection', now: performance.now() }); break;
    case 'duplicate': dispatch({ type: 'duplicate', single }); break;
    case 'copy': dispatch({ type: 'copy' }); break;
    case 'cut': dispatch({ type: 'cut', single }); break;
    case 'paste': dispatch({ type: 'paste' }); break;
    case 'undo': dispatch({ type: 'undo' }); break;
    case 'redo': dispatch({ type: 'redo' }); break;
  }
}
export function execFn(fn: string, s: State, dispatch: Dispatch<Action>) {
  const [k, id] = fn.split(':');
  const single = effLevel(s.level, false) !== 'group';
  switch (k) {
    case 'act': runAction(id, s, dispatch, single); break;
    case 'stop': dispatch({ type: 'stop', t: clock.t }); break;
    case 'arm_all': dispatch({ type: 'arm_all' }); break;
    case 'toggle_loop': dispatch({ type: 'toggle_loop', now: performance.now() }); break;
    case 'follow': dispatch({ type: 'set', patch: { follow: !s.follow } }); break;
    case 'center': dispatch({ type: 'set', patch: { center: !s.center } }); break;
    case 'arm_group': dispatch({ type: 'group_flag', id, flag: 'armed' }); break;
    case 'mute_group': dispatch({ type: 'group_flag', id, flag: 'mute' }); break;
    case 'solo_group': dispatch({ type: 'group_flag', id, flag: 'solo' }); break;
    case 'listen_group': dispatch({ type: 'listen_toggle', keys: s.tracks.filter((t) => t.groupId === id).flatMap((t) => chKeys(s, t.id)) }); break;
    case 'arm_track': dispatch({ type: 'track_flag', id, flag: 'armed' }); break;
    case 'mute_track': dispatch({ type: 'track_flag', id, flag: 'mute' }); break;
    case 'solo_track': dispatch({ type: 'track_flag', id, flag: 'solo' }); break;
    case 'thru_track': dispatch({ type: 'track_flag', id, flag: 'thru' }); break;
    case 'listen_track': dispatch({ type: 'listen_toggle', keys: chKeys(s, id) }); break;
  }
}

/** Auslöser aus einem Tastaturereignis; true = verarbeitet (Zuordnung gelernt oder Funktion ausgeführt) */
export function handleKey(e: KeyboardEvent): boolean {
  if (st.pending) {
    e.preventDefault(); e.stopPropagation(); e.stopImmediatePropagation();
    if (e.key === 'Escape') { cancelPending(); return true; }
    const c = comboOf(e); if (!c) return true;
    const r = assign(st.pending.fn, st.pending.label, 'key', c);
    set({ msg: { ok: r.ok, t: r.t } });
    if (r.ok) cancelPending();
    return true;
  }
  const c = comboOf(e); if (!c || !ctx) return false;
  const b = st.bindings.find((x) => x.kind === 'key' && x.combo === c);
  if (!b) return false;
  e.preventDefault(); e.stopPropagation();
  execFn(b.fn, ctx.get(), ctx.dispatch);
  return true;
}
export function midiMessage(data: ArrayLike<number>) {
  const [status, d1, d2] = [data[0], data[1], data[2] ?? 0];
  const type = status & 0xf0, chn = (status & 0x0f) + 1;
  let combo = '';
  if (type === 0x90 && d2 > 0) combo = `MIDI Ch${chn} Note ${d1}`;
  else if (type === 0xb0 && d2 > 0) combo = `MIDI Ch${chn} CC ${d1}`;
  else if (type === 0xc0) combo = `MIDI Ch${chn} PC ${d1}`;
  if (!combo) return;
  if (st.pending) { const r = assign(st.pending.fn, st.pending.label, 'midi', combo); set({ msg: { ok: r.ok, t: r.t } }); if (r.ok) cancelPending(); return; }
  const b = st.bindings.find((x) => x.kind === 'midi' && x.combo === combo);
  if (b && ctx) execFn(b.fn, ctx.get(), ctx.dispatch);
}
/** Web MIDI einschalten (nur wenn der Browser es kann) */
export async function enableMidi() {
  const nav = navigator as Navigator & { requestMIDIAccess?: () => Promise<{ inputs: Map<string, { onmidimessage: ((e: { data: Uint8Array | null }) => void) | null }>; onstatechange: unknown }> };
  if (!nav.requestMIDIAccess) { set({ midi: 'unsupported' }); return; }
  try {
    const acc = await nav.requestMIDIAccess();
    const attach = () => { let n = 0; acc.inputs.forEach((i) => { i.onmidimessage = (ev) => { if (ev.data) midiMessage(ev.data); }; n++; }); set({ midi: 'on', midiInputs: n }); };
    acc.onstatechange = attach; attach();
  } catch { set({ midi: 'denied' }); }
}
/** Klick im Lernmodus auf ein Bedienelement mit data-learn: Funktion merken statt ausführen */
export function installLearnClicks(getState: () => State) {
  const h = (e: Event) => {
    if (!st.on) return;
    const el = (e.target as HTMLElement | null)?.closest?.('[data-learn]') as HTMLElement | null;
    if (!el) return;
    e.preventDefault(); e.stopPropagation(); e.stopImmediatePropagation();
    if (e.type !== 'click') return;
    const fn = el.dataset.learn!;
    pickFn(fn, labelOf(fn, getState()) || el.getAttribute('aria-label') || el.title || fn);
  };
  window.addEventListener('click', h, true); window.addEventListener('pointerdown', h, true); window.addEventListener('mousedown', h, true);
  return () => { window.removeEventListener('click', h, true); window.removeEventListener('pointerdown', h, true); window.removeEventListener('mousedown', h, true); };
}
