import { FORMAT_CH, FORMAT_LABEL, type Env, type FadeShape, type Clip, type ClipCopy, type Format, type Group, type Level, type Marker, type Settings, type SigKind, type State, type Take, type Track, MAX_CONN_CH, formatForCh, type Sender } from './types';
import { clamp, h01, hash32 } from './util';
import type { Range } from './types';
import type { BeInput, BeRecording } from './backend/api';
import { liveGroup, trackFromInput } from './backend/map';
import type { ProjView } from './backend/project';

let _id = 1000;
export const uid = (p: string) => `${p}${++_id}`;
export const SWATCHES = ['#3fb6a8', '#c0569b', '#8a7bd8', '#5aa469', '#4f8fd6', '#d1a23a', '#d9694f', '#8b98a8'];
export const INPUTS = Array.from({ length: 24 }, (_, i) => `MXL Flow ${String(i + 1).padStart(2, '0')}`);
/** Deterministische Mock-UUID (v4-Form) aus einem Text */
export function mockUuid(seed: string): string {
  const w = [0, 1, 2, 3].map((i) => hash32(`${seed}#${i}`).toString(16).padStart(8, '0')).join('');
  return `${w.slice(0, 8)}-${w.slice(8, 12)}-4${w.slice(13, 16)}-a${w.slice(17, 20)}-${w.slice(20, 32)}`;
}
export const FLOWS = INPUTS.map((label, i) => ({ label, uuid: mockUuid('flow' + i) }));
export const SETTINGS_KEY = 'arec.settings.v1';
export const DEFAULT_SETTINGS: Settings = {
  rowSize: 'normal', autoTake: true, bitDepth: 24, freeGB: 36, alwaysKeep: false, whep: 'off', fadeMs: 5,
  headerW: 400, lang: 'de', theme: 'dark', delayMode: 'auto', delayMs: 100, panelOpen: true, panelPinned: true, panelW: 300,
  ring: { on: false, by: 'time', minutes: 240, gb: 100, protect: true },
};
export function loadSettings(): Settings {
  try {
    const raw = localStorage.getItem(SETTINGS_KEY);
    if (!raw) return DEFAULT_SETTINGS;
    const o = JSON.parse(raw);
    return { ...DEFAULT_SETTINGS, ...o, ring: { ...DEFAULT_SETTINGS.ring, ...(o.ring ?? {}) } };
  } catch { return DEFAULT_SETTINGS; }
}
export function saveSettings(st: Settings) { try { localStorage.setItem(SETTINGS_KEY, JSON.stringify(st)); } catch { /* ignorieren */ } }
/** Alt schaltet die Bearbeitungsstufe vorübergehend auf Einzelkanal (aus Kanal zurück auf Gruppe) */
export const effLevel = (l: Level, alt: boolean): Level => (!alt ? l : l === 'channel' ? 'group' : 'channel');
export const bytesPerSample = (st: Settings) => (st.bitDepth === 32 ? 4 : 3);
/** Kanalzahl aller verbundenen Spuren (ohne die angegebene) */
export const sumConn = (s: State, except?: string) => s.tracks.filter((t) => t.conn && t.id !== except).reduce((a, t) => a + t.conn!.ch, 0);
/** Erster freier Eingang (Slot), sonst null */
/** Neuer Eingang (= neuer NMOS-Empfänger ohne feste Breite) beim Anlegen einer Spur: nächste freie Nummer, keine feste Obergrenze */
export const nextInput = (s: State) => { let n = 1; while (s.tracks.some((t) => t.input === `MXL Flow ${String(n).padStart(2, '0')}`)) n++; return `MXL Flow ${String(n).padStart(2, '0')}`; };
export const armedChannels = (s: State) => s.tracks.filter((t) => t.armed).reduce((a, t) => a + nch(t.format), 0);
export const dataRate = (s: State, trackIds?: string[]) => {
  const ch = trackIds ? s.tracks.filter((t) => trackIds.includes(t.id)).reduce((a, t) => a + nch(t.format), 0) : armedChannels(s);
  return Math.max(0, ch) * 48000 * bytesPerSample(s.settings); // Byte/s
};
export function ringLimitSec(s: State, rate = dataRate(s)): number {
  const r = s.settings.ring;
  return r.by === 'time' ? r.minutes * 60 : rate > 0 ? (r.gb * 1e9) / rate : Infinity;
}
export const ringSegSec = (limit: number) => Math.min(600, Math.max(5, limit / 3));
export interface ProjectData { [k: string]: unknown }
export const BAD_COLOR = '#6b7078';
export const nch = (f: Format) => FORMAT_CH[f].length;

export type Action =
  | { type: 'undo' } | { type: 'redo' }
  | { type: 'select_clip'; id: string; ch?: number; shift: boolean; ctrl: boolean; level: Level }
  | { type: 'select_rect'; ids: string[]; ch: number | null; additive: boolean; level: Level }
  | { type: 'select_marker'; id: string | null }
  | { type: 'move_to_track'; id: string; ch: number | null; toCh: number | null; trackId: string; start: number; orig?: Clip[]; copy?: boolean }
  | { type: 'restore_clips'; orig: Clip[]; msg?: string }
  | { type: 'drag_copy'; orig: Clip[] }
  | { type: 'set_clip_bad'; ids: string[]; bad: boolean | undefined }
  | { type: 'clip_fade'; ids: string[]; side: 'in' | 'out'; len: number; shape?: FadeShape }
  | { type: 'env_set'; a: number; b: number; patch: Partial<Env> }
  | { type: 'range_op'; op: 'mute' | 'cut' | 'delete' | 'normalize' }
  | { type: 'lib_insert'; takeId: string; at: number }
  | { type: 'create_group'; name: string; color: string } | { type: 'create_track'; name: string; format: Format; groupId: string; input: string; sender?: Sender | null } | { type: 'connect_input'; trackId: string; sender: Sender | null }
  | { type: 'csv_apply'; rows: { trackId: string; name?: string; group?: string; format?: Format }[] }
  | { type: 'project_load'; data: ProjectData }
  | { type: 'ring_tick'; t: number }
  | { type: 'set_settings'; patch: Partial<Settings> } | { type: 'set_ring'; patch: Partial<Settings['ring']> }
  | { type: 'listen_toggle'; keys: string[] } | { type: 'listen_set'; key: string; patch: Partial<{ lvl: number; pan: number }> }
  | { type: 'play'; now: number } | { type: 'stop'; t: number } | { type: 'record'; now: number; t: number }
  | { type: 'seek'; t: number; now: number } | { type: 'jump_play'; t: number; now: number }
  | { type: 'set_mode'; mode: 'edit' | 'show' } | { type: 'confirm_open'; confirm: NonNullable<State['confirm']> } | { type: 'confirm_close' }
  | { type: 'track_flag'; id: string; flag: 'armed' | 'mute' | 'solo' | 'monitor' | 'expanded' | 'folded' | 'thru' }
  | { type: 'group_flag'; id: string; flag: 'armed' | 'mute' | 'solo' | 'collapsed' }
  | { type: 'arm_all' }
  | { type: 'update_track'; id: string; patch: Partial<Track> }
  | { type: 'update_group'; id: string; patch: Partial<Group> }
  | { type: 'select_clips'; ids: string[]; additive?: boolean }
  | { type: 'select_track'; id: string; shift?: boolean; additive?: boolean }
  | { type: 'patch_clips'; patches: { id: string; patch: Partial<Clip> }[] }
  | { type: 'sync_clip'; id: string }
  | { type: 'clip_edit'; id: string; ch?: number; target: 'move' | 'trim-start' | 'trim-end'; start: number; length: number; single: boolean; chanLevel: boolean }
  | { type: 'copy' } | { type: 'cut'; single: boolean } | { type: 'paste' }
  | { type: 'set_loop'; range: Range; on?: boolean }
  | { type: 'move_marker'; id: string; t: number } | { type: 'rename_marker'; id: string; name: string }
  | { type: 'reorder'; groups: Group[]; tracks: Track[] }
  | { type: 'track_height'; id: string; h: number | undefined }
  | { type: 'set_clip_color'; ids: string[]; color: string | undefined }
  | { type: 'split'; single: boolean } | { type: 'delete_clips'; single: boolean } | { type: 'duplicate'; single: boolean }
  | { type: 'set_pps'; pps: number } | { type: 'set'; patch: Partial<State> }
  | { type: 'set_selection'; sel: State['selection'] }
  | { type: 'loop_from_selection'; now?: number } | { type: 'toggle_loop'; now?: number }
  | { type: 'add_marker'; t: number } | { type: 'del_marker'; id: string }
  | { type: 'take_resolve'; choice: 'keep' | 'bad' | 'delete'; text: string; note?: string }
  | { type: 'toggle_bad'; takeId: string } | { type: 'delete_take'; takeId: string }
  | { type: 'toast'; msg: string; ms?: number }
  | { type: 'live_state'; inputs: BeInput[]; mode: 'edit' | 'show'; rec: BeRecording | null; elapsed: number; now: number; view?: ProjView | null; recStart?: number }
  | { type: 'clip_commit'; id: string; ch?: number; target: 'move' | 'trim-start' | 'trim-end'; single: boolean; chanLevel: boolean; orig: Clip[] }
  | { type: 'goto'; t: number; now: number };

/** Leer = weder Clips auf der Timeline noch Kanaldaten dieser Spur in irgendeinem Take der Library */
export const trackEmpty = (s: State, trackId: string) => !s.clips.some((c) => c.trackId === trackId) && !s.takes.some((t) => t.trackIds.includes(trackId));
export const LOCK_MSG = 'Im Show-Mode gesperrt';
export const REC_LOCK_MSG = 'Während der Aufnahme gesperrt';
/** Immer gesperrt während der Aufnahme (auch im Edit-Mode) */
const REC_LOCKED = new Set<string>(['delete_take', 'delete_lib_take', 'arm_all', 'csv_apply', 'project_load', 'reorder']);
/** Bearbeitung: im Edit-Mode auch während der Aufnahme erlaubt (am Schnittcursor), im Show-Mode gesperrt */
const REC_EDIT = new Set<string>(['split', 'delete_clips', 'duplicate', 'cut', 'paste', 'clip_edit', 'patch_clips', 'sync_clip', 'set_clip_color', 'move_to_track', 'drag_copy',
  'range_op', 'env_set', 'set_clip_bad', 'clip_fade', 'lib_insert', 'remove_take_from_timeline']);
const T = (msg: string, ms = 2600) => ({ msg, id: Date.now() + Math.random(), until: Date.now() + ms });

/** Alle Clips, die in der Gruppenbearbeitung mit den gegebenen Clips verkettet sind */
export function linked(s: State, ids: string[]): string[] {
  const out = new Set(ids);
  const trackById = new Map(s.tracks.map((t) => [t.id, t]));
  for (const id of ids) {
    const c = s.clips.find((x) => x.id === id);
    if (!c) continue;
    const g = trackById.get(c.trackId)?.groupId;
    for (const o of s.clips) {
      if (o.takeId !== c.takeId || trackById.get(o.trackId)?.groupId !== g) continue;
      if (o.start < c.start + c.dur && o.start + o.dur > c.start) out.add(o.id);
    }
  }
  return [...out];
}

/** Schnittposition: Schnittcursor während der Aufnahme, sonst der Cursor */
export const editT = (s: State): number | null => (s.recording ? s.cutCursor : s.cursor);
export function targetClips(s: State, single: boolean): string[] {
  let base = s.selClips;
  const et = editT(s) ?? -1;
  if (!base.length) {
    const underCursor = s.clips.filter((c) => s.recording?.takeId !== c.takeId && c.start < et && c.start + c.dur > et);
    const onSel = underCursor.filter((c) => s.selTracks.includes(c.trackId));
    base = (onSel.length ? onSel : underCursor).map((c) => c.id);
  }
  return single ? base : linked(s, base);
}

function finishRecording(s: State, t: number): State {
  const rec = s.recording!;
  const dur = t - rec.start;
  if (dur < 0.25) {
    return { ...s, recording: null, cutCursor: null, playing: false, cursor: rec.start, clips: s.clips.filter((c) => c.takeId !== rec.takeId), toast: T('Aufnahme zu kurz – verworfen') };
  }
  const trackSet = s.tracks.filter((tr) => rec.trackIds.includes(tr.id));
  // Overwrite: darunterliegende Clips auf den scharfen Spuren werden im Aufnahmebereich ausgeschnitten
  s = { ...s, clips: carve(s.clips, rec.start, rec.start + dur, (c) => rec.trackIds.includes(c.trackId), rec.takeId).kept };
  const d = new Date();
  const wall = d.toLocaleTimeString('de-CH', { hour: '2-digit', minute: '2-digit', second: '2-digit' });
  const last = [...s.takes].sort((a, b) => b.seq - a.seq)[0];
  if (!s.settings.autoTake && last) {
    // Ohne automatischen Take: an den letzten Take anhängen (kein neuer Library-Eintrag, kein Dialog)
    const off = Math.max(0, rec.start - last.start);
    const clips = s.clips.map((c) => (c.takeId === rec.takeId ? { ...c, takeId: last.id, dur, srcOffset: off, refAlign: c.start - off } : c));
    const takes = s.takes.map((x) => (x.id === last.id ? {
      ...x, dur: Math.max(x.dur, off + dur), trackIds: [...new Set([...x.trackIds, ...rec.trackIds])],
      groupIds: [...new Set([...x.groupIds, ...trackSet.map((y) => y.groupId)])],
    } : x));
    return { ...s, recording: null, cutCursor: null, playing: false, cursor: t, clips, takes, toast: T(`An ${last.name} angehängt (${dur.toFixed(1)} s)`) };
  }
  const n = Math.max(0, ...s.takes.map((x) => x.n)) + 1;
  const take: Take = {
    id: rec.takeId, n, name: `Take ${n}`, note: '', start: rec.start, dur: t - rec.origStart, bad: false,
    groupIds: [...new Set(trackSet.map((x) => x.groupId))], trackIds: rec.trackIds,
    seq: Math.max(0, ...s.takes.map((x) => x.seq)) + 1, wall, rec: s.recN, ring: rec.ring || undefined, trimmed: rec.start - rec.origStart || undefined,
  };
  const clips = s.clips.map((c) => (c.takeId === rec.takeId ? { ...c, dur } : c));
  let next: State = { ...s, recording: null, cutCursor: null, playing: false, cursor: t, clips, takes: [...s.takes, take] };
  if (s.settings.alwaysKeep) {
    next = { ...next, markers: [...next.markers, { id: uid('m'), t: rec.start, name: take.name, rec: s.recN }], toast: T(`${take.name} behalten (${dur.toFixed(1)} s)`) };
  } else next = { ...next, takeDialog: { takeId: take.id } };
  return next;
}

/** Spuren in Anzeigereihenfolge (Gruppen nacheinander) */
export function orderedTracks(s: State): Track[] { return s.groups.flatMap((g) => s.tracks.filter((t) => t.groupId === g.id)); }
function rangeClips(s: State, aId: string, bId: string): string[] {
  const a = s.clips.find((c) => c.id === aId), b = s.clips.find((c) => c.id === bId);
  if (!a || !b) return [bId];
  const order = orderedTracks(s).map((t) => t.id);
  const i0 = order.indexOf(a.trackId), i1 = order.indexOf(b.trackId);
  const lo = Math.min(i0, i1), hi = Math.max(i0, i1);
  const t0 = Math.min(a.start, b.start), t1 = Math.max(a.start + a.dur, b.start + b.dur);
  return s.clips.filter((c) => { const i = order.indexOf(c.trackId); return i >= lo && i <= hi && c.start < t1 && c.start + c.dur > t0; }).map((c) => c.id);
}
const nchOf = (s: State, c: Clip) => { const tr = s.tracks.find((t) => t.id === c.trackId); return tr ? nch(c.fmt ?? tr.format) : 1; };
/** Text der Auswahl in der Statuszeile, nach Stufe */
export function describeSel(s: State): string {
  const range = s.selection ? `Zeitbereich ${s.selection.a.toFixed(2)}–${s.selection.b.toFixed(2)} s` : '';
  const cl = s.selClips.map((id) => s.clips.find((c) => c.id === id)).filter(Boolean) as Clip[];
  if (!cl.length) {
    if (s.selMarker) { const m = s.markers.find((x) => x.id === s.selMarker); if (m) return `Marker ${m.name} gewählt`; }
    if (s.selTracks.length) {
      const names = s.selTracks.map((id) => s.tracks.find((t) => t.id === id)?.name).filter(Boolean) as string[];
      const txt = names.length === 1 ? `Spur ${names[0]} gewählt` : `${names.length} Spuren gewählt`;
      return range ? `${txt} · ${range}` : txt;
    }
    return range || 'Keine Auswahl';
  }
  const chans = cl.reduce((a, c) => a + nchOf(s, c), 0);
  const blocks = `${cl.length} ${cl.length === 1 ? 'Block' : 'Blöcke'}`;
  const chTxt = `${chans} ${chans === 1 ? 'Kanal' : 'Kanäle'}`;
  const tracks = [...new Set(cl.map((c) => c.trackId))].map((id) => s.tracks.find((t) => t.id === id)!).filter(Boolean);
  if (s.selLevel === 'channel') {
    if (s.selCh !== null && cl.length === 1) return `Kanal ${FORMAT_CH[tracks[0].format][s.selCh]} gewählt: 1 Clip`;
    if (cl.length === 1 && nch(tracks[0].format) === 1) return `Kanal ${tracks[0].name} gewählt: 1 Clip`;
    return `${cl.length} ${cl.length === 1 ? 'Clip' : 'Clips'} gewählt (Ebene Kanal)`;
  }
  if (s.selLevel === 'group') {
    const gs = [...new Set(tracks.map((tr) => tr.groupId))].map((id) => s.groups.find((g) => g.id === id)?.name ?? '');
    return `${gs.length === 1 ? `Gruppe ${gs[0]}` : `${gs.length} Gruppen`} gewählt: ${blocks} (${chTxt})`;
  }
  if (cl.length === 1) { const tr = tracks[0]; return nch(tr.format) > 1 ? `Block ${tr.name} ${FORMAT_LABEL[tr.format]} gewählt: 1 Block (${chTxt})` : `Spur ${tr.name} gewählt: 1 Block (1 Kanal)`; }
  return `${blocks} gewählt (Ebene Block, ${chTxt})`;
}


const EPS_T = 0.01;
/** Schneidet den Zeitbereich [a,b) aus den gegebenen Clips: liefert die Reste und die entnommenen Stücke (als ClipCopy relativ zu a) */
function carve(clips: Clip[], a: number, b: number, filter: (c: Clip) => boolean, skipTake?: string) {
  const kept: Clip[] = []; const pieces: ClipCopy[] = [];
  for (const c of clips) {
    const end = c.start + c.dur;
    if (!filter(c) || c.takeId === skipTake || end <= a + EPS_T || c.start >= b - EPS_T) { kept.push(c); continue; }
    const ia = Math.max(a, c.start), ib = Math.min(b, end);
    pieces.push({ trackId: c.trackId, takeId: c.takeId, rel: ia - a, dur: ib - ia, srcOffset: c.srcOffset + (ia - c.start), gainDb: c.gainDb, color: c.color, chOffset: [...c.chOffset], relRef: c.refAlign - a });
    if (c.start < a - EPS_T) kept.push({ ...c, dur: a - c.start });
    if (end > b + EPS_T) kept.push({ ...c, id: uid('clip'), start: b, srcOffset: c.srcOffset + (b - c.start), dur: end - b, chOffset: [...c.chOffset] });
  }
  return { kept, pieces };
}
const copyOf = (cs: Clip[]): { clips: ClipCopy[]; span: number } | null => {
  if (!cs.length) return null;
  const t0 = Math.min(...cs.map((c) => c.start)), t1 = Math.max(...cs.map((c) => c.start + c.dur));
  return { span: t1 - t0, clips: cs.map((c) => ({ trackId: c.trackId, takeId: c.takeId, rel: c.start - t0, dur: c.dur, srcOffset: c.srcOffset, gainDb: c.gainDb, color: c.color, chOffset: [...c.chOffset], relRef: c.refAlign - t0 })) };
};
const placeCopies = (cl: ClipCopy[], at: number, tracks: Track[]): Clip[] =>
  cl.filter((x) => tracks.some((t) => t.id === x.trackId)).map((x) => ({
    id: uid('clip'), trackId: x.trackId, takeId: x.takeId, start: at + x.rel, dur: x.dur, srcOffset: x.srcOffset, gainDb: x.gainDb, color: x.color,
    refAlign: at + x.relRef, chOffset: [...x.chOffset],
  }));

/** Alle Kanäle eines Block-Clips sind einzeln herausgezogen: er ist leer und wird nicht angezeigt */
export const fullyTaken = (c: Clip, n: number) => !!c.chTaken && new Set(c.chTaken).size >= n;
const occupiesCh = (o: Clip, ch: number | null, n: number) => !fullyTaken(o, n) && (ch === null || !o.chTaken?.includes(ch));
/** Ablegen-Regel (Hover-Hinweis und Ergebnis nutzen dieselbe): null = Ziel strukturell möglich, sonst Meldung. toCh = Kanalzeile des Ziels */
export function dropRule(tracks: Track[], c: Clip, ch: number | null, toTrackId: string, toCh: number | null): string | null {
  const from = tracks.find((t) => t.id === c.trackId), to = tracks.find((t) => t.id === toTrackId);
  if (!from || !to) return 'Ablegen nicht möglich: Ziel unbekannt';
  const ffmt = c.fmt ?? from.format;
  const mono = ch !== null || ffmt === 'mono';
  if (c.fmt && c.fmt !== from.format && to.id !== from.id) return `Ablegen nicht möglich: der Clip hat ${FORMAT_LABEL[c.fmt]} (Aufnahmeformat), die Spur inzwischen ${FORMAT_LABEL[from.format]}`;
  if (to.id === from.id) {
    if (toCh !== null && ch !== null && toCh !== ch) return 'Ablegen nicht möglich: Ein Kanal gehört in seine eigene Kanalzeile';
    return null;
  }
  if (toCh !== null) {
    if (!mono) return 'Ablegen nicht möglich: Block-Clips gehören auf eine Blockspur, nicht in eine einzelne Kanalzeile';
    return null;
  }
  if (mono && to.format !== 'mono') return 'Ablegen nicht möglich: Mono-Clips und einzelne Kanäle nur auf Monospuren oder in eine Kanalzeile';
  if (!mono && to.format !== from.format) return `Ablegen nicht möglich: Block-Clips nur auf Blöcke gleichen Formats (${FORMAT_LABEL[from.format]})`;
  return null;
}
const effBad = (s: State, c: Clip) => c.bad ?? s.takes.find((t) => t.id === c.takeId)?.bad ?? false;
export const clipBad = effBad;
const NO_NEED = 0;
void NO_NEED;
/** Teilt Clips an a und b und liefert die Mittelstücke (Bereichsbefehle ohne Verlust) */
function splitRange(s: State, a: number, b: number, filter: (c: Clip) => boolean): { clips: Clip[]; mids: string[] } {
  const out: Clip[] = []; const mids: string[] = [];
  for (const c of s.clips) {
    const end = c.start + c.dur;
    if (!filter(c) || s.recording?.takeId === c.takeId || end <= a + EPS_T || c.start >= b - EPS_T) { out.push(c); continue; }
    const ia = Math.max(a, c.start), ib = Math.min(b, end);
    if (c.start < ia - EPS_T) out.push({ ...c, dur: ia - c.start, chOffset: [...c.chOffset] });
    const mid: Clip = { ...c, id: ia <= c.start + EPS_T && ib >= end - EPS_T ? c.id : uid('clip'), start: ia, srcOffset: c.srcOffset + (ia - c.start), dur: ib - ia, chOffset: [...c.chOffset] };
    out.push(mid); mids.push(mid.id);
    if (end > ib + EPS_T) out.push({ ...c, id: uid('clip'), start: ib, srcOffset: c.srcOffset + (ib - c.start), dur: end - ib, chOffset: [...c.chOffset] });
  }
  return { clips: out, mids };
}
const simPeak = (id: string) => -(1 + h01(hash32(id), 7, 3) * 9); // simulierter Spitzenpegel in dBFS (-1 bis -10)
const colorOf = (s: State, t: Track) => t.color ?? s.groups.find((g) => g.id === t.groupId)?.color;

/** Loop ein: springt sofort an den Loop-Start und spielt dort (ausser während der Aufnahme) */
function setLoopOn(s: State, on: boolean, now?: number): State {
  if (!on || !s.loop) return { ...s, loopOn: on };
  if (s.recording) return { ...s, loopOn: true };
  return { ...s, loopOn: true, cursor: s.loop.a, playing: true, playFrom: s.loop.a, playStartedAt: now ?? performance.now() };
}

export function reducer(s: State, a: Action): State {
  const locked = s.mode === 'show';
  if (a.type === 'undo' || a.type === 'redo') return s;
  const lockToast = (): State => ({ ...s, toast: T(LOCK_MSG) });
  if (s.recording) {
    if (REC_LOCKED.has(a.type) || (a.type === 'track_flag' && a.flag === 'armed') || (a.type === 'group_flag' && a.flag === 'armed') || (a.type === 'confirm_open' && (a.confirm.kind === 'delete_take' || a.confirm.kind === 'delete_lib_take'))) return { ...s, toast: T(REC_LOCK_MSG) };
    if (locked && REC_EDIT.has(a.type)) return { ...s, toast: T(LOCK_MSG) };
    if (a.type === 'seek' || a.type === 'jump_play' || a.type === 'goto') {
      // Edit-Mode: Sprünge setzen den Schnittcursor, nie den Aufnahmekopf. Show-Mode: gesperrt.
      if (locked) return { ...s, toast: T('Während der Aufnahme nicht möglich') };
      return { ...s, cutCursor: Math.max(0, a.t) };
    }
  }
  switch (a.type) {
    case 'play':
      if (s.playing) return s;
      return { ...s, playing: true, playFrom: s.cursor, playStartedAt: a.now };
    case 'stop':
      if (s.recording) return finishRecording(s, a.t);
      if (!s.playing) return s;
      return { ...s, playing: false, cursor: a.t };
    case 'record': {
      if (s.recording) return s;
      const armed = s.tracks.filter((t) => t.armed);
      if (!armed.length) return { ...s, toast: T('Keine Spur scharf geschaltet') };
      const takeId = uid('take');
      const start = s.playing ? a.t : s.cursor;
      const ring = s.settings.ring.on;
      const clips: Clip[] = armed.map((tr) => ({
        id: uid('clip'), trackId: tr.id, takeId, start, dur: 0, srcOffset: 0, gainDb: 0, refAlign: start,
        chOffset: new Array(nch(tr.format)).fill(0),
      }));
      return {
        ...s, playing: true, playFrom: start, playStartedAt: a.now, cursor: start, selClips: [],
        selMarker: null, recN: s.recN + 1,
        recording: { takeId, start, origStart: start, trackIds: armed.map((t) => t.id), ring }, clips: [...s.clips, ...clips],
      };
    }
    case 'seek':
      return s.playing ? { ...s, cursor: a.t, playFrom: a.t, playStartedAt: a.now } : { ...s, cursor: Math.max(0, a.t) };
    case 'jump_play':
      return { ...s, playFrom: a.t, playStartedAt: a.now, cursor: a.t };
    case 'goto':
      return { ...(s.playing && !s.recording ? { ...s, playFrom: a.t, playStartedAt: a.now } : s), cursor: Math.max(0, a.t), scrollReq: { t: a.t, id: Date.now() } };
    case 'set_mode':
      return { ...s, mode: a.mode, confirm: null, toast: null, selClips: a.mode === 'show' ? [] : s.selClips };
    case 'confirm_open': return { ...s, confirm: a.confirm };
    case 'confirm_close': return { ...s, confirm: null };
    case 'track_flag':
      return { ...s, tracks: s.tracks.map((t) => (t.id === a.id ? { ...t, [a.flag]: !t[a.flag] } : t)) };
    case 'group_flag': {
      if (a.flag === 'collapsed') return { ...s, groups: s.groups.map((g) => (g.id === a.id ? { ...g, collapsed: !g.collapsed } : g)) };
      const f = a.flag;
      const members = s.tracks.filter((t) => t.groupId === a.id);
      const all = members.every((t) => t[f]);
      return { ...s, tracks: s.tracks.map((t) => (t.groupId === a.id ? { ...t, [f]: !all } : t)) };
    }
    case 'arm_all': {
      const all = s.tracks.every((t) => t.armed);
      const nc = all ? 0 : s.tracks.filter((t) => t.conn === null).length; // Warnung, nie Sperre
      return { ...s, tracks: s.tracks.map((t) => ({ ...t, armed: !all })), ...(nc ? { toast: T(`Alle scharf: ${nc} ${nc === 1 ? 'Spur ist' : 'Spuren sind'} nicht verbunden (Aufnahme startet trotzdem)`) } : {}) };
    }
    case 'update_track': {
      if (locked) return lockToast();
      const old = s.tracks.find((t) => t.id === a.id);
      if (!old) return s;
      const nt: Track = { ...old, ...a.patch };
      if (a.patch.name !== undefined && a.patch.name !== old.name) nt.nameUser = true;
      if (a.patch.format && a.patch.format !== old.format) {
        if (old.conn) return { ...s, toast: T('Format folgt der Verbindung: erst die Verbindung lösen (nichts verbunden)') };
        if (!trackEmpty(s, a.id)) return { ...s, toast: T('Format nur bei leeren Spuren änderbar') };
        if (s.recording?.trackIds.includes(a.id)) return s;
      }
      if (nt.format === 'mono') nt.expanded = false;
      let clips = s.clips;
      if (nt.format !== old.format) {
        const n = nch(nt.format);
        clips = clips.map((c) => (c.trackId === a.id ? { ...c, chOffset: Array.from({ length: n }, (_, i) => c.chOffset[i] ?? 0) } : c));
      }
      return { ...s, clips, tracks: s.tracks.map((t) => (t.id === a.id ? nt : t)) };
    }
    case 'update_group':
      if (locked) return lockToast();
      return { ...s, groups: s.groups.map((g) => (g.id === a.id ? { ...g, ...a.patch } : g)) };
    case 'select_clips': {
      const ids = a.additive ? [...new Set([...s.selClips, ...a.ids])] : a.ids;
      return { ...s, selClips: ids, selMulti: ids.length > 1 ? s.selMulti : false, selCh: null, selAnchor: ids[0] ?? null };
    }
    case 'select_track': {
      if (a.shift && s.selTracks.length) {
        const order = orderedTracks(s).map((t) => t.id);
        const i0 = order.indexOf(s.selTracks[s.selTracks.length - 1]), i1 = order.indexOf(a.id);
        return { ...s, selTracks: order.slice(Math.min(i0, i1), Math.max(i0, i1) + 1) };
      }
      const sel = a.additive ? (s.selTracks.includes(a.id) ? s.selTracks.filter((x) => x !== a.id) : [...s.selTracks, a.id]) : [a.id];
      return { ...s, selTracks: sel };
    }
    case 'select_clip': {
      const c = s.clips.find((x) => x.id === a.id); if (!c) return s;
      const expand = (ids: string[]) => (a.level === 'group' ? linked(s, ids) : ids);
      const selCh = a.level === 'channel' && a.ch !== undefined ? a.ch : null;
      const base = { selLevel: a.level, selCh, selMarker: null as string | null };
      if (a.shift && s.selAnchor && s.clips.some((x) => x.id === s.selAnchor)) {
        const r = expand(rangeClips(s, s.selAnchor, a.id));
        return { ...s, ...base, selClips: a.ctrl ? [...new Set([...s.selClips, ...r])] : r, selMulti: r.length > 1 };
      }
      if (a.ctrl) {
        const set = expand([a.id]);
        const all = set.every((x) => s.selClips.includes(x));
        const next = all ? s.selClips.filter((x) => !set.includes(x)) : [...new Set([...s.selClips, ...set])];
        return { ...s, ...base, selClips: next, selMulti: true, selAnchor: a.id };
      }
      if (s.selClips.includes(a.id) && s.selMulti) return { ...s, selAnchor: a.id, selMarker: null };
      return { ...s, ...base, selClips: expand([a.id]), selMulti: false, selAnchor: a.id };
    }
    case 'select_rect': {
      const set = a.level === 'group' ? linked(s, a.ids) : a.ids;
      const ids = a.additive ? [...new Set([...s.selClips, ...set])] : set;
      return { ...s, selClips: ids, selLevel: a.level, selCh: a.level === 'channel' ? a.ch : null, selMulti: ids.length > 1, selAnchor: ids[0] ?? null, selMarker: null };
    }
    case 'select_marker': return { ...s, selMarker: a.id, selClips: a.id ? [] : s.selClips };
    case 'patch_clips': {
      if (locked) return s;
      const m = new Map(a.patches.map((p) => [p.id, p.patch]));
      return { ...s, clips: s.clips.map((c) => (m.has(c.id) ? { ...c, ...m.get(c.id)! } : c)) };
    }
    case 'sync_clip': {
      if (locked) return lockToast();
      return { ...s, clips: s.clips.map((c) => (c.id === a.id ? { ...c, start: c.refAlign + c.srcOffset, chOffset: c.chOffset.map(() => 0) } : c)), toast: T('Synchron gesetzt') };
    }
    case 'split': {
      if (locked) return lockToast();
      const t = editT(s);
      if (t === null) return { ...s, toast: T('Während der Aufnahme: erst den Schnittcursor im Lineal setzen') };
      const ids = new Set(targetClips(s, a.single));
      for (const c of s.clips) if (s.recording?.takeId === c.takeId) ids.delete(c.id);
      const out: Clip[] = []; const rights: string[] = []; let did = false;
      for (const c of s.clips) {
        if (ids.has(c.id) && c.start < t - 0.01 && c.start + c.dur > t + 0.01) {
          did = true;
          const rid = uid('clip'); rights.push(rid);
          out.push({ ...c, dur: t - c.start });
          out.push({ ...c, id: rid, start: t, srcOffset: c.srcOffset + (t - c.start), dur: c.start + c.dur - t, chOffset: [...c.chOffset] });
        } else out.push(c);
      }
      if (!did) return { ...s, toast: T('Kein Clip unter dem Cursor zum Teilen') };
      return { ...s, clips: out, selClips: rights };
    }
    case 'delete_clips': {
      if (locked) return lockToast();
      if (!s.selClips.length) {
        if (!s.selection) return s;
        const { kept } = carve(s.clips, s.selection.a, s.selection.b, (c) => (s.selTracks.length ? s.selTracks.includes(c.trackId) : true), s.recording?.takeId);
        return { ...s, clips: kept, toast: T('Zeitbereich geleert') };
      }
      const ids = new Set(a.single ? s.selClips : linked(s, s.selClips));
      for (const c of s.clips) if (ids.has(c.id) && s.recording?.takeId === c.takeId) ids.delete(c.id);
      const clips = s.clips.filter((c) => !ids.has(c.id));
      return { ...s, clips, selClips: [] };
    }
    case 'copy': {
      const set = s.selClips.length ? s.clips.filter((c) => s.selClips.includes(c.id)) : [];
      let cb = copyOf(set.filter((c) => c.takeId !== s.recording?.takeId));
      if (!cb && s.selection) {
        const { pieces } = carve(s.clips, s.selection.a, s.selection.b, (c) => (s.selTracks.length ? s.selTracks.includes(c.trackId) : true), s.recording?.takeId);
        if (pieces.length) cb = { clips: pieces, span: s.selection.b - s.selection.a };
      }
      if (!cb) return { ...s, toast: T('Nichts zum Kopieren ausgewählt') };
      return { ...s, clipboard: cb, toast: T(`${cb.clips.length} Clip(s) kopiert`) };
    }
    case 'cut': {
      if (locked) return lockToast();
      const c1 = reducer({ ...s, toast: null }, { type: 'copy' });
      if (c1.clipboard === s.clipboard) return c1;
      const d = reducer({ ...c1, clipboard: c1.clipboard }, { type: 'delete_clips', single: a.single });
      return { ...d, clipboard: c1.clipboard, toast: T('Ausgeschnitten') };
    }
    case 'paste': {
      if (locked) return lockToast();
      if (!s.clipboard) return { ...s, toast: T('Zwischenablage leer') };
      const pt = editT(s);
      if (pt === null) return { ...s, toast: T('Während der Aufnahme: erst den Schnittcursor im Lineal setzen') };
      const copies = placeCopies(s.clipboard.clips, pt, s.tracks);
      if (!copies.length) return { ...s, toast: T('Zielspuren nicht vorhanden') };
      return { ...s, clips: [...s.clips, ...copies], selClips: copies.map((c) => c.id), toast: T(`${copies.length} Clip(s) eingefügt`) };
    }
    case 'clip_edit': {
      if (locked) return s;
      const c = s.clips.find((x) => x.id === a.id); if (!c) return s;
      if (s.recording?.takeId === c.takeId) return s;
      const cur = c.start + (a.ch !== undefined ? c.chOffset[a.ch] ?? 0 : 0);
      const base = s.selClips.includes(c.id) && (!a.single || s.selMulti) ? s.selClips : [c.id];
      const set = (a.single ? base : linked(s, base)).map((id) => s.clips.find((x) => x.id === id)!).filter((x) => x && s.recording?.takeId !== x.takeId);
      const ids = new Set(set.map((x) => x.id));
      if (a.target === 'move') {
        if (a.ch !== undefined && a.chanLevel) {
          const off = [...c.chOffset]; off[a.ch] = Math.round((a.start - c.start) * 1000) / 1000;
          return { ...s, clips: s.clips.map((x) => (x.id === c.id ? { ...x, chOffset: off } : x)) };
        }
        let dt = a.start - cur;
        dt = Math.max(dt, -Math.min(...set.map((x) => x.start)));
        if (Math.abs(dt) < 1e-9) return s;
        return { ...s, clips: s.clips.map((x) => (ids.has(x.id) ? { ...x, start: x.start + dt, refAlign: a.single ? x.refAlign : x.refAlign + dt } : x)) };
      }
      if (a.target === 'trim-start') {
        let ds = a.start - c.start;
        const want = ds;
        ds = clamp(ds, Math.max(...set.map((x) => -x.srcOffset)), Math.min(...set.map((x) => x.dur - 0.05)));
        if (Math.abs(ds) < 1e-9) return Math.abs(want) > 0.03 ? { ...s, toast: T(want < 0 ? 'Anfang lässt sich nicht weiter nach links ziehen: das Quellmaterial beginnt hier' : 'Clip kann nicht kürzer als 0,05 s werden') } : s;
        return { ...s, clips: s.clips.map((x) => (ids.has(x.id) ? { ...x, start: x.start + ds, dur: x.dur - ds, srcOffset: x.srcOffset + ds } : x)) };
      }
      let de = a.start + a.length - (c.start + c.dur);
      const up = Math.min(...set.map((x) => { const tk = s.takes.find((t) => t.id === x.takeId); return tk ? tk.dur - x.srcOffset - x.dur : Infinity; }));
      const wantE = de;
      de = clamp(de, Math.max(...set.map((x) => 0.05 - x.dur)), up);
      if (Math.abs(de) < 1e-9) return Math.abs(wantE) > 0.03 ? { ...s, toast: T(wantE > 0 ? 'Ende lässt sich nicht weiter nach rechts ziehen: das Quellmaterial endet hier' : 'Clip kann nicht kürzer als 0,05 s werden') } : s;
      return { ...s, clips: s.clips.map((x) => (ids.has(x.id) ? { ...x, dur: x.dur + de } : x)) };
    }
    case 'set_loop': return { ...s, loop: { a: a.range.a, b: a.range.b }, loopOn: a.on ?? s.loopOn };
    case 'move_marker': {
      if (locked) return lockToast();
      return { ...s, markers: s.markers.map((m) => (m.id === a.id ? { ...m, t: Math.max(0, a.t) } : m)).sort((x, y) => x.t - y.t) };
    }
    case 'rename_marker': return { ...s, markers: s.markers.map((m) => (m.id === a.id ? { ...m, name: a.name.trim() || m.name } : m)) };
    case 'reorder': { if (locked) return lockToast(); return { ...s, groups: a.groups, tracks: a.tracks }; }
    case 'track_height': return { ...s, tracks: s.tracks.map((t) => (t.id === a.id ? { ...t, height: a.h } : t)) };
    case 'set_clip_color': {
      if (locked) return lockToast();
      const ids = new Set(a.ids);
      return { ...s, clips: s.clips.map((c) => (ids.has(c.id) ? { ...c, color: a.color } : c)) };
    }
    case 'duplicate': {
      if (locked) return lockToast();
      if (!s.selClips.length) {
        if (!s.selection) return s;
        const { pieces } = carve(s.clips, s.selection.a, s.selection.b, (c) => (s.selTracks.length ? s.selTracks.includes(c.trackId) : true), s.recording?.takeId);
        const len = s.selection.b - s.selection.a;
        const copies = placeCopies(pieces, s.selection.b, s.tracks);
        if (!copies.length) return s;
        return { ...s, clips: [...s.clips, ...copies], selection: { a: s.selection.b, b: s.selection.b + len }, toast: T(`Zeitbereich dupliziert (${copies.length} Clip-Stücke)`) };
      }
      const ids = new Set(a.single ? s.selClips : linked(s, s.selClips));
      const set = s.clips.filter((c) => ids.has(c.id) && s.recording?.takeId !== c.takeId);
      if (!set.length) return s;
      const delta = Math.max(...set.map((c) => c.start + c.dur)) - Math.min(...set.map((c) => c.start));
      const copies = set.map((c) => ({ ...c, id: uid('clip'), start: c.start + delta, refAlign: c.refAlign + delta, chOffset: [...c.chOffset] }));
      return { ...s, clips: [...s.clips, ...copies], selClips: copies.map((c) => c.id), toast: T(`${copies.length} Clip(s) dupliziert`) };
    }
    case 'set_pps': return { ...s, pps: clamp(a.pps, 0.4, 300) };
    case 'set': {
      const lv = a.patch.level;
      if (lv && lv !== s.level && s.selClips.length) {
        // Ebenenwechsel: Auswahl auf die neue Ebene hochziehen bzw. auf den angeklickten Clip verkleinern oder leeren
        if (lv === 'group') { const ids = linked(s, s.selClips); return { ...s, ...a.patch, selClips: ids, selLevel: 'group', selCh: null, selMulti: ids.length > 1 }; }
        const keep = s.selLevel === 'group' ? (s.selAnchor && s.selClips.includes(s.selAnchor) ? [s.selAnchor] : []) : s.selClips;
        const okCh = lv !== 'channel' || (keep.length === 1 && keep.every((id) => { const c = s.clips.find((x) => x.id === id); return c && nchOf(s, c) === 1; }));
        const ids = okCh ? keep : [];
        return { ...s, ...a.patch, selClips: ids, selLevel: lv, selCh: null, selMulti: ids.length > 1, selAnchor: ids[0] ?? null };
      }
      return { ...s, ...a.patch };
    }
    case 'set_selection': return { ...s, selection: a.sel };
    case 'loop_from_selection': {
      // wie audio-ui (Strg/Cmd+L): Bereich -> Loop darüber; sonst gewählte Clips -> Loop darum; sonst Loop an/aus
      let loop = s.loop; let on = s.loopOn;
      if (s.selection) {
        const same = s.loop && Math.abs(s.loop.a - s.selection.a) < 1e-6 && Math.abs(s.loop.b - s.selection.b) < 1e-6;
        if (same) on = !s.loopOn; else { loop = { a: s.selection.a, b: s.selection.b }; on = true; }
      } else if (s.selClips.length) {
        const cs = s.clips.filter((c) => s.selClips.includes(c.id));
        loop = { a: Math.min(...cs.map((c) => c.start)), b: Math.max(...cs.map((c) => c.start + c.dur)) }; on = true;
      } else return reducer(s, { type: 'toggle_loop', now: a.now });
      return setLoopOn({ ...s, loop }, on, a.now);
    }
    case 'toggle_loop': {
      if (s.loopOn) return setLoopOn(s, false);
      if (s.loop) return setLoopOn(s, true, a.now);
      if (s.selection) return setLoopOn({ ...s, loop: { ...s.selection } }, true, a.now);
      return setLoopOn({ ...s, loop: { a: s.cursor, b: s.cursor + 8 }, toast: T('Loop: 8 s ab Cursor (Bereich markieren und Strg/⌘+L zum Ändern)') }, true, a.now);
    }
    case 'add_marker': {
      const n = s.markers.length + 1;
      // Doppelter Tastendruck: gleicher Ort, weniger als 100 ms nach dem letzten Marker -> ignorieren
      if (s.markers.some((m) => Math.abs(m.t - a.t) < 0.02 && m.at !== undefined && Date.now() - m.at < 100)) return s;
      return { ...s, markers: [...s.markers, { id: uid('m'), t: a.t, name: `Marker ${n}`, at: Date.now() }].sort((x, y) => x.t - y.t) };
    }
    case 'del_marker':
      if (locked) return lockToast();
      return { ...s, selMarker: s.selMarker === a.id ? null : s.selMarker, markers: s.markers.filter((m) => m.id !== a.id) };
    case 'take_resolve': {
      const td = s.takeDialog; if (!td) return s;
      const take = s.takes.find((t) => t.id === td.takeId); if (!take) return { ...s, takeDialog: null };
      if (a.choice === 'delete') {
        if (locked) return s;
        return { ...s, takeDialog: null, takes: s.takes.filter((t) => t.id !== take.id), clips: s.clips.filter((c) => c.takeId !== take.id), toast: T(`${take.name} gelöscht`) };
      }
      const name = a.text.trim() || take.name;
      const note = (a.note ?? '').trim();
      const text = note || name; // Markertext: Notiz, sonst Name
      const bad = a.choice === 'bad';
      return {
        ...s, takeDialog: null,
        takes: s.takes.map((t) => (t.id === take.id ? { ...t, name, note: note || t.note, bad } : t)),
        markers: [...s.markers, { id: uid('m'), t: take.start, name: text, rec: take.rec }].sort((x, y) => x.t - y.t),
        toast: T(`${name} ${bad ? 'als schlechter Take' : ''} behalten`.replace('  ', ' ')),
      };
    }
    case 'toggle_bad': {
      const tk = s.takes.find((t) => t.id === a.takeId); if (!tk) return s;
      // Der Take-Schalter setzt alle Clips des Takes (Clip-Übersteuerungen entfallen)
      const cl = s.clips.filter((c) => c.takeId === a.takeId);
      const allBad = cl.length ? cl.every((c) => effBad(s, c)) : tk.bad;
      const bad = !allBad;
      return { ...s, takes: s.takes.map((t) => (t.id === a.takeId ? { ...t, bad } : t)), clips: s.clips.map((c) => (c.takeId === a.takeId && c.bad !== undefined ? { ...c, bad: undefined } : c)) };
    }
    case 'delete_take': {
      if (locked) return lockToast();
      return { ...s, confirm: null, takes: s.takes.filter((t) => t.id !== a.takeId), clips: s.clips.filter((c) => c.takeId !== a.takeId), selClips: [] };
    }
    case 'restore_clips': {
      const m = new Map(a.orig.map((o) => [o.id, o]));
      return { ...s, clips: s.clips.map((x) => m.get(x.id) ?? x), toast: a.msg ? T(a.msg) : s.toast };
    }
    case 'drag_copy': {
      // Strg-Ziehen: das Original bleibt am Ursprungsort, die Kopie liegt am Ziel
      const m = new Map(a.orig.map((o) => [o.id, o]));
      const copies: Clip[] = []; let n = 0;
      const clips = s.clips.map((x) => {
        const o = m.get(x.id); if (!o) return x;
        if (o.start === x.start && o.trackId === x.trackId) return x;
        copies.push({ ...x, id: uid('clip'), chOffset: [...x.chOffset], color: x.color ?? colorOf(s, s.tracks.find((t) => t.id === o.trackId)!) }); n++;
        return o;
      });
      if (!n) return s;
      return { ...s, clips: [...clips, ...copies], selClips: copies.map((c) => c.id), toast: T(`${n} Clip(s) kopiert`) };
    }
    case 'move_to_track': {
      if (locked) return lockToast();
      let base = s;
      if (a.orig?.length) { const m = new Map(a.orig.map((o) => [o.id, o])); base = { ...s, clips: s.clips.map((x) => m.get(x.id) ?? x) }; }
      const refuse = (m: string): State => ({ ...base, toast: T(m) });
      const c = base.clips.find((x) => x.id === a.id); if (!c) return base;
      const from = base.tracks.find((t) => t.id === c.trackId), to = base.tracks.find((t) => t.id === a.trackId);
      if (!from || !to) return base;
      if (base.recording?.takeId === c.takeId) return base;
      const rule = dropRule(base.tracks, c, a.ch, to.id, a.toCh);
      if (rule) return refuse(rule);
      if (from.id === to.id) return base;
      const start = Math.max(0, a.start);
      const nTo = nch(to.format);
      const color = c.color ?? colorOf(base, from);
      const mono = a.ch !== null || from.format === 'mono';
      // belegt?
      const busy = base.clips.some((o) => o.trackId === to.id && o.id !== c.id && o.start < start + c.dur - 0.01 && o.start + o.dur > start + 0.01 && occupiesCh(o, a.toCh, nTo));
      if (busy) return refuse('Ziel belegt: dort liegt bereits ein Clip');
      const srcTrack = c.src?.trackId ?? from.id; const srcCh = a.ch ?? c.src?.ch;
      if (a.toCh !== null) {
        // Mono-Clip oder einzelner Kanal in eine Kanalzeile eines aufgeklappten Blocks
        const home = c.src && c.src.trackId === to.id && c.src.ch === a.toCh;
        const origin = home ? base.clips.find((o) => o.trackId === to.id && o.takeId === c.takeId && o.chTaken?.includes(a.toCh!)) : undefined;
        let clips = base.clips; let sel: string;
        if (origin) {
          const off = [...origin.chOffset]; off[a.toCh] = Math.round((start - origin.start) * 1000) / 1000;
          clips = clips.map((x) => (x.id === origin.id ? { ...x, chTaken: x.chTaken!.filter((k) => k !== a.toCh), chOffset: off } : x));
          if (!a.copy) clips = clips.filter((x) => x.id !== c.id);
          sel = origin.id;
        } else {
          const nc: Clip = { ...c, id: uid('clip'), trackId: to.id, start, refAlign: start - c.srcOffset, chOffset: new Array(nTo).fill(0), color,
            chTaken: Array.from({ length: nTo }, (_, i) => i).filter((i) => i !== a.toCh), src: { trackId: srcTrack, ch: srcCh ?? 0 } };
          if (a.ch !== null) { if (!a.copy) clips = clips.map((x) => (x.id === c.id ? { ...x, chTaken: [...(x.chTaken ?? []), a.ch!] } : x)); }
          else if (!a.copy) clips = clips.filter((x) => x.id !== c.id);
          clips = [...clips, nc]; sel = nc.id;
        }
        const takes = base.takes.map((t) => (t.id === c.takeId ? { ...t, trackIds: [...new Set([...t.trackIds, to.id])] } : t));
        return { ...base, clips, takes, selClips: [sel], selLevel: 'block', selCh: null, selMulti: false, selAnchor: sel, toast: T(a.copy ? `${a.ch !== null ? 'Kanal' : 'Clip'} in ${to.name} ${FORMAT_CH[to.format][a.toCh]} kopiert (Original bleibt)` : `${origin ? 'Kanal zurück in' : 'Clip in'} ${to.name} ${FORMAT_CH[to.format][a.toCh]} gelegt`) };
      }
      if (a.ch !== null) {
        const moved: Clip = { ...c, id: uid('clip'), trackId: to.id, start, chOffset: [0], chTaken: undefined, color, src: c.src ?? { trackId: from.id, ch: a.ch }, refAlign: start - c.srcOffset };
        const clips = a.copy ? base.clips : base.clips.map((x) => (x.id === c.id ? { ...x, chTaken: [...(x.chTaken ?? []), a.ch!] } : x));
        return { ...base, clips: [...clips, moved], selClips: [moved.id], selLevel: 'block', selCh: null, selMulti: false, selAnchor: moved.id, toast: T(a.copy ? `Kanal ${FORMAT_CH[from.format][a.ch]} auf ${to.name} kopiert (Original bleibt)` : `Kanal ${FORMAT_CH[from.format][a.ch]} auf ${to.name} gelegt`) };
      }
      void mono;
      const takes = base.takes.map((t) => (t.id === c.takeId ? { ...t, trackIds: [...new Set([...t.trackIds, to.id])], groupIds: [...new Set([...t.groupIds, to.groupId])] } : t));
      if (a.copy) {
        const nc: Clip = { ...c, id: uid('clip'), trackId: to.id, start, refAlign: start - c.srcOffset, chOffset: new Array(nTo).fill(0), color };
        return { ...base, clips: [...base.clips, nc], takes, selClips: [nc.id], toast: T(`Clip auf ${to.name} kopiert (Original bleibt)`) };
      }
      const clips = base.clips.map((x) => (x.id === c.id ? { ...x, trackId: to.id, start, color, refAlign: start - x.srcOffset, chOffset: new Array(nTo).fill(0) } : x));
      return { ...base, clips, takes, toast: T(`Clip auf ${to.name} verschoben`) };
    }
    case 'set_clip_bad': {
      if (locked) return lockToast();
      const ids = new Set(a.ids);
      return { ...s, clips: s.clips.map((c) => (ids.has(c.id) ? { ...c, bad: a.bad } : c)), toast: T(a.bad === undefined ? 'Clip-Status zurückgesetzt (Take-Status gilt)' : a.bad ? `${ids.size} Clip(s) auf schlecht gesetzt` : `${ids.size} Clip(s) auf gut gesetzt`) };
    }
    case 'clip_fade': {
      if (locked) return lockToast();
      const ids = new Set(a.ids);
      const k = a.side === 'in' ? 'fadeIn' : 'fadeOut', ks = a.side === 'in' ? 'fadeInShape' : 'fadeOutShape';
      return { ...s, clips: s.clips.map((c) => (ids.has(c.id) ? { ...c, [k]: Math.max(0, Math.min(a.len, c.dur / 2)) || undefined, ...(a.shape ? { [ks]: a.shape } : {}) } : c)) };
    }
    case 'env_set': {
      if (locked) return lockToast();
      const ex = s.envs.find((e) => Math.abs(e.a - a.a) < 1e-6 && Math.abs(e.b - a.b) < 1e-6);
      const dur = a.b - a.a;
      const patch = { ...a.patch };
      if (patch.fadeIn !== undefined) patch.fadeIn = clamp(patch.fadeIn, 0, dur - (ex?.fadeOut ?? 0));
      if (patch.fadeOut !== undefined) patch.fadeOut = clamp(patch.fadeOut, 0, dur - (ex?.fadeIn ?? 0));
      if (patch.gainDb !== undefined) patch.gainDb = clamp(Math.round(patch.gainDb * 10) / 10, -48, 12);
      if (ex) return { ...s, envs: s.envs.map((e) => (e === ex ? { ...e, ...patch } : e)) };
      return { ...s, envs: [...s.envs, { id: uid('env'), a: a.a, b: a.b, gainDb: 0, fadeIn: 0, fadeOut: 0, inShape: 'linear', outShape: 'linear', ...patch }] };
    }
    case 'range_op': {
      if (locked) return lockToast();
      const sel = s.selection; if (!sel) return { ...s, toast: T('Erst einen Zeitbereich im Lineal markieren') };
      const flt = (c: Clip) => (s.selTracks.length ? s.selTracks.includes(c.trackId) : true);
      if (a.op === 'cut') { const c1 = reducer({ ...s, selClips: [], toast: null }, { type: 'copy' }); const d = reducer({ ...c1, selClips: [] }, { type: 'delete_clips', single: true }); return { ...d, clipboard: c1.clipboard, toast: T('Bereich ausgeschnitten') }; }
      if (a.op === 'delete') return reducer({ ...s, selClips: [] }, { type: 'delete_clips', single: true });
      const r = splitRange(s, sel.a, sel.b, flt);
      if (!r.mids.length) return { ...s, toast: T('Im Bereich liegt kein Clip') };
      const mids = new Set(r.mids);
      if (a.op === 'mute') return { ...s, clips: r.clips.map((c) => (mids.has(c.id) ? { ...c, muted: true } : c)), toast: T(`Bereich stummgeschaltet (${mids.size} Clip-Stücke)`) };
      return { ...s, clips: r.clips.map((c) => (mids.has(c.id) ? { ...c, muted: undefined, gainDb: clamp(Math.round((-0.1 - simPeak(c.id)) * 10) / 10, -48, 12) } : c)), toast: T('Bereich normalisiert auf −0,1 dBFS (Spitzenpegel simuliert)') };
    }
    case 'lib_insert': {
      if (locked) return lockToast();
      const tk = s.takes.find((t) => t.id === a.takeId); if (!tk) return s;
      const at = Math.max(0, a.at); const dur = tk.dur - (tk.trimmed ?? 0);
      const trs = s.tracks.filter((t) => tk.trackIds.includes(t.id));
      if (!trs.length) return { ...s, toast: T('Die Spuren dieses Takes gibt es nicht mehr') };
      if (s.clips.some((o) => trs.some((t) => t.id === o.trackId) && o.start < at + dur - 0.01 && o.start + o.dur > at + 0.01)) return { ...s, toast: T('Ziel belegt: an dieser Position liegen schon Clips (Cursor verschieben)') };
      const clips: Clip[] = trs.map((t) => ({ id: uid('clip'), trackId: t.id, takeId: tk.id, start: at, dur, srcOffset: tk.trimmed ?? 0, gainDb: 0, refAlign: at - (tk.trimmed ?? 0), chOffset: new Array(nch(t.format)).fill(0) }));
      return { ...s, clips: [...s.clips, ...clips], selClips: clips.map((c) => c.id), toast: T(`${tk.name} eingesetzt bei ${at.toFixed(1)} s`) };
    }
    case 'create_group': {
      if (locked) return lockToast();
      const name = a.name.trim() || `Gruppe ${s.groups.length + 1}`;
      return { ...s, groups: [...s.groups, { id: uid('g'), name, color: a.color, collapsed: false }], toast: T(`Gruppe ${name} erstellt`) };
    }
    case 'connect_input': {
      if (locked) return lockToast();
      const tr = s.tracks.find((t) => t.id === a.trackId); if (!tr) return s;
      if (s.recording?.trackIds.includes(tr.id)) return { ...s, toast: T('Spur nimmt auf: Verbindung kann jetzt nicht geändert werden') };
      if (tr.armed) return { ...s, toast: T('Spur ist scharf: Verbindung erst nach dem Entschärfen ändern') };
      const sd = a.sender;
      if (!sd) return { ...s, tracks: s.tracks.map((t) => (t.id === tr.id ? { ...t, conn: null } : t)), toast: T(`${tr.name}: nichts verbunden`) };
      const others = sumConn(s, tr.id);
      if (others + sd.ch > MAX_CONN_CH) return { ...s, toast: T(`Verbindung abgelehnt: ${others + sd.ch} von maximal ${MAX_CONN_CH} Kanälen (Summe aller verbundenen Spuren)`) };
      const fmt = formatForCh(sd.ch);
      let clips = s.clips;
      if (fmt !== tr.format) clips = clips.map((c) => (c.trackId === tr.id ? { ...c, fmt: c.fmt ?? tr.format } : c)).map((c) => (c.trackId === tr.id && c.fmt === fmt ? { ...c, fmt: undefined } : c));
      const nt: Track = { ...tr, conn: sd, format: fmt, expanded: fmt === 'mono' ? false : tr.expanded, name: tr.nameUser ? tr.name : sd.name };
      return { ...s, clips, tracks: s.tracks.map((t) => (t.id === tr.id ? nt : t)), toast: T(`${nt.name} verbunden mit ${sd.name} (${sd.ch} ch → ${FORMAT_LABEL[fmt]})`) };
    }
    case 'create_track': {
      if (locked) return lockToast();
      const id = uid('t');
      const typed = a.name.trim(); const userName = !!typed && !/^Spur \d+$/.test(typed);
      const sd = a.sender ?? null;
      if (sd && sumConn(s) + sd.ch > MAX_CONN_CH) return { ...s, toast: T(`Verbindung abgelehnt: ${sumConn(s) + sd.ch} von maximal ${MAX_CONN_CH} Kanälen`) };
      const name = (!userName && sd ? sd.name : typed) || `Spur ${s.tracks.length + 1}`;
      const fmt = sd ? formatForCh(sd.ch) : a.format;
      const tr: Track = { id, name, format: fmt, groupId: a.groupId, kind: 'music', armed: false, thru: true, mute: false, solo: false, monitor: false, expanded: false, folded: false, input: a.input, conn: sd, nameUser: userName, nmos: mockUuid(id) };
      // direkt hinter der letzten Spur der Gruppe einordnen
      const idx = s.tracks.map((t) => t.groupId).lastIndexOf(a.groupId);
      const tracks = [...s.tracks]; tracks.splice(idx + 1, 0, tr);
      return { ...s, tracks, selTracks: [id], toast: T(`Spur ${name} (${FORMAT_LABEL[fmt]}) erstellt`) };
    }
    case 'csv_apply': {
      if (locked) return lockToast();
      let groups = s.groups; let tracks = s.tracks; let n = 0;
      for (const r of a.rows) {
        let gid: string | undefined;
        if (r.group !== undefined) {
          let g = groups.find((x) => x.name.toLowerCase() === r.group!.toLowerCase());
          if (!g) { g = { id: uid('g'), name: r.group, color: SWATCHES[groups.length % SWATCHES.length], collapsed: false }; groups = [...groups, g]; }
          gid = g.id;
        }
        tracks = tracks.map((t) => {
          if (t.id !== r.trackId) return t;
          const fmt = r.format && r.format !== t.format && !s.clips.some((c) => c.trackId === t.id) ? r.format : t.format;
          return { ...t, name: r.name ?? t.name, nameUser: t.nameUser || (r.name !== undefined && r.name !== t.name), groupId: gid ?? t.groupId, format: fmt, expanded: fmt === 'mono' ? false : t.expanded };
        });
        n++;
      }
      // Gruppenreihenfolge der Spuren stabil halten: nach Gruppen sortieren
      const gi = new Map(groups.map((g, i) => [g.id, i]));
      tracks = [...tracks].sort((x, y) => (gi.get(x.groupId)! - gi.get(y.groupId)!));
      return { ...s, groups, tracks, toast: T(`${n} Zeile(n) aus CSV übernommen`) };
    }
    case 'project_load': {
      if (locked) return lockToast();
      const d = a.data as unknown as Pick<State, 'groups' | 'tracks' | 'clips' | 'takes' | 'markers'> & { settings?: Partial<Settings> };
      return {
        ...s, groups: d.groups, tracks: d.tracks, clips: d.clips, takes: d.takes, markers: d.markers,
        selClips: [], selTracks: [], selection: null, loop: null, loopOn: false, selMarker: null, cursor: 0, recN: Math.max(s.recN, ...d.takes.map((t) => t.rec ?? 0)),
        toast: T('Projekt importiert'),
      };
    }
    case 'ring_tick': {
      const rec = s.recording; if (!rec || !rec.ring) return s;
      const limit = ringLimitSec(s, dataRate(s, rec.trackIds));
      if (!isFinite(limit)) return s;
      const seg = ringSegSec(limit);
      let st = s; let guard = 0;
      while (guard++ < 30) {
        const r = st.recording!;
        const vis = (t: Take) => t.dur - (t.trimmed ?? 0);
        const ringTakes = [...st.takes].filter((t) => t.ring).sort((x, y) => x.seq - y.seq);
        const cur = Math.max(0, a.t - r.start);
        const total = ringTakes.reduce((acc, t) => acc + vis(t), 0) + cur;
        if (total <= limit + 1e-6) break;
        const cand = ringTakes.find((t) => vis(t) > 0.01 && !(st.settings.ring.protect && !t.bad));
        if (cand) {
          const cut = Math.min(seg, vis(cand));
          const { kept } = carve(st.clips, cand.start, cand.start + cut, (c) => c.takeId === cand.id);
          const left = vis(cand) - cut;
          if (left <= 0.01) st = { ...st, clips: kept.filter((c) => c.takeId !== cand.id), takes: st.takes.filter((t) => t.id !== cand.id), toast: T(`Ringaufnahme: ${cand.name} vollständig überschrieben`) };
          else st = { ...st, clips: kept, takes: st.takes.map((t) => (t.id === cand.id ? { ...t, start: t.start + cut, trimmed: (t.trimmed ?? 0) + cut } : t)) };
        } else {
          const cut = Math.min(seg, cur);
          if (cut <= 0) break;
          st = {
            ...st, clips: st.clips.map((c) => (c.takeId === r.takeId ? { ...c, start: c.start + cut, srcOffset: c.srcOffset + cut, refAlign: c.refAlign + cut } : c)),
            recording: { ...r, start: r.start + cut },
          };
        }
      }
      return st;
    }
    case 'set_settings': return { ...s, settings: { ...s.settings, ...a.patch } };
    case 'set_ring': {
      if (locked) return lockToast();
      return { ...s, settings: { ...s.settings, ring: { ...s.settings.ring, ...a.patch } } };
    }
    case 'listen_toggle': {
      const on = a.keys.every((k) => k in s.listen);
      const listen = { ...s.listen };
      for (const k of a.keys) { if (on) delete listen[k]; else if (!(k in listen)) listen[k] = { lvl: 0, pan: 0 }; }
      return { ...s, listen };
    }
    case 'listen_set': return { ...s, listen: { ...s.listen, [a.key]: { ...(s.listen[a.key] ?? { lvl: 0, pan: 0 }), ...a.patch } } };
    case 'toast': return { ...s, toast: T(a.msg, a.ms) };
    case 'live_state': return liveState(s, a);
    case 'clip_commit': return s;
  }
}

// ---------------------------------------------------------------- Live-Modus (Zustand vom Backend, SPECIFICATION.md 13.2)
/** Anzeige-relevanter Teil eines Eingangs (Zähler ändern die Spur nicht, nur lastError) */
const inputSig = (i: BeInput) => JSON.stringify([i.label, i.name, i.nameUser, i.format, i.channels, i.armed, i.armedUnconnected, i.connection, i.live?.lastError ?? null, i.thru ?? true, i.thruLive?.active ?? false, i.thruLive?.lastError ?? null]);
const ovSig = (t: Track) => `${t.groupId}|${t.mute}|${t.solo}|${t.expanded}|${t.folded}|${t.color ?? ''}|${t.height ?? ''}`;
function liveState(s: State, a: Extract<Action, { type: 'live_state' }>): State {
  const v = a.view ?? null;
  const groups = v ? v.groups : s.groups.length ? s.groups : [liveGroup()];
  const first = groups[0].id;
  const byId = new Map(s.tracks.map((t) => [t.id, t]));
  const rank = new Map((v?.order ?? []).map((id, k) => [id, k]));
  const ins = v ? [...a.inputs].sort((x, y) => (rank.get(x.id) ?? 1e9) - (rank.get(y.id) ?? 1e9) || x.number - y.number) : a.inputs;
  const mapped = ins.map((i) => {
    const old = byId.get(i.id); const ov = v?.overlay.get(i.id);
    const fresh = trackFromInput(i, old, ov, first);
    return old?.be && inputSig(old.be) === inputSig(i) && ovSig(old) === ovSig(fresh) ? old : fresh;
  });
  const same = mapped.length === s.tracks.length && mapped.every((t, k) => t === s.tracks[k]);
  const tracks = same ? s.tracks : mapped;
  const clips = v ? v.clips : s.clips.length ? [] : s.clips;
  const ids = new Set(clips.map((c) => c.id));
  let next: State = {
    ...s, tracks, groups, mode: a.mode, timebase: 'rec', takes: v ? v.takes : s.takes.length ? [] : s.takes, clips,
    markers: v ? v.markers : s.markers.length ? [] : s.markers, envs: v ? v.envs : s.envs,
    selClips: s.selClips.every((id) => ids.has(id)) ? s.selClips : s.selClips.filter((id) => ids.has(id)),
    selMarker: s.selMarker && v && !v.markers.some((m) => m.id === s.selMarker) ? null : s.selMarker,
  };
  if (a.rec) {
    const t0 = a.now - a.elapsed * 1000; const st = a.recStart ?? 0;
    if (!s.recording || s.recording.takeId !== a.rec.takeId) {
      const trackIds = tracks.filter((t) => t.armed && t.be && (t.be.connection.state === 'connected' || t.be.connection.state === 'no_signal')).map((t) => t.id);
      next = { ...next, recording: { takeId: a.rec.takeId, start: st, origStart: st, trackIds, ring: false }, playing: true, playFrom: st, playStartedAt: t0, cursor: st, selClips: [] };
    } else if (Math.abs(s.playStartedAt - t0) > 250) next = { ...next, playStartedAt: t0 };
  } else if (s.recording) {
    next = { ...next, recording: null, playing: false, cursor: Math.max(0, s.playFrom + (a.now - s.playStartedAt) / 1000), cutCursor: null };
  }
  return next;
}
/** Startzustand im Live-Modus: leer, bis der Server den Zustand liefert (keine Demodaten) */
export const liveSeed = (): State => ({ ...seedState(), groups: [], tracks: [], clips: [], takes: [], markers: [], cursor: 0, timebase: 'rec' });
export const initLiveHist = (): Hist => ({ s: liveSeed(), past: [], future: [], key: '', at: 0 });

// ---------------------------------------------------------------- Seed
export function seedState(): State {
  const groups: Group[] = [
    { id: 'g-sprache', name: 'Sprache', color: '#3fb6a8', collapsed: false },
    { id: 'g-drums', name: 'Drums', color: '#c0569b', collapsed: false },
    { id: 'g-band', name: 'Band', color: '#8a7bd8', collapsed: false },
    { id: 'g-publikum', name: 'Publikum', color: '#5aa469', collapsed: false },
    { id: 'g-playback', name: 'Playback', color: '#4f8fd6', collapsed: false },
  ];
  let inp = 0;
  const mk = (id: string, name: string, format: Format, groupId: string, kind: SigKind, armed = false): Track => ({
    id, name, format, groupId, kind, armed, thru: true, mute: false, solo: false, monitor: false, expanded: false, folded: false, input: INPUTS[inp++ % INPUTS.length], nmos: mockUuid(id), nameUser: true,
    conn: { id: 'demo-' + id, name, ch: FORMAT_CH[format].length, silent: id === 't-g2' },
  });
  const tracks: Track[] = [
    mk('t-mod', 'Moderation', 'mono', 'g-sprache', 'speech', true),
    mk('t-g1', 'Gast 1', 'mono', 'g-sprache', 'speech', true),
    mk('t-g2', 'Gast 2', 'mono', 'g-sprache', 'speech', true),
    mk('t-kick', 'Kick', 'mono', 'g-drums', 'kick', true),
    mk('t-snare', 'Snare', 'mono', 'g-drums', 'snare', true),
    mk('t-hat', 'HiHat', 'mono', 'g-drums', 'hat', true),
    mk('t-tom1', 'Tom 1', 'mono', 'g-drums', 'tom', true),
    mk('t-tom2', 'Tom 2', 'mono', 'g-drums', 'tom', true),
    mk('t-oh', 'Overhead', 'mono', 'g-drums', 'oh', true),
    mk('t-keys', 'Keys', 'stereo', 'g-band', 'music'),
    mk('t-git', 'Gitarre', 'stereo', 'g-band', 'music'),
    mk('t-lcr', 'Front LCR', '3.0', 'g-band', 'music'),
    mk('t-pubst', 'Publikum Stereo', 'stereo', 'g-publikum', 'amb', true),
    mk('t-pub51', 'Publikum Surround', '5.1', 'g-publikum', 'amb'),
    mk('t-room', 'Raum Atmos', '5.1.4', 'g-publikum', 'amb'),
    mk('t-plst', 'Playback Stereo', 'stereo', 'g-playback', 'play'),
    mk('t-pl51', 'Playback Stem', '5.1', 'g-playback', 'play'),
    mk('t-atmos', 'Atmos Bed', '7.1.4', 'g-playback', 'play'),
  ];
  const byGroup = (...g: string[]) => tracks.filter((t) => g.includes(t.groupId)).map((t) => t.id);
  const all = tracks.map((t) => t.id);
  const defs: { n: number; name: string; note: string; start: number; dur: number; bad: boolean; trackIds: string[]; wall: string }[] = [
    { n: 1, name: 'Take 1', note: 'Soundcheck', start: 6, dur: 48, bad: false, trackIds: all, wall: '14:02:11' },
    { n: 2, name: 'Take 2', note: 'Song 1 – Intro und Strophe', start: 62, dur: 66, bad: false, trackIds: all, wall: '14:11:40' },
    { n: 3, name: 'Take 3', note: 'Wiederholung, Einsatz verpasst', start: 136, dur: 32, bad: true, trackIds: byGroup('g-drums', 'g-band'), wall: '14:19:05' },
    { n: 4, name: 'Take 4', note: 'Ansage und Applaus', start: 176, dur: 30, bad: false, trackIds: byGroup('g-sprache', 'g-publikum', 'g-playback'), wall: '14:26:32' },
  ];
  const takes: Take[] = defs.map((d, i) => ({
    id: `take-${d.n}`, n: d.n, name: d.name, note: d.note, start: d.start, dur: d.dur, bad: d.bad, trackIds: d.trackIds, rec: 0,
    groupIds: [...new Set(tracks.filter((t) => d.trackIds.includes(t.id)).map((t) => t.groupId))], seq: i + 1, wall: d.wall,
  }));
  const clips: Clip[] = [];
  for (const tk of takes) {
    for (const tid of tk.trackIds) {
      const tr = tracks.find((t) => t.id === tid)!;
      clips.push({ id: uid('clip'), trackId: tid, takeId: tk.id, start: tk.start, dur: tk.dur, srcOffset: 0, gainDb: 0, refAlign: tk.start, chOffset: new Array(nch(tr.format)).fill(0) });
    }
  }
  const find = (take: string, track: string) => clips.find((c) => c.takeId === take && c.trackId === track)!;
  find('take-2', 't-kick').gainDb = 2.5;
  find('take-2', 't-mod').gainDb = -3;
  find('take-2', 't-snare').start += 0.012; // Demo: 12 ms Versatz
  find('take-2', 't-pub51').chOffset[4] = -0.003; // Demo: Ls 3 ms früher
  // Take 2: Moderation wurde einmal geteilt
  const mod = find('take-2', 't-mod');
  const right = { ...mod, id: uid('clip'), start: 100, srcOffset: 38, dur: mod.dur - 38, chOffset: [0] };
  mod.dur = 38; clips.push(right);
  const markers: Marker[] = [
    { id: 'm1', t: 6, name: 'Take 1 · Soundcheck' }, { id: 'm2', t: 62, name: 'Take 2 · Song 1' },
    { id: 'm3', t: 136, name: 'Take 3 · schlecht' }, { id: 'm4', t: 176, name: 'Take 4 · Applaus' },
  ];
  return {
    mode: 'edit', groups, tracks, clips, takes, markers, envs: [], dragNote: null, learnOn: false, cutCursor: null,
    cursor: 212, playing: false, playFrom: 0, playStartedAt: 0, recording: null, recN: 0,
    pps: 4.4, snapOn: true, snap: 0.5, level: 'group', follow: true, center: false,
    selection: null, loop: null, loopOn: false, selClips: [], selTracks: [], clipboard: null,
    selLevel: 'group', selCh: null, selMulti: false, selAnchor: null, selMarker: null,
    timebase: 'rec', settings: loadSettings(), takeDialog: null, confirm: null, dialog: null, toast: null,
    libHiddenGroups: [], hideBad: false, panelTab: 'library', libNewestFirst: false, scrollReq: null,
    listen: {}, listenSrc: 'live',
  };
}

// ---------------------------------------------------------------- Undo/Redo (nur Bearbeitung, nicht Aufnahme)
interface Snap { groups: Group[]; tracks: Track[]; clips: Clip[]; takes: Take[]; markers: Marker[]; envs: Env[]; recN: number }
export interface Hist { s: State; past: Snap[]; future: Snap[]; key: string; at: number }
export const initHist = (): Hist => ({ s: seedState(), past: [], future: [], key: '', at: 0 });
const snapOf = (s: State): Snap => ({ groups: s.groups, tracks: s.tracks, clips: s.clips, takes: s.takes, markers: s.markers, envs: s.envs, recN: s.recN });
const EDIT = new Set<Action['type']>(['split', 'delete_clips', 'duplicate', 'cut', 'paste', 'clip_edit', 'patch_clips', 'sync_clip', 'set_clip_color',
  'move_marker', 'rename_marker', 'add_marker', 'del_marker', 'reorder', 'track_height', 'update_track', 'update_group', 'create_group', 'create_track',
  'csv_apply', 'project_load', 'move_to_track', 'toggle_bad', 'connect_input', 'drag_copy', 'set_clip_bad', 'clip_fade', 'env_set', 'range_op', 'lib_insert']);
const coalesceKey = (a: Action): string => {
  switch (a.type) {
    case 'clip_edit': return `ce:${a.id}:${a.target}:${a.ch ?? ''}`;
    case 'patch_clips': return `pc:${a.patches.map((p) => p.id).join(',')}`;
    case 'move_marker': return `mm:${a.id}`;
    case 'track_height': return `th:${a.id}`;
    default: return '';
  }
};
/** Stellt einen Stand wieder her; Aufnahmen, die seither entstanden sind, bleiben erhalten */
function restore(cur: State, sn: Snap): State {
  const newTakes = cur.takes.filter((t) => t.rec > sn.recN);
  const ids = new Set(newTakes.map((t) => t.id));
  const keepClips = cur.clips.filter((c) => ids.has(c.takeId));
  const keepMarkers = cur.markers.filter((m) => (m.rec ?? 0) > sn.recN);
  const clips = [...sn.clips.filter((c) => !ids.has(c.takeId)), ...keepClips];
  const cs = new Set(clips.map((c) => c.id));
  return {
    ...cur, envs: sn.envs, groups: sn.groups, tracks: sn.tracks, clips, takes: [...sn.takes.filter((t) => !ids.has(t.id)), ...newTakes],
    markers: [...sn.markers, ...keepMarkers].sort((x, y) => x.t - y.t),
    selClips: cur.selClips.filter((x) => cs.has(x)), selTracks: cur.selTracks.filter((x) => sn.tracks.some((t) => t.id === x)), selMarker: null,
  };
}
export function histReducer(h: Hist, a: Action): Hist {
  if (a.type === 'undo' || a.type === 'redo') {
    if (h.s.mode === 'show') return { ...h, s: reducer(h.s, { type: 'toast', msg: LOCK_MSG }) };
    const from = a.type === 'undo' ? h.past : h.future;
    if (!from.length) return { ...h, s: reducer(h.s, { type: 'toast', msg: a.type === 'undo' ? 'Nichts zum Rückgängigmachen' : 'Nichts zum Wiederherstellen' }) };
    const sn = from[from.length - 1];
    const other = [...(a.type === 'undo' ? h.future : h.past), snapOf(h.s)];
    const s = reducer(restore(h.s, sn), { type: 'toast', msg: a.type === 'undo' ? 'Rückgängig' : 'Wiederhergestellt' });
    return a.type === 'undo' ? { s, past: from.slice(0, -1), future: other, key: '', at: 0 } : { s, past: other, future: from.slice(0, -1), key: '', at: 0 };
  }
  const next = reducer(h.s, a);
  if (next === h.s) return h;
  if (h.s.recording && !next.recording) {
    // Overwrite beim Stop: ein Undo-Schritt, der die überschriebenen Clips zurückbringt (die Aufnahme selbst bleibt)
    const rt = h.s.recording.takeId; const byId = new Map(next.clips.map((c) => [c.id, c]));
    const others = h.s.clips.filter((c) => c.takeId !== rt);
    const carved = others.some((c) => { const n = byId.get(c.id); return !n || n.dur !== c.dur || n.start !== c.start; }) || next.clips.length > h.s.clips.length;
    if (carved) return { s: next, past: [...h.past.slice(-199), { ...snapOf(h.s), clips: others, recN: h.s.recN - 1 }], future: [], key: '', at: Date.now() };
  }
  if (a.type === 'delete_take') {
    // Endgültig: kein Undo-Schritt, und der Take wird auch aus allen alten und neuen Verlaufsständen entfernt
    const tid = a.takeId; const purge = (sn: Snap): Snap => ({ ...sn, takes: sn.takes.filter((t) => t.id !== tid), clips: sn.clips.filter((c) => c.takeId !== tid) });
    return { ...h, s: next, past: h.past.map(purge), future: h.future.map(purge), key: '' };
  }
  if (EDIT.has(a.type) && (next.envs !== h.s.envs || next.groups !== h.s.groups || next.tracks !== h.s.tracks || next.clips !== h.s.clips || next.takes !== h.s.takes || next.markers !== h.s.markers)) {
    const now = Date.now(); const key = coalesceKey(a);
    if (a.type === 'project_load') return { s: next, past: [], future: [], key: '', at: now };
    if (key && key === h.key && now - h.at < 600) return { ...h, s: next, at: now };
    return { s: next, past: [...h.past.slice(-199), snapOf(h.s)], future: [], key, at: now };
  }
  return { ...h, s: next };
}
