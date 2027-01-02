import type { Dispatch } from 'react';
import { clipBad, editT, targetClips, type Action } from '../store';
import type { Clip, State } from '../types';
import { api, type BeClip, type BeClipPatch, type BeLevel, type BeOutcome } from './api';
import { getTakes, resync, runCmd, toast } from './live';
import { frames, getProject, hasOrigin, rawClip, toFr } from './project';

/** Abbildung der Bearbeitungsaktionen der Oberfläche auf die Projekt-API (SPECIFICATION.md 13.2, 12.7).
 *  Regel: was das Backend beantwortet, wird nicht vorab gesperrt; es wird erst nach der Antwort angezeigt. Vorschau nur beim Ziehen
 *  (Verschieben, Trimmen, Gain, Bereichsgriffe): sie bleibt lokal, beim Loslassen geht ein Kommando raus, bei Fehler gilt wieder der Serverzustand. */
const lvl = (single: boolean): BeLevel => (single ? 'block' : 'group');
const real = (ids: string[]) => ids.filter((id) => !id.startsWith('live-'));
const SEL = (raw: Dispatch<Action>) => (o: BeOutcome) => { if (o.created.length) raw({ type: 'select_clips', ids: o.created }); };

/** Zwischenablage: die Clips des Projekts in Frames (Einfügen schickt sie an `POST /clips/paste`) */
let clipboard: BeClip[] = [];
const copyToUi = (raw: Dispatch<Action>, cs: BeClip[]) => {
  clipboard = cs.map((c) => ({ ...c, live: undefined }));
  const t0 = Math.min(...cs.map((c) => c.start)), t1 = Math.max(...cs.map((c) => c.start + c.dur));
  raw({ type: 'set', patch: { clipboard: { clips: [], span: (t1 - t0) / 48000 } } });
  raw({ type: 'toast', msg: `${cs.length} Clip(s) kopiert` });
};

// Ziehen: Änderungen laufen über einen kurzen Stau, das Backend fasst sie per coalesce zu einem Undo-Schritt zusammen
let gainTimer: ReturnType<typeof setTimeout> | null = null; const gainPend = new Map<string, number>();
let envTimer: ReturnType<typeof setTimeout> | null = null; let envPend: { a: number; b: number; patch: Record<string, unknown> } | null = null;

function flushGain() {
  gainTimer = null;
  const by = new Map<number, string[]>();
  for (const [id, g] of gainPend) by.set(g, [...(by.get(g) ?? []), id]);
  gainPend.clear();
  void (async () => { for (const [g, ids] of by) await runCmd(() => api.clips('patch', { clipIds: ids, level: 'block', patch: { gainDb: g }, coalesce: 'gain:' + ids.join(',') })); })();
}
function flushEnv() {
  envTimer = null; const e = envPend; envPend = null; if (!e) return;
  const p = e.patch; const body: Record<string, unknown> = { a: toFr(e.a), b: toFr(e.b), coalesce: 'env' };
  if (p.gainDb !== undefined) body.gainDb = p.gainDb;
  if (p.fadeIn !== undefined) body.fadeIn = frames(p.fadeIn as number);
  if (p.fadeOut !== undefined) body.fadeOut = frames(p.fadeOut as number);
  if (p.inShape !== undefined) body.inShape = p.inShape;
  if (p.outShape !== undefined) body.outShape = p.outShape;
  void runCmd(() => api.putEnv(body));
}

function patchClips(ids: string[], patch: BeClipPatch, level: BeLevel = 'block', after?: (o: BeOutcome) => void) {
  const c = real(ids); if (!c.length) return;
  void runCmd(() => api.clips('patch', { clipIds: c, level, patch }), after);
}
const cur = (s: State, id: string): Clip | undefined => s.clips.find((c) => c.id === id);

/** Bringt Gruppen- oder Spurreihenfolge des Ziehens auf einen Index-Befehl: das eine bewegte Element finden */
function reorderCmd(s: State, groups: { id: string }[], tracks: { id: string; groupId: string }[]) {
  const oldG = s.groups.map((g) => g.id), newG = groups.map((g) => g.id);
  const same = (x: string[], y: string[]) => x.length === y.length && x.every((v, i) => v === y[i]);
  if (!same(oldG, newG)) {
    const id = newG.find((g) => same(oldG.filter((x) => x !== g), newG.filter((x) => x !== g)));
    if (id) void runCmd(() => api.patchGroup(id, { index: newG.indexOf(id) }));
    return;
  }
  const grp = (list: { id: string; groupId: string }[], g: string) => list.filter((t) => t.groupId === g).map((t) => t.id);
  const moved = tracks.find((t) => s.tracks.find((o) => o.id === t.id)?.groupId !== t.groupId);
  if (moved) { const at = grp(tracks, moved.groupId).indexOf(moved.id); void runCmd(() => api.patchTrack(moved.id, { groupId: moved.groupId, index: at })); return; }
  for (const g of newG) {
    const o = grp(s.tracks, g), n = grp(tracks, g);
    if (same(o, n)) continue;
    const id = n.find((x) => same(o.filter((y) => y !== x), n.filter((y) => y !== x)));
    if (id) void runCmd(() => api.patchTrack(id, { index: n.indexOf(id) }));
    return;
  }
}

let lastMarker = { t: -1, at: 0 };
/** true = die Aktion wurde hier behandelt (ans Backend gegeben oder mit Meldung abgelehnt) */
export function handleEdit(a: Action, s: State, raw: Dispatch<Action>): boolean {
  const sel = SEL(raw);
  switch (a.type) {
    case 'undo': case 'redo':
      void runCmd(() => (a.type === 'undo' ? api.undo() : api.redo()), (o) => toast(o.changed ? (a.type === 'undo' ? 'Rückgängig gemacht' : 'Wiederhergestellt') : a.type === 'undo' ? 'Nichts zum Rückgängigmachen' : 'Nichts zum Wiederherstellen'));
      return true;
    case 'split': {
      const t = editT(s);
      if (t === null) { toast('Während der Aufnahme: erst den Schnittcursor im Lineal setzen'); return true; }
      const ids = real(targetClips(s, true));
      if (!ids.length) { toast('Kein Clip unter dem Cursor zum Teilen'); return true; }
      void runCmd(() => api.clips('split', { clipIds: ids, at: toFr(t), level: lvl(a.single) }), (o) => { if (!o.created.length) toast('Kein Clip unter dem Cursor zum Teilen'); else sel(o); });
      return true;
    }
    case 'delete_clips': case 'cut': {
      const ids = real(s.selClips);
      if (a.type === 'cut' && ids.length) { const cs = ids.map(rawClip).filter((c): c is BeClip => !!c); if (cs.length) copyToUi(raw, cs); }
      if (ids.length) { void runCmd(() => api.clips('delete', { clipIds: ids, level: lvl(a.single) })); return true; }
      if (!s.selection) return true;
      const sl = s.selection;
      void runCmd(() => api.range({ op: a.type === 'cut' ? 'cut' : 'delete', a: toFr(sl.a), b: toFr(sl.b), trackIds: s.selTracks.length ? s.selTracks : undefined }), (o) => {
        if (a.type === 'cut' && o.removed?.length) copyToUi(raw, o.removed); else toast(a.type === 'cut' ? 'Bereich ausgeschnitten' : 'Zeitbereich geleert');
      });
      return true;
    }
    case 'duplicate': {
      const ids = real(s.selClips);
      if (ids.length) { void runCmd(() => api.clips('duplicate', { clipIds: ids, level: lvl(a.single) }), sel); return true; }
      if (!s.selection) return true;
      const sl = s.selection; const len = sl.b - sl.a;
      void runCmd(() => api.range({ op: 'duplicate', a: toFr(sl.a), b: toFr(sl.b), trackIds: s.selTracks.length ? s.selTracks : undefined }), () => raw({ type: 'set_selection', sel: { a: sl.b, b: sl.b + len } }));
      return true;
    }
    case 'copy': {
      const ids = real(s.selClips);
      if (ids.length) { const cs = ids.map(rawClip).filter((c): c is BeClip => !!c); if (cs.length) { copyToUi(raw, cs); return true; } }
      if (!s.selection) { toast('Nichts zum Kopieren ausgewählt'); return true; }
      const sl = s.selection;
      void runCmd(() => api.range({ op: 'copy', a: toFr(sl.a), b: toFr(sl.b), trackIds: s.selTracks.length ? s.selTracks : undefined }), (o) => { if (o.removed?.length) copyToUi(raw, o.removed); else toast('Nichts zum Kopieren ausgewählt'); });
      return true;
    }
    case 'paste': {
      if (!clipboard.length) { toast('Zwischenablage leer'); return true; }
      const t = editT(s);
      if (t === null) { toast('Während der Aufnahme: erst den Schnittcursor im Lineal setzen'); return true; }
      void runCmd(() => api.clips('paste', { clips: clipboard, at: toFr(t) }), (o) => { sel(o); toast(`${o.created.length} Clip(s) eingefügt`); });
      return true;
    }
    case 'clip_commit': {
      const anchor = a.orig.find((c) => c.id === a.id) ?? cur(s, a.id); const now = cur(s, a.id);
      const raw0 = rawClip(a.id);
      if (!anchor || !now || !raw0) return true;
      const level = lvl(a.single);
      if (a.target === 'move') {
        if (a.ch !== undefined && a.chanLevel) { // einzelner Kanal: Versatz im Clip
          const off = now.chOffset.map(frames);
          if (off.every((v, i) => v === (raw0.chOffset[i] ?? 0))) return true;
          void runCmd(() => api.clips('patch', { clipIds: [a.id], level: 'block', patch: { chOffset: off }, coalesce: 'co:' + a.id }));
          return true;
        }
        const delta = frames(now.start - anchor.start);
        if (delta === 0) return true;
        const ids = real(a.orig.length ? a.orig.map((c) => c.id) : [a.id]);
        void runCmd(() => api.clips('move', { clipIds: ids, delta, copy: false, level, coalesce: 'mv:' + a.id }), (o) => { if (o.clamped) toast('Nicht weiter nach links: die Zeit beginnt bei 0'); });
        return true;
      }
      const start = a.target === 'trim-start';
      const to = start ? toFr(now.start) : toFr(now.start) + frames(now.dur);
      if (to === (start ? raw0.start : raw0.start + raw0.dur)) return true;
      void runCmd(() => api.clips('trim', { clipId: a.id, edge: start ? 'start' : 'end', to, level, coalesce: 'tr:' + a.id }), (o) => { if (o.clamped) toast(start ? 'Anfang lässt sich nicht weiter ziehen: Quellmaterial oder Mindestlänge 0,05 s' : 'Ende lässt sich nicht weiter ziehen: Quellmaterial oder Mindestlänge 0,05 s'); });
      return true;
    }
    case 'drag_copy': {
      const o0 = a.orig[0]; const n0 = o0 && cur(s, o0.id); if (!o0 || !n0) { resync(); return true; }
      const delta = frames(n0.start - o0.start); resync();
      if (delta === 0) return true;
      void runCmd(() => api.clips('move', { clipIds: real(a.orig.map((c) => c.id)), delta, copy: true, level: s.level === 'group' ? 'group' : 'block' }), sel);
      return true;
    }
    case 'restore_clips': resync(); if (a.msg) toast(a.msg); return true;
    case 'move_to_track': {
      const body: Record<string, unknown> = { clipId: a.id, start: toFr(a.start), trackId: a.trackId, copy: !!a.copy };
      if (a.ch !== null) body.ch = a.ch;
      if (a.toCh !== null) body.toRow = a.toCh;
      void runCmd(() => api.clips('drop', body), sel);
      return true;
    }
    case 'patch_clips': {
      if (s.mode === 'show') { raw({ type: 'toast', msg: 'Im Show-Mode gesperrt' }); return true; }
      const okKeys = a.patches.every((p) => Object.keys(p.patch).every((k) => k === 'gainDb'));
      if (!okKeys) return false;
      raw(a);
      for (const p of a.patches) if (!p.id.startsWith('live-')) gainPend.set(p.id, p.patch.gainDb as number);
      if (gainTimer) clearTimeout(gainTimer);
      gainTimer = setTimeout(flushGain, 150);
      return true;
    }
    case 'env_set': {
      if (s.mode === 'show') { raw(a); return true; }
      raw(a);
      envPend = { a: a.a, b: a.b, patch: { ...(envPend && envPend.a === a.a && envPend.b === a.b ? envPend.patch : {}), ...a.patch } };
      if (envTimer) clearTimeout(envTimer);
      envTimer = setTimeout(flushEnv, 150);
      return true;
    }
    case 'range_op': {
      const sl = s.selection; if (!sl) { raw(a); return true; }
      if (a.op === 'cut') return handleEdit({ type: 'cut', single: true }, { ...s, selClips: [] }, raw);
      if (a.op === 'delete') return handleEdit({ type: 'delete_clips', single: true }, { ...s, selClips: [] }, raw);
      void runCmd(() => api.range({ op: a.op, a: toFr(sl.a), b: toFr(sl.b), trackIds: s.selTracks.length ? s.selTracks : undefined }), (o) => { if (!o.created.length && !o.changed) toast('Im Bereich liegt kein Clip'); });
      return true;
    }
    case 'sync_clip': void runCmd(() => api.syncClip(a.id)); return true;
    case 'set_clip_color': patchClips(a.ids, { color: a.color ?? null }); return true;
    case 'set_clip_bad': patchClips(a.ids, { bad: a.bad === undefined ? null : a.bad }); return true;
    case 'clip_fade': patchClips(a.ids, a.side === 'in' ? { fadeIn: frames(a.len), ...(a.shape ? { fadeInShape: a.shape } : {}) } : { fadeOut: frames(a.len), ...(a.shape ? { fadeOutShape: a.shape } : {}) }); return true;
    case 'lib_insert': {
      const tk = getTakes().find((t) => t.id === a.takeId);
      const at = hasOrigin() || !tk ? toFr(a.at) : tk.startIndex + frames(Math.max(0, a.at));
      void runCmd(() => api.insertTake(a.takeId, { at }), sel);
      return true;
    }
    case 'toggle_bad': {
      const tk = s.takes.find((t) => t.id === a.takeId); if (!tk) return true;
      const cl = s.clips.filter((c) => c.takeId === a.takeId);
      const allBad = cl.length ? cl.every((c) => clipBad(s, c)) : tk.bad;
      void runCmd(() => api.patchProjectTake(a.takeId, { bad: !allBad }));
      return true;
    }
    case 'create_group': void runCmd(() => api.createGroup({ name: a.name.trim() || undefined, color: a.color }), (o) => toast(`Gruppe ${o.delta.groups?.upsert[0]?.name ?? ''} erstellt`)); return true;
    case 'update_group': {
      const k = Object.keys(a.patch);
      if (!k.length || !k.every((x) => x === 'name' || x === 'color')) return false;
      void runCmd(() => api.patchGroup(a.id, { name: a.patch.name, color: a.patch.color }));
      return true;
    }
    case 'group_flag': {
      if (a.flag === 'armed') return false;
      if (a.flag === 'collapsed') {
        const g = s.groups.find((x) => x.id === a.id); if (!g) return true;
        raw(a); void runCmd(() => api.patchGroup(a.id, { collapsed: !g.collapsed })); return true;
      }
      const f = a.flag; const mem = s.tracks.filter((t) => t.groupId === a.id); const all = mem.every((t) => t[f]);
      raw(a); for (const t of mem) void runCmd(() => api.patchTrack(t.id, { [f]: !all }));
      return true;
    }
    case 'track_flag': {
      if (a.flag !== 'mute' && a.flag !== 'solo' && a.flag !== 'expanded' && a.flag !== 'folded') return false;
      const t = s.tracks.find((x) => x.id === a.id); if (!t) return true;
      const f = a.flag; raw(a); void runCmd(() => api.patchTrack(a.id, { [f]: !t[f] }));
      return true;
    }
    case 'update_track': {
      const k = Object.keys(a.patch);
      if (k.length !== 1 || k[0] !== 'color') return false;
      void runCmd(() => api.patchTrack(a.id, { color: a.patch.color ?? null }));
      return true;
    }
    case 'track_height': raw(a); void runCmd(() => api.patchTrack(a.id, { height: a.h ?? null })); return true;
    case 'reorder': reorderCmd(s, a.groups, a.tracks); return true;
    case 'add_marker': {
      const now = Date.now(); if (lastMarker.t === a.t && now - lastMarker.at < 150) return true; lastMarker = { t: a.t, at: now };
      void runCmd(() => api.createMarker({ t: toFr(Math.max(0, a.t)) })); return true;
    }
    case 'move_marker': void runCmd(() => api.patchMarker(a.id, { t: toFr(Math.max(0, a.t)) })); return true;
    case 'rename_marker': { const n = a.name.trim(); if (n) void runCmd(() => api.patchMarker(a.id, { name: n })); return true; }
    case 'del_marker': void runCmd(() => api.deleteMarker(a.id)); return true;
    default: return false;
  }
}

/** Bibliothek: einen Take wieder von der Timeline nehmen */
export const takeRemove = (id: string) => { void runCmd(() => api.removeTake(id)); };
export const projectLoaded = () => getProject() !== null;
