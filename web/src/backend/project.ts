import type { BeClip, BeColl, BeDelta, BeEnv, BeGroup, BeMarker, BeOutcome, BeProject, BeTake, BeTakeMeta, BeTrackP, BeInput } from './api';
import { isFormat, type Clip, type Env, type Format, type Group, type Marker, type Take } from '../types';
import { LIVE_GROUP_ID, liveGroup } from './map';

/** Projekt im Live-Modus (SPECIFICATION.md 12.7, 13.2): Zustand des Backends in Frames (48 kHz), Umrechnung in die Sekunden der Oberfläche.
 *  Hier liegt nur Zustand und Umrechnung; die Abbildung der Aktionen auf Kommandos steht in edit.ts. */
export const SR = 48000;
export const sec = (frames: number) => frames / SR;
export const frames = (s: number) => Math.round(s * SR);

// ---------------------------------------------------------------- Nullpunkt der Zeitachse
/** Die Oberfläche zeigt die Zeit ab dem Anfang des Projekts (12.7: absolute Positionen auf dem Takt, "Zeit relativ zu einem Projektanfang: TODO_").
 *  Annahme: Nullpunkt = frühester Clip (auch ein laufender) oder Aufnahmestart; er sinkt nur, wenn etwas Früheres entsteht (die Anzeige springt nie nach links). Ohne Inhalt 0. */
let origin: number | null = null;
export const getOrigin = (): number => origin ?? 0;
export const hasOrigin = () => origin !== null;
let originGen = 0;
/** Meldet eine Position; liefert true, wenn sich der Nullpunkt dadurch geändert hat */
export function noteOrigin(fr: number): boolean {
  if (origin === null || fr < origin) { origin = fr; originGen++; return true; }
  return false;
}
/** Frames auf der Zeitachse der Oberfläche (Sekunden) und zurück */
export const toUi = (fr: number) => (fr - getOrigin()) / SR;
export const toFr = (s: number) => getOrigin() + Math.round(s * SR);
export const resetProject = () => { origin = null; originGen++; proj = null; liveClips = []; };

// ---------------------------------------------------------------- Zustand des Projekts
let proj: BeProject | null = null;
/** Virtuelle Clips der laufenden Aufnahme (`live: true`, 12.7): nicht Teil des Projekts, nicht in den Änderungen */
let liveClips: BeClip[] = [];
export const getProject = () => proj;
export const getLiveClips = () => liveClips;
export const rawClip = (id: string): BeClip | undefined => proj?.clips.find((c) => c.id === id);

function settle(p: BeProject) {
  for (const c of p.clips) noteOrigin(c.start);
  for (const c of liveClips) noteOrigin(c.start);
}
/** Ganzes Projekt (GET /project); die virtuellen Clips der Aufnahme werden abgetrennt */
export function setProject(p: BeProject) {
  liveClips = p.clips.filter((c) => c.live);
  proj = { ...p, clips: p.clips.filter((c) => !c.live) };
  settle(proj);
}
export function clearLive() { liveClips = []; }

function merge<T extends { id: string }>(list: T[], c: BeColl<T> | undefined, order?: string[]): T[] {
  if (!c && !order) return list;
  let out = list;
  if (c) {
    const rm = new Set(c.remove ?? []);
    const up = new Map((c.upsert ?? []).map((x) => [x.id, x]));
    out = out.filter((x) => !rm.has(x.id)).map((x) => up.get(x.id) ?? x);
    for (const [id, x] of up) if (!out.some((o) => o.id === id)) out.push(x);
  }
  if (order) { const pos = new Map(order.map((id, i) => [id, i])); out = [...out].sort((a, b) => (pos.get(a.id) ?? 1e9) - (pos.get(b.id) ?? 1e9)); }
  return out;
}
const byTime = <T extends { id: string }>(k: (x: T) => number) => (a: T, b: T) => k(a) - k(b) || a.id.localeCompare(b.id);

/** Wendet eine Änderung an. true = angewendet oder schon bekannt; false = Lücke in der Revision (neu laden) */
export function applyOutcome(o: { revision: number; canUndo: boolean; canRedo: boolean; changed?: boolean; delta?: BeDelta }): boolean {
  if (!proj) return false;
  if (o.revision <= proj.revision) return true; // schon angewendet (Antwort und WebSocket melden dieselbe Revision)
  if (o.revision !== proj.revision + 1 || !o.delta) return false;
  const d = o.delta;
  const next: BeProject = {
    ...proj, revision: o.revision, canUndo: o.canUndo, canRedo: o.canRedo,
    groups: merge(proj.groups, d.groups, d.order?.groups), tracks: merge(proj.tracks, d.tracks, d.order?.tracks),
    takes: merge(proj.takes, d.takes), clips: merge(proj.clips, d.clips).sort(byTime((c: BeClip) => c.start)),
    markers: merge(proj.markers, d.markers).sort(byTime((m: BeMarker) => m.t)), envs: merge(proj.envs, d.envs),
  };
  proj = next; settle(next);
  return true;
}
export const setCan = (canUndo: boolean, canRedo: boolean) => { if (proj) proj = { ...proj, canUndo, canRedo }; };

// ---------------------------------------------------------------- Umrechnung in die Typen der Oberfläche
const clipCache = new WeakMap<BeClip, { gen: number; c: Clip }>();
function asFormat(f: string | undefined): Format | undefined { return f && isFormat(f) ? f : undefined; }
export function clipToUi(c: BeClip): Clip {
  const hit = clipCache.get(c); if (hit && hit.gen === originGen) return hit.c;
  const u: Clip = {
    id: c.id, trackId: c.trackId, takeId: c.takeId, start: toUi(c.start), dur: sec(c.dur), srcOffset: sec(c.srcOffset), gainDb: c.gainDb, refAlign: toUi(c.refAlign),
    chOffset: c.chOffset.map(sec),
  };
  if (c.fmt) u.fmt = asFormat(c.fmt);
  if (c.color) u.color = c.color;
  if (c.muted) u.muted = true;
  if (c.bad !== undefined && c.bad !== null) u.bad = c.bad;
  if (c.fadeIn > 0) u.fadeIn = sec(c.fadeIn);
  if (c.fadeOut > 0) u.fadeOut = sec(c.fadeOut);
  if (c.fadeIn > 0) u.fadeInShape = c.fadeInShape;
  if (c.fadeOut > 0) u.fadeOutShape = c.fadeOutShape;
  if (c.chTaken && c.chTaken.length) u.chTaken = c.chTaken;
  if (c.src) u.src = { trackId: c.src.trackId, ch: c.src.ch };
  clipCache.set(c, { gen: originGen, c: u });
  return u;
}
export const markerToUi = (m: BeMarker): Marker => ({ id: m.id, t: Math.max(0, toUi(m.t)), name: m.name });
export const envToUi = (e: BeEnv): Env => ({ id: e.id, a: toUi(e.a), b: toUi(e.b), gainDb: e.gainDb, fadeIn: sec(e.fadeIn), fadeOut: sec(e.fadeOut), inShape: e.inShape, outShape: e.outShape });
export const groupToUi = (g: BeGroup): Group => ({ id: g.id, name: g.name, color: g.color, collapsed: g.collapsed });

/** Eigenschaften einer Spur, die das Projekt hält (der Rest kommt vom Eingang) */
export interface TrackOverlay { groupId: string; color?: string; height?: number; mute: boolean; solo: boolean; expanded: boolean; folded: boolean }
export interface ProjView {
  revision: number; canUndo: boolean; canRedo: boolean; groups: Group[]; overlay: Map<string, TrackOverlay>; order: string[];
  clips: Clip[]; takes: Take[]; markers: Marker[]; envs: Env[];
}
const wall = (unix: number) => new Date(unix * 1000).toLocaleTimeString('de-CH', { hour: '2-digit', minute: '2-digit', second: '2-digit' });
const fmtOfTrack = (p: BeTrackP) => p.format;
void fmtOfTrack;

/** Takes der Bibliothek mit der Überlagerung des Projekts (Name, Notiz, schlecht) als Take der Oberfläche; `n` und `seq` folgen der Aufnahmezeit */
export function takesToUi(takes: BeTake[], p: BeProject | null, overlay: Map<string, TrackOverlay>, groups: Group[]): Take[] {
  const meta = new Map((p?.takes ?? []).map((m) => [m.id, m]));
  const sorted = [...takes].sort((a, b) => a.createdUnix - b.createdUnix || a.id.localeCompare(b.id));
  const gid = new Set(groups.map((g) => g.id));
  return sorted.map((tk, i) => {
    const m: BeTakeMeta | undefined = meta.get(tk.id);
    const slots = [...new Set(tk.files.map((f) => f.slot))];
    const groupIds = [...new Set(slots.map((s) => overlay.get(s)?.groupId).filter((g): g is string => !!g && gid.has(g)))];
    const sr = tk.sampleRate || SR;
    const t: Take = {
      id: tk.id, n: i + 1, name: m?.name ?? tk.name, note: m?.note ?? '', start: toUi(tk.startIndex), dur: tk.durationFrames === null ? 1e9 : tk.durationFrames / sr,
      bad: !!m?.bad, groupIds, trackIds: slots, seq: i + 1, wall: wall(tk.createdUnix), rec: i + 1,
    };
    if (tk.ring) t.ring = true;
    return t;
  });
}

/** Sicht für die Oberfläche: Gruppen, Spur-Überlagerung, Clips (mit den wachsenden virtuellen Clips), Marker, Hüllkurven, Takes */
let cache: { key: unknown[]; view: ProjView } | null = null;
export function buildView(takes: BeTake[], inputs: BeInput[]): ProjView | null {
  const p = proj; if (!p) return null;
  const recorded = new Map(inputs.map((i) => [i.id, i.live?.recordedFrames ?? 0]));
  const live = liveClips.map((c) => { const f = recorded.get(c.trackId); return f && f > c.dur ? { ...c, dur: f } : c; });
  const key = [p, takes, originGen, live.map((c) => c.dur).join(',')];
  if (cache && cache.key.every((k, i) => k === key[i])) return cache.view;
  const groups = p.groups.length ? p.groups.map(groupToUi) : [liveGroup()];
  const first = groups[0].id;
  const overlay = new Map<string, TrackOverlay>();
  for (const t of p.tracks) overlay.set(t.id, { groupId: groups.some((g) => g.id === t.groupId) ? t.groupId : first, color: t.color, height: t.height, mute: t.mute, solo: t.solo, expanded: t.expanded, folded: t.folded });
  const view: ProjView = {
    revision: p.revision, canUndo: p.canUndo, canRedo: p.canRedo, groups, overlay, order: p.tracks.map((t) => t.id),
    clips: [...p.clips, ...live].map(clipToUi), takes: takesToUi(takes, p, overlay, groups), markers: p.markers.map(markerToUi), envs: p.envs.map(envToUi),
  };
  cache = { key, view };
  return view;
}
export { LIVE_GROUP_ID };
export type { BeOutcome };
