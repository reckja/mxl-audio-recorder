import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type PointerEvent as RPE } from 'react';
import {
  Timeline as AuTimeline, TimelineClip, TimelineClipHandle, TimelineClipHeader, TimelineLane, TimelineMark, TimelinePlayhead,
  TimelineRegion, TimelineRegionHandle, TimelineRuler, TimelineScrollbar, TimelineTicks, TimelineTrack, TimelineTrackResizeHandle,
  TimelineTrackScrollbar, TimelineViewport, gridLines,
} from '@/components/audio-ui/timeline';
import { startSortableDrag } from '@/lib/sortable-drag';
import { useApp } from './ctx';
import { clock, clockSource, setClockT, setWindow, view } from './clock';
import { BAD_COLOR, clipBad, dropRule, editT, effLevel, fullyTaken, linked, LOCK_MSG } from './store';
import { FORMAT_CH, FORMAT_LABEL, type Clip, type Format, type Group, type Marker, type Take, type Timebase, type Track } from './types';
import { GROUP_H, MAX_PPS, METER_W, MIN_PPS, ROW_SIZES, STRIP_H } from './layout';
import { ChanHeader, GroupHeader, TrackHeader } from './TrackHeaders';
import { Wave } from './Wave';
import { centerNow, scrollToTime, viewport, zoomBy } from './zoomstore';
import { clamp, fmtDb, fmtMs, fmtRuler, fmtTb, hash32 } from './util';
import { rulerFormat } from './vendor/audio-ui/timeline/ruler';
import { RangeHandles } from './Range';
import { ClipMenu, type MenuAt } from './ClipMenu';
import { useClockT } from './clock';
import { isLive } from './backend/live';

type Variant = 'full' | 'strip' | 'chan';
const EPS = 0.0005;
const nativeStop = (el: HTMLElement | null) => { if (el && !(el as unknown as { _ns?: boolean })._ns) { (el as unknown as { _ns?: boolean })._ns = true; el.addEventListener('pointerdown', (e) => e.stopPropagation()); } };

function offsetParts(c: Clip, names: string[]) {
  const parts: string[] = [];
  const main = c.start - c.srcOffset - c.refAlign;
  if (Math.abs(main) > EPS) parts.push(`Versatz ${fmtMs(main)}`);
  c.chOffset.forEach((o, i) => { if (Math.abs(o) > EPS) parts.push(`${names[i] ?? i + 1} ${fmtMs(o)}`); });
  return parts;
}

interface ClipApi {
  beginGain(e: PointerEvent, c: Clip): void;
  seekAt(e: RPE | PointerEvent, el: HTMLElement): void;
  select(c: Clip, e: RPE | PointerEvent, ch?: number): void;
  dragStart(c: Clip, variant: Variant, ch: number | undefined, e: RPE): void;
  sync(id: string): void;
  resetGain(c: Clip): void;
  lockedToast(): void;
}
interface CIProps {
  c: Clip; tr: Track; g: Group; take?: Take; srcTr?: Track; variant: Variant; ch?: number; h: number; pps: number;
  selected: boolean; recording: boolean; locked: boolean; api: ClipApi; fadeMs: number; bad: boolean;
}

/** Ein Clip: audio-ui TimelineClip (Verschieben per Titelleiste, Trimmen per Kantengriff, Auswahl) + Wellenform und unsere Zusatzanzeigen */
const ClipItem = memo(function ClipItem({ c, tr, g, take, srcTr, variant, ch, h, pps, selected, recording, locked, api, fadeMs, bad }: CIProps) {
  const color = bad ? BAD_COLOR : c.color ?? tr.color ?? g.color;
  const cfmt = c.fmt ?? tr.format;
  const foreign = cfmt !== tr.format;
  const names = FORMAT_CH[cfmt];
  const chOff = variant === 'chan' ? c.chOffset[ch!] ?? 0 : 0;
  const start = c.start + chOff;
  const name = variant === 'chan' ? `${c.id}~${ch}` : c.id;
  const value = useMemo(() => ({ start, length: c.dur, offset: c.srcOffset, fadeIn: 0, fadeOut: 0 }), [start, c.dur, c.srcOffset]);
  const W = Math.max(2, c.dur * pps);
  const headH = variant === 'full' ? 20 : 0;
  const bodyH = variant === 'strip' ? 0 : h - headH - 1;
  const parts = variant === 'chan' ? [] : offsetParts(c, names);
  const chParts = variant === 'chan' && Math.abs(chOff) > EPS ? fmtMs(chOff) : '';
  const n = names.length;
  const wtr = c.src && srcTr ? srcTr : tr; // Wellenform: bei einzeln herausgezogenem Kanal die Quelle
  const seed = hash32(c.takeId + wtr.id);
  const wchs = c.src ? [c.src.ch] : variant === 'chan' ? [ch!] : Array.from({ length: n }, (_, i) => i).filter((i) => !c.chTaken?.includes(i));
  const movable = !recording && !locked;
  const label = recording ? '● REC' : c.muted ? `${take?.name ?? 'Clip'} · stumm` : variant === 'chan' ? names[ch!] : c.src ? `${take?.name ?? 'Clip'} · ${FORMAT_CH[wtr.format]?.[c.src.ch]}` : take?.name ?? 'Clip';
  return (
    <TimelineClip
      clip={name} value={value} selected={selected} movable={movable} disabled={recording} additive={false}
      minLength={0.05} sourceLength={take?.dur}
      aria-label={`${tr.name} ${label}`} data-label={`${tr.name} ${label}`}
      data-cid={c.id} data-ch={variant === 'chan' ? ch : undefined} data-bad={bad ? '' : undefined} data-muted={c.muted ? '' : undefined} data-clip-id={c.id} data-rec={recording ? '' : undefined} data-offs={parts.length || chParts ? '' : undefined} data-variant={variant}
      className={`aclip aclip-${variant} ${variant === 'chan' ? '[--clip-fade-top:0px]' : variant === 'strip' ? '[--clip-fade-top:0px]' : ''}`}
      style={{ ['--primary' as string]: recording ? 'var(--rec)' : color }}
    >
      {variant !== 'strip' && (
        <div className="absolute inset-x-0 bottom-0 top-(--clip-fade-top) overflow-clip text-primary" data-clip-content
          onPointerDown={(e) => { if (e.button !== 0) return; api.select(c, e, ch); api.seekAt(e, e.currentTarget); }}>
          {bodyH > 4 && !(recording && isLive()) && (
            <Wave start={start} dur={c.dur} srcOffset={c.srcOffset} gain={c.muted ? -90 : c.gainDb} takeId={c.takeId} slot={wtr.id} kind={wtr.kind} seed={seed} format={c.src ? wtr.format : cfmt}
              chs={wchs} stack={variant === 'full' && wchs.length > 1 && wchs.length <= 2} pps={pps} h={bodyH} />
          )}
        </div>
      )}
      <TimelineClipHeader
        className={variant === 'full' ? 'aclip-head' : variant === 'strip' ? 'aclip-head h-full! border-b-0!' : 'aclip-head aclip-head-chan absolute! inset-0 h-full! border-b-0! bg-transparent!'}
        onPointerDownCapture={(e: RPE) => { if (e.button !== 0 || recording) return; api.select(c, e, ch); if (locked) api.lockedToast(); else api.dragStart(c, variant, ch, e); }}
        title={variant === 'chan' ? `${tr.name} – ${names[ch!]}: ziehen = Gruppe/Block verschieben, im Kanal-Modus (Alt) nur diesen Kanal; auf eine Monospur ziehen = Kanal dorthin` : parts.length ? `Versatz gegenüber der Gruppe: ${parts.join(', ')}` : undefined}
      >
        <span className="aclip-title">{label}{bad && W > 200 && variant !== 'chan' ? ' · schlecht' : ''}</span>
      </TimelineClipHeader>
      {variant === 'chan' && chParts && <span className="chbadge" style={{ top: 'auto', bottom: 2 }}>{chParts}</span>}
      {variant !== 'chan' && (
        <div className="aclip-badges">
          {foreign && (
            <span className="fmtbadge" data-clip-fmt={cfmt} title={`Dieser Clip wurde als ${FORMAT_LABEL[cfmt]} aufgenommen; die Spur folgt inzwischen einer Verbindung mit ${FORMAT_LABEL[tr.format]}`}>{FORMAT_LABEL[cfmt]}</span>
          )}
          {parts.length > 0 && (
            <span className="offbadge" title={`Versatz gegenüber der Gruppe: ${parts.join(', ')}`}>
              <span className="warn">!</span>{W > 150 && <span className="otxt">{parts.slice(0, 2).join(' · ')}</span>}
              {W >= 240 && (
                <span role="button" className="syncbtn" ref={nativeStop} onClick={(e) => { e.stopPropagation(); api.sync(c.id); }}>Synchron setzen</span>
              )}
            </span>
          )}
          {!recording && W > 70 + label.length * 7 + (parts.length ? 24 : 0) && (
            <GainPill c={c} api={api} />
          )}
        </div>
      )}
      {fadeMs > 0 && !recording && variant !== 'strip' && W > 24 && (<>
        <i className="fadetri in" style={{ width: Math.max(7, Math.min(W / 3, (fadeMs / 1000) * pps)) }} title={`Fade ${fadeMs} ms`} />
        <i className="fadetri out" style={{ width: Math.max(7, Math.min(W / 3, (fadeMs / 1000) * pps)) }} title={`Fade ${fadeMs} ms`} />
      </>)}
      {variant !== 'chan' && movable && (<>
        <TimelineClipHandle edge="start" aria-label={`${tr.name} ${label} Anfang`} />
        <TimelineClipHandle edge="end" aria-label={`${tr.name} ${label} Ende`} />
      </>)}
    </TimelineClip>
  );
});

/** Gain-Anzeige im Clip: vertikal ziehen = Gain (Gruppe bzw. Einzelkanal), Doppelklick = 0 dB. Eigener nativer pointerdown, damit audio-ui den Clip nicht verschiebt */
function GainPill({ c, api }: { c: Clip; api: ClipApi }) {
  const cRef = useRef(c); cRef.current = c;
  const ref = useCallback((el: HTMLElement | null) => {
    if (el && !(el as unknown as { _g?: boolean })._g) {
      (el as unknown as { _g?: boolean })._g = true;
      el.addEventListener('pointerdown', (e) => { e.stopPropagation(); api.beginGain(e, cRef.current); });
    }
  }, [api]);
  return <span className="gainpill" ref={ref} title="Gain: vertikal ziehen, Doppelklick = 0 dB" onDoubleClick={(e) => { e.stopPropagation(); api.resetGain(c); }}>{fmtDb(c.gainDb)}</span>;
}

/** Durchgehender Balken in der Gruppenzeile, solange die Gruppe aufnimmt (wächst live) */
function LiveGroupBar({ start, color }: { start: number; color: string }) {
  const t = useClockT();
  return <div className="gblock live" data-live-bar style={{ left: `calc(var(--timeline-unit) * ${start})`, width: `max(2px, calc(var(--timeline-unit) * ${Math.max(0, t - start)}))`, background: color, opacity: 0.55 }} />;
}

/** Aufnahme-Clip: wächst live (15 Hz) */
function LiveClip(p: CIProps) {
  const [t, setT] = useState(clock.t);
  useEffect(() => {
    const id = setInterval(() => setT(clock.t), 66);
    return () => clearInterval(id);
  }, []);
  const dur = Math.max(0.05, t - p.c.start);
  const c = useMemo(() => ({ ...p.c, dur }), [p.c, dur]);
  return <ClipItem {...p} c={c} />;
}

type Row =
  | { k: 'group'; g: Group; members: Track[] }
  | { k: 'track'; tr: Track; g: Group; compact: boolean; h: number; chans: number }
  | { k: 'chan'; tr: Track; g: Group; ch: number };

function MarkerFlag({ m, edit, selected, maxW, onGo, dispatch, tb }: { tb: Timebase; m: Marker; edit: boolean; selected: boolean; maxW: number; onGo: () => void; dispatch: (a: import('./store').Action) => void }) {
  const [editing, setEditing] = useState(false);
  return (
    <TimelineMark
      mark={`m:${m.id}`} value={m.t} movable={edit}
      className="mflag" data-sel={selected ? '' : undefined} data-marker-id={m.id} style={{ maxWidth: maxW }} title={`${m.name} · ${fmtTb(m.t, tb)} – Klick: auswählen und dorthin springen, Doppelklick: umbenennen, Entf: löschen${edit ? ', ziehen: verschieben' : ''}`}
      onValueCommit={(v) => dispatch({ type: 'move_marker', id: m.id, t: v })}
      onClick={() => { if (!editing) { dispatch({ type: 'select_marker', id: m.id }); onGo(); } }} onDoubleClick={() => setEditing(true)}
    >
      <FlagGlyph />
      {editing
        ? <input className="mname" autoFocus defaultValue={m.name} ref={nativeStop} onFocus={(e) => e.currentTarget.select()}
            onBlur={(e) => { dispatch({ type: 'rename_marker', id: m.id, name: e.target.value }); setEditing(false); }}
            onKeyDown={(e) => { e.stopPropagation(); if (e.key === 'Enter') (e.target as HTMLInputElement).blur(); else if (e.key === 'Escape') setEditing(false); }} />
        : <span className="mtxt">{m.name}</span>}
    </TimelineMark>
  );
}
const FlagGlyph = () => <svg width="11" height="11" viewBox="0 0 16 16" fill="currentColor" aria-hidden><path d="M3.5 2h1.5v12H3.5zM5.5 2.5h7l-1.8 3 1.8 3h-7z" /></svg>;

interface DragInfo { clipId: string; unit: 'block' | 'channel'; fmt: Format; trackId: string; cross: boolean; clip: Clip; ch: number | null; lane: Element | null }
const RULER_PX = 41;

export function Timeline() {
  const { state: s, dispatch, stateRef } = useApp();
  // audio-ui schreibt die Playhead-Einheit nach einem Zoom erst beim nächsten Render: kurz danach neu aufbauen
  const [phKey, setPhKey] = useState(s.pps);
  useEffect(() => { const id = setTimeout(() => setPhKey(s.pps), 80); return () => clearTimeout(id); }, [s.pps]);
  rulerFormat.fn = s.timebase === 'rec' ? undefined : (sec, step) => fmtRuler(sec, step, s.timebase);
  const contentRef = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<DragInfo | null>(null);
  const [over, setOver] = useState<string | null>(null); // Lane unter dem Zeiger beim Ziehen: "trackId" oder "trackId~ch"
  const overRef = useRef<string | null>(null); const lastEdit = useRef(0);
  const [menu, setMenu] = useState<MenuAt | null>(null);
  const [band, setBand] = useState<null | { x0: number; y0: number; x1: number; y1: number }>(null);
  view.pps = s.pps; view.center = s.center;
  const locked = s.mode === 'show';
  const SZ = ROW_SIZES[s.settings.rowSize];
  const HEADER_W = s.settings.headerW;

  const groupById = useMemo(() => new Map(s.groups.map((g) => [g.id, g])), [s.groups]);
  const takeById = useMemo(() => new Map(s.takes.map((t) => [t.id, t])), [s.takes]);
  const trackById = useMemo(() => new Map(s.tracks.map((t) => [t.id, t])), [s.tracks]);
  void groupById;

  const rows = useMemo(() => {
    const rows: Row[] = [];
    for (const g of s.groups) {
      const members = s.tracks.filter((t) => t.groupId === g.id);
      rows.push({ k: 'group', g, members });
      if (g.collapsed) continue;
      for (const tr of members) {
        const n = FORMAT_CH[tr.format].length;
        const exp = tr.expanded && n > 1;
        rows.push({ k: 'track', tr, g, compact: exp, h: exp ? STRIP_H : Math.max(SZ.min, tr.height ?? SZ.track), chans: exp ? n : 0 });
        if (exp) for (let ch = 0; ch < n; ch++) rows.push({ k: 'chan', tr, g, ch });
      }
    }
    return rows;
  }, [s.groups, s.tracks, SZ.track, SZ.min]);

  const clipsByTrack = useMemo(() => {
    const m = new Map<string, Clip[]>();
    for (const c of s.clips) { const a = m.get(c.trackId); if (a) a.push(c); else m.set(c.trackId, [c]); }
    return m;
  }, [s.clips]);
  const rangesByTrack = useMemo(() => {
    const m = new Map<string, [number, number][]>();
    for (const [k, v] of clipsByTrack) m.set(k, v.map((c) => [c.start, c.start + c.dur] as [number, number]));
    return m;
  }, [clipsByTrack]);

  const maxEnd = useMemo(() => Math.max(0, ...s.clips.map((c) => c.start + c.dur)), [s.clips]);
  const halfWin = s.center ? window.innerWidth / s.pps / 2 : 0; // Mitte halten: rechts Platz, damit der Cursor auch am Ende zentriert bleibt
  const totalLen = Math.max(300, maxEnd + 60 + halfWin, s.recording ? 900 + halfWin : 0, s.center ? s.cursor + halfWin + 60 : 0);

  // ---------- Raster (audio-ui: snapStep + snapPoints; Linien: TimelineLane gridStep)
  const snapPoints = useMemo(() => {
    const pts = new Set<number>();
    for (const c of s.clips) { pts.add(c.start); pts.add(c.start + c.dur); }
    for (const m of s.markers) pts.add(m.t);
    if (s.loop) { pts.add(s.loop.a); pts.add(s.loop.b); }
    return [...pts].sort((a, b) => a - b);
  }, [s.clips, s.markers, s.loop]);
  const gridStep = useMemo(() => {
    if (!s.snapOn || s.snap <= 0) return undefined;
    let st = s.snap;
    while (st * s.pps < 14) st *= 2;
    return st;
  }, [s.snapOn, s.snap, s.pps]);

  // ---------- Clip-API
  const handled = useRef(new WeakSet<object>());
  const api = useMemo<ClipApi>(() => {
    const S = () => stateRef.current;
    function drag_(e: PointerEvent, onMove: (dx: number, dy: number) => void) {
      const x0 = e.clientX, y0 = e.clientY; let moved = false;
      const mv = (ev: PointerEvent) => { const dx = ev.clientX - x0, dy = ev.clientY - y0; if (!moved && Math.abs(dx) + Math.abs(dy) < 3) return; moved = true; onMove(dx, dy); };
      const up = () => { window.removeEventListener('pointermove', mv); window.removeEventListener('pointerup', up); };
      window.addEventListener('pointermove', mv); window.addEventListener('pointerup', up);
    }
    return {
      lockedToast: () => dispatch({ type: 'toast', msg: 'Verschieben ist im Show-Mode gesperrt' }),
      select(c, e, ch) {
        // Explorer-Auswahl: Klick, Umschalt = Bereich, Strg/⌘ = einzeln dazu/weg. Dasselbe Ereignis nur einmal auswerten.
        const ev = ((e as RPE).nativeEvent ?? e) as PointerEvent;
        if (handled.current.has(ev)) return; handled.current.add(ev);
        const s0 = S();
        dispatch({ type: 'select_clip', id: c.id, ch, shift: e.shiftKey, ctrl: e.metaKey || e.ctrlKey, level: effLevel(s0.level, e.altKey) });
      },
      dragStart(c, variant, ch, e) {
        const s0 = S(); if (s0.mode === 'show') return;
        const lv = effLevel(s0.level, e.altKey);
        const tr = s0.tracks.find((t) => t.id === c.trackId); if (!tr) return;
        const base = s0.selClips.includes(c.id) && (lv === 'group' || s0.selMulti) ? s0.selClips : [c.id];
        const set = lv === 'group' ? linked(s0, base) : base;
        const unit = variant === 'chan' && lv === 'channel' ? 'channel' : 'block';
        const laneEl = (e.currentTarget as HTMLElement).closest('[data-timeline-lane]');
        snap.current = { orig: s0.clips.filter((x) => set.includes(x.id)), lane: laneEl };
        const chNo = variant === 'chan' && lv === 'channel' ? ch ?? null : null;
        setDrag({ clipId: c.id, unit, fmt: tr.format, trackId: tr.id, cross: set.length === 1, clip: c, ch: chNo, lane: laneEl });
        if (variant === 'chan' && lv !== 'channel') dispatch({ type: 'set', patch: { dragNote: lv === 'block' ? 'Block-Modus: ein Kanal zieht den ganzen Block (Alt: nur diesen Kanal)' : 'Gruppen-Modus: ein Kanal zieht die ganze Gruppe (Alt: nur diesen Kanal)' } });
        else dispatch({ type: 'set', patch: { dragNote: null } });
        const up = () => { window.removeEventListener('pointerup', up); window.removeEventListener('pointercancel', up); setTimeout(() => { setDrag(null); setOver(null); overRef.current = null; dispatch({ type: 'set', patch: { dragNote: null } }); }, 0); };
        window.addEventListener('pointerup', up); window.addEventListener('pointercancel', up);
        void ch;
      },
      seekAt(e, el) {
        // Klick (ohne Ziehen) in den Clip-Körper setzt den Cursor dorthin
        const lane = el.closest('[data-timeline-lane]') as HTMLElement | null; if (!lane) return;
        const x0 = e.clientX; const left = lane.getBoundingClientRect().left;
        const up = (ev: PointerEvent) => {
          window.removeEventListener('pointerup', up);
          if (Math.abs(ev.clientX - x0) > 3) return;
          const st = S(); let t = (ev.clientX - left) / st.pps;
          if (st.snapOn && st.snap > 0) t = Math.round(t / st.snap) * st.snap;
          const tt = Math.max(0, t); setClockT(tt);
          dispatch({ type: 'seek', t: tt, now: performance.now() });
        };
        window.addEventListener('pointerup', up);
      },
      sync: (id) => dispatch({ type: 'sync_clip', id }),
      resetGain(c) { if (S().mode === 'show') dispatch({ type: 'toast', msg: LOCK_MSG }); else dispatch({ type: 'patch_clips', patches: [{ id: c.id, patch: { gainDb: 0 } }] }); },
      beginGain(e, c) {
        e.preventDefault();
        if (e.button !== 0) return;
        const s0 = S();
        if (s0.mode === 'show') { dispatch({ type: 'toast', msg: LOCK_MSG }); return; }
        const single = effLevel(s0.level, e.altKey) !== 'group';
        const ids = single ? [c.id] : linked(s0, [c.id]);
        const cl = s0.clips.filter((x) => ids.includes(x.id));
        dispatch({ type: 'select_clip', id: c.id, shift: false, ctrl: false, level: effLevel(s0.level, e.altKey) });
        drag_(e, (_dx, dy) => {
          const d = -dy * 0.08;
          dispatch({ type: 'patch_clips', patches: cl.map((x) => ({ id: x.id, patch: { gainDb: clamp(Math.round((x.gainDb + d) * 10) / 10, -48, 12) } })) });
        });
      },
    };
  }, [dispatch, stateRef]);

  const snap = useRef<{ orig: Clip[]; lane: Element | null }>({ orig: [], lane: null });
  // audio-ui meldet Verschieben/Trimmen als absolute ClipValue; wir setzen es auf Gruppe, Block bzw. Einzelkanal um
  const onClipChange = useCallback((value: { start: number; length: number }, details: { clip: string; target?: string; copy?: boolean }) => {
    const st = stateRef.current;
    if (st.mode === 'show') return;
    lastEdit.current = performance.now();
    const target = details.target;
    if (target !== 'move' && target !== 'trim-start' && target !== 'trim-end') return;
    const [id, chs] = details.clip.split('~');
    const lv = effLevel(st.level, !!(details as { event?: PointerEvent }).event?.altKey);
    dispatch({ type: 'clip_edit', id, ch: chs === undefined ? undefined : Number(chs), target, start: value.start, length: value.length, single: lv !== 'group', chanLevel: lv === 'channel' });
  }, [dispatch, stateRef]);
  const onClipCommitted = useCallback((value: { start: number; length: number }, details: { clip: string; target?: string; copy?: boolean; lane?: Element | null; event?: PointerEvent }) => {
    const st = stateRef.current;
    if (st.mode === 'show') return;
    if (details.target === 'trim-start' || details.target === 'trim-end') {
      // Live: das Trimmen geht erst beim Loslassen als Kommando ans Backend (Vorschau lief lokal)
      const [tid] = details.clip.split('~'); const lv0 = effLevel(st.level, !!details.event?.altKey);
      dispatch({ type: 'clip_commit', id: tid, target: details.target, single: lv0 !== 'group', chanLevel: false, orig: [] });
      return;
    }
    if (details.target !== 'move') return;
    const orig = snap.current.orig; const originLane = snap.current.lane;
    const [id, chs] = details.clip.split('~');
    const c = orig.find((x) => x.id === id) ?? st.clips.find((x) => x.id === id); if (!c) return;
    const lv = effLevel(st.level, !!details.event?.altKey);
    const ch = chs !== undefined && lv === 'channel' ? Number(chs) : null;
    const el = (details.lane ?? null) as HTMLElement | null;
    const copy = !!details.copy;
    const toTrack = el?.dataset.laneTrack;
    // Maßgeblich ist die Spur unter dem Zeiger (nicht die nächste gültige): Gruppenzeile, Kopfbereich und im Gruppenmodus andere Spuren sind kein Ziel, alles bleibt wie es war (auch die Zeit)
    const po = overRef.current;
    if (orig.length && (po === 'GROUP' || po === 'HEAD')) { dispatch({ type: 'restore_clips', orig, msg: po === 'HEAD' ? 'Ablegen nicht möglich: der Kopfbereich links ist kein Ziel, der Clip bleibt liegen' : 'Ablegen nicht möglich: die Gruppenzeile ist kein Ziel, der Clip bleibt liegen' }); return; }
    if (orig.length && po && po.split('~')[0] !== c.trackId && orig.length > 1) { dispatch({ type: 'restore_clips', orig, msg: 'Spurwechsel nur mit einem einzelnen Clip: Modus Block oder Kanal wählen (oder Alt halten); der Clip bleibt liegen' }); return; }
    if (!el || el === originLane || (toTrack === c.trackId && (el.dataset.laneCh === undefined || chs === undefined || el.dataset.laneCh === chs))) {
      if (copy && orig.length) dispatch({ type: 'drag_copy', orig });
      else dispatch({ type: 'clip_commit', id, ch: chs === undefined ? undefined : Number(chs), target: 'move', single: lv !== 'group', chanLevel: lv === 'channel', orig });
      return;
    }
    if (!toTrack) { dispatch({ type: 'restore_clips', orig, msg: 'Ablegen nicht möglich: Gruppenzeile und Kopfbereich sind kein Ziel, der Clip bleibt liegen' }); return; }
    const toCh = el.dataset.laneCh !== undefined ? Number(el.dataset.laneCh) : null;
    dispatch({ type: 'move_to_track', id, ch, toCh, trackId: toTrack, start: value.start, orig, copy });
  }, [dispatch, stateRef]);
  const onClipSelected = useCallback((_sel: boolean, details: { clip: string; event: PointerEvent }) => {
    const st = stateRef.current; const [id, chs] = details.clip.split('~');
    const c = st.clips.find((x) => x.id === id); if (!c) return;
    api.select(c, details.event, chs === undefined ? undefined : Number(chs));
  }, [api, stateRef]);

  // ---------- Ziehen über Spuren: gültige Ziele, Hervorhebung
  const laneState = useCallback((trackId: string, ch: number | null): 'ok' | 'no' | undefined => {
    if (!drag) return undefined;
    if (trackId === drag.trackId && ch === null) return 'ok';
    if (!drag.cross && trackId !== drag.trackId) return 'no';
    return dropRule(s.tracks, drag.clip, drag.ch, trackId, ch) ? 'no' : 'ok';
  }, [drag, s.tracks]);
  useEffect(() => {
    if (!drag) return;
    const setO = (v: string | null) => { overRef.current = v; setOver(v); };
    const mv = (e: PointerEvent) => {
      const rl = contentRef.current?.querySelector('.arec-ruler')?.getBoundingClientRect().left ?? 0;
      if (e.clientX < rl - 2) { setO('HEAD'); return; }
      if (document.elementsFromPoint(e.clientX, e.clientY).some((el) => el.classList.contains('grouplane') || el.classList.contains('mlane'))) { setO('GROUP'); return; }
      let best: HTMLElement | null = null; let bd = 1e9;
      for (const l of contentRef.current?.querySelectorAll<HTMLElement>('[data-lane-track]') ?? []) {
        const b = l.getBoundingClientRect(); const d = Math.max(b.top - e.clientY, e.clientY - b.bottom, 0);
        if (d < bd) { bd = d; best = l; }
      }
      setO(best ? (best.dataset.laneCh ? `${best.dataset.laneTrack}~${best.dataset.laneCh}` : best.dataset.laneTrack!) : null);
    };
    window.addEventListener('pointermove', mv);
    return () => window.removeEventListener('pointermove', mv);
  }, [drag]);
  const hint = (() => {
    if (!drag || !over) return null;
    if (over === 'GROUP') return 'Gruppenzeile ist kein Ziel: auf eine Spur ablegen';
    if (over === 'HEAD') return 'Der Kopfbereich links ist kein Ziel: auf eine Spur ablegen';
    const [tid, chS] = over.split('~'); const ch = chS === undefined ? null : Number(chS);
    const to = trackById.get(tid);
    if (tid === drag.trackId && ch === null) return drag.unit === 'block' || drag.ch === null ? `Ablegen auf „${to?.name}“ (eigene Zeile, nur die Zeit ändert sich)` : null;
    if (!drag.cross && tid !== drag.trackId) return 'Spurwechsel nur mit einem einzelnen Clip: Modus Block oder Kanal wählen (oder Alt halten) und nur einen Clip auswählen';
    const rule = dropRule(s.tracks, drag.clip, drag.ch, tid, ch);
    if (rule) return rule;
    return `Ablegen auf „${to?.name}“${ch !== null ? ` · ${FORMAT_CH[to!.format][ch]}` : ''}`;
  })();

  // Trimmen am Rand, das nicht weitergeht: audio-ui meldet bei Klemmung nichts, hier kommt der Hinweis
  useEffect(() => {
    const root = contentRef.current; if (!root) return;
    const down = (e: PointerEvent) => {
      const h = (e.target as HTMLElement | null)?.closest?.('[data-slot=timeline-clip-trim-start],[data-slot=timeline-clip-trim-end]'); if (!h || stateRef.current.mode === 'show') return;
      const edge = h.getAttribute('data-slot')!.endsWith('start') ? 'start' : 'end'; const x0 = e.clientX; const t0 = performance.now();
      const up = (u: PointerEvent) => {
        window.removeEventListener('pointerup', up);
        const dx = u.clientX - x0; if (Math.abs(dx) < 4 || lastEdit.current >= t0) return;
        const out = edge === 'start' ? dx < 0 : dx > 0;
        dispatch({ type: 'toast', msg: out ? (edge === 'start' ? 'Anfang lässt sich nicht weiter nach links ziehen: das Quellmaterial beginnt hier' : 'Ende lässt sich nicht weiter nach rechts ziehen: das Quellmaterial endet hier') : 'Clip kann nicht kürzer als 0,05 s werden' });
      };
      window.addEventListener('pointerup', up);
    };
    root.addEventListener('pointerdown', down, true);
    return () => root.removeEventListener('pointerdown', down, true);
  }, [dispatch, stateRef]);

  // ---------- Scrollen, sichtbares Fenster (Wellenformen), Folgen, Cursor in der Mitte
  const [vp, setVp] = useState<HTMLElement | null>(null);
  useEffect(() => {
    if (!vp) return;
    viewport.el = vp;
    // Start immer am Anfang der Session (audio-ui würde sonst den Cursor bei 3:32 ins Bild scrollen)
    vp.scrollLeft = 0; requestAnimationFrame(() => { vp.scrollLeft = 0; requestAnimationFrame(() => { vp.scrollLeft = 0; }); });
    const upd = () => setWindow(vp.scrollLeft / view.pps, (vp.scrollLeft + vp.clientWidth - viewport.headerW) / view.pps, view.pps);
    upd();
    // Von Hand gescrollt (Mausrad, Rollbalken): Zentrierung pausiert bis Play, Klick oder erneutes Einschalten
    const wheel = (e: WheelEvent) => {
      if (!e.ctrlKey && !e.metaKey) { viewport.manual = true; return; }
      // Strg+Mausrad bei aktivem Mitte-halten: Zoom um den Cursor (nicht um den Mauszeiger)
      if (stateRef.current.center && !viewport.manual) { e.preventDefault(); e.stopPropagation(); zoomBy(dispatch, e.deltaY < 0 ? 1.15 : 1 / 1.15); }
    };
    const pd = (e: PointerEvent) => { if ((e.target as HTMLElement).closest('[data-slot=timeline-scrollbar],[data-slot=timeline-track-scrollbar]')) viewport.manual = true; };
    vp.addEventListener('scroll', upd, { passive: true });
    vp.addEventListener('wheel', wheel, { passive: false, capture: true });
    const root = vp.closest('.timeline') as HTMLElement | null;
    root?.addEventListener('pointerdown', pd, true);
    const ro = new ResizeObserver(upd); ro.observe(vp);
    return () => { vp.removeEventListener('scroll', upd); vp.removeEventListener('wheel', wheel, true); root?.removeEventListener('pointerdown', pd, true); ro.disconnect(); viewport.el = null; };
  }, [vp]);
  viewport.headerW = HEADER_W;
  useLayoutEffect(() => { if (vp) setWindow(vp.scrollLeft / s.pps, (vp.scrollLeft + vp.clientWidth - HEADER_W) / s.pps, s.pps); }, [vp, s.pps]);
  useEffect(() => { if (s.scrollReq) { viewport.manual = false; if (s.center) centerNow(); else scrollToTime(s.scrollReq.t); } }, [s.scrollReq]);
  // Cursor-Sprung, Play/Aufnahme-Start oder Einschalten: wieder zentrieren
  useEffect(() => { if (s.center) { viewport.manual = false; requestAnimationFrame(() => { centerNow(); requestAnimationFrame(centerNow); }); } }, [s.center, s.cursor, s.playing, s.pps]);
  useEffect(() => clockSource.subscribe(() => {
    const st = stateRef.current; const el = viewport.el;
    if (!el) return;
    if (st.center) { if (!viewport.manual) centerNow(); return; }
    if (!st.follow || !clock.playing) return;
    const x = clock.t * st.pps;
    if (x > el.scrollLeft + el.clientWidth - viewport.headerW - 30 || x < el.scrollLeft) el.scrollLeft = Math.max(0, x - 40);
  }), [stateRef]);

  // ---------- Spuren / Gruppen umordnen und einordnen (audio-ui sortable-drag)
  const onGrip = useCallback((e: RPE, kind: 'track' | 'group', id: string) => {
    if (e.button !== 0) return;
    const st = stateRef.current;
    if (st.mode === 'show') { dispatch({ type: 'toast', msg: LOCK_MSG }); return; }
    const root = contentRef.current; if (!root) return;
    const items = [...root.querySelectorAll<HTMLElement>('[data-unit]')];
    const keyOf = (el: HTMLElement) => el.getAttribute('data-unit')!;
    const from = items.findIndex((el) => keyOf(el) === `${kind === 'group' ? 'g' : 't'}:${id}`);
    if (from < 0) return;
    let count = 1;
    if (kind === 'group') { while (items[from + count] && keyOf(items[from + count]).startsWith('t:')) count++; }
    let ghost: HTMLElement | null = null;
    const hdr = items[from].querySelector<HTMLElement>('[data-slot=timeline-track-header]')!;
    startSortableDrag({
      axis: 'y', count, from, items, event: e.nativeEvent, scroller: viewport.el,
      ghost: () => ghost,
      onLift: () => {
        const r = hdr.getBoundingClientRect();
        ghost = hdr.cloneNode(true) as HTMLElement;
        Object.assign(ghost.style, { position: 'fixed', left: `${r.left}px`, top: `${r.top}px`, width: `${r.width}px`, zIndex: '300', pointerEvents: 'none', boxShadow: '0 10px 30px rgba(0,0,0,.6)', opacity: '0.95' });
        document.body.appendChild(ghost);
      },
      onEnd: (index) => {
        ghost?.remove(); ghost = null;
        if (index === null) return;
        const s1 = stateRef.current;
        const keys = items.map(keyOf);
        const moving = keys.slice(from, from + count);
        const rest = keys.filter((_, i) => i < from || i >= from + count);
        let at = index;
        if (kind === 'group') { // Gruppen nur an Gruppengrenzen ablegen
          const bounds = rest.map((k, i) => (k.startsWith('g:') ? i : -1)).filter((i) => i >= 0).concat(rest.length);
          at = bounds.reduce((b, x) => (Math.abs(x - index) < Math.abs(b - index) ? x : b), bounds[0]);
        }
        const order = [...rest.slice(0, at), ...moving, ...rest.slice(at)];
        if (!order[0]?.startsWith('g:')) { dispatch({ type: 'toast', msg: 'Eine Spur muss in einer Gruppe liegen' }); return; }
        const gids: string[] = []; const tIds: string[] = []; const gOf = new Map<string, string>();
        let cur = '';
        for (const k of order) { const [kk, kid] = [k[0], k.slice(2)]; if (kk === 'g') { cur = kid; gids.push(kid); } else { tIds.push(kid); gOf.set(kid, cur); } }
        if (kind === 'track' && s1.groups.find((g) => g.id === gOf.get(id))?.collapsed) { dispatch({ type: 'toast', msg: 'Zielgruppe ist eingeklappt' }); return; }
        const groups = gids.map((gid) => s1.groups.find((g) => g.id === gid)!);
        const hidden = s1.tracks.filter((t) => !tIds.includes(t.id));
        const tracks = [...tIds.map((tid) => ({ ...s1.tracks.find((t) => t.id === tid)!, groupId: gOf.get(tid)! })), ...hidden];
        dispatch({ type: 'reorder', groups, tracks });
        if (kind === 'track' && gOf.get(id) !== s1.tracks.find((t) => t.id === id)?.groupId) dispatch({ type: 'toast', msg: `In Gruppe „${s1.groups.find((g) => g.id === gOf.get(id))?.name}“ eingeordnet` });
      },
    });
  }, [dispatch, stateRef]);

  // ---------- Lineal: Ziehen = Zeitauswahl, Klick = Cursor
  const rulerDown = (e: RPE) => {
    const el = e.target as HTMLElement;
    if (e.button !== 0 || !el.closest('.arec-ruler') || el.closest('[data-slot=timeline-playhead]')) return;
    e.stopPropagation(); e.preventDefault();
    const ruler = el.closest('.arec-ruler') as HTMLElement;
    const left = ruler.getBoundingClientRect().left;
    const snapT = (x: number) => { const st = stateRef.current; let t = Math.max(0, (x - left) / st.pps); if (st.snapOn && st.snap > 0 && !e.altKey) t = Math.round(t / st.snap) * st.snap; return t; };
    const x0 = e.clientX; const t0 = snapT(x0); let moved = false;
    const mv = (ev: PointerEvent) => {
      if (!moved && Math.abs(ev.clientX - x0) < 4) return; moved = true;
      const t1 = snapT(ev.clientX);
      dispatch({ type: 'set_selection', sel: { a: Math.min(t0, t1), b: Math.max(t0, t1) } });
    };
    const up = () => {
      window.removeEventListener('pointermove', mv); window.removeEventListener('pointerup', up);
      if (!moved) { setClockT(t0); dispatch({ type: 'seek', t: t0, now: performance.now() }); }
    };
    window.addEventListener('pointermove', mv); window.addEventListener('pointerup', up);
  };

  // ---------- Spurbereich: Ziehen = Auswahlrechteck über mehrere Spuren, Klick = Cursor
  const laneDown = (e: RPE) => {
    if (e.button !== 0 || e.target !== e.currentTarget) return;
    const lane = e.currentTarget as HTMLElement;
    const add = e.shiftKey || e.ctrlKey || e.metaKey;
    const x0 = e.clientX, y0 = e.clientY; let moved = false;
    const left = lane.getBoundingClientRect().left;
    const level = effLevel(stateRef.current.level, e.altKey);
    const hit = (x1: number, y1: number) => {
      const r = { l: Math.min(x0, x1), r: Math.max(x0, x1), t: Math.min(y0, y1), b: Math.max(y0, y1) };
      const ids = new Set<string>(); const rowIds = new Set<string>(); const chs = new Set<number>();
      for (const c of contentRef.current?.querySelectorAll<HTMLElement>('[data-slot=timeline-clip][data-cid]') ?? []) {
        if (c.hasAttribute('data-rec')) continue;
        const b = c.getBoundingClientRect();
        if (b.right < r.l || b.left > r.r || b.bottom < r.t || b.top > r.b) continue;
        const id = c.dataset.cid!; ids.add(id);
        if (c.dataset.ch === undefined) rowIds.add(id); else chs.add(Number(c.dataset.ch));
      }
      return { ids: [...ids], ch: level === 'channel' && rowIds.size === 0 && chs.size === 1 && ids.size === 1 ? [...chs][0] : null };
    };
    const mv = (ev: PointerEvent) => {
      if (!moved && Math.abs(ev.clientX - x0) + Math.abs(ev.clientY - y0) < 5) return; moved = true;
      setBand({ x0, y0, x1: ev.clientX, y1: ev.clientY });
      const h = hit(ev.clientX, ev.clientY);
      dispatch({ type: 'select_rect', ids: h.ids, ch: h.ch, additive: add, level });
    };
    const up = (ev: PointerEvent) => {
      window.removeEventListener('pointermove', mv); window.removeEventListener('pointerup', up);
      setBand(null);
      if (moved) return;
      const st = stateRef.current;
      if (!add) { dispatch({ type: 'select_clips', ids: [] }); dispatch({ type: 'select_marker', id: null }); }
      let t = Math.max(0, (ev.clientX - left) / st.pps);
      if (st.snapOn && st.snap > 0) t = Math.round(t / st.snap) * st.snap;
      setClockT(t); dispatch({ type: 'seek', t, now: performance.now() });
    };
    window.addEventListener('pointermove', mv); window.addEventListener('pointerup', up);
  };

  const sel = new Set(s.selClips);
  const recTakeId = s.recording?.takeId;
  const laneProps = { 'data-refuses-drop': '' as const, onPointerDown: laneDown };
  const clipLane = (trackId: string, ch: number | null) => {
    const st = laneState(trackId, ch);
    return {
      'data-lane-track': trackId, 'data-lane-ch': ch ?? undefined,
      'data-refuses-drop': st === 'no' && drag && !drag.cross ? ('' as const) : undefined, // ungültige Ziele im Block/Kanal-Modus bleiben wählbar: Ablegen wird mit Meldung verweigert, der Clip bleibt liegen
      'data-drop': st, 'data-over': drag && over === (ch === null ? trackId : `${trackId}~${ch}`) ? '' : undefined,
      onPointerDown: laneDown,
    };
  };

  const clipEl = (c: Clip, tr: Track, g: Group, variant: Variant, h: number, ch?: number) => {
    if (variant === 'chan' && ch! >= FORMAT_CH[c.fmt ?? tr.format].length) return null;
    if (variant === 'chan' && c.chTaken?.includes(ch!)) return null; // Kanal wurde auf eine andere Spur gelegt
    if (variant !== 'chan' && fullyTaken(c, FORMAT_CH[c.fmt ?? tr.format].length)) return null; // alle Kanäle herausgezogen: kein leerer Streifen
    const selected = sel.has(c.id) && (variant !== 'chan' || s.selLevel !== 'channel' || s.selCh === null || s.selCh === ch);
    const p: CIProps = { bad: clipBad(s, c), c, tr, g, take: takeById.get(c.takeId), srcTr: c.src ? trackById.get(c.src.trackId) : undefined, variant, ch, h, pps: s.pps, selected, recording: c.takeId === recTakeId, locked, api, fadeMs: s.settings.fadeMs };
    const key = variant === 'chan' ? `${c.id}:${ch}` : c.id;
    return c.takeId === recTakeId ? <LiveClip key={key} {...p} /> : <ClipItem key={key} {...p} />;
  };
  const gridLane = gridStep ? gridLines(gridStep) : undefined;
  const loopRange = s.loop ? [s.loop.a, s.loop.b] as [number, number] : null;
  const unitStyle = (a: number, b: number) => ({ left: `calc(var(--timeline-unit) * ${a})`, width: `max(2px, calc(var(--timeline-unit) * ${b - a}))` });

  return (
    <div className="timeline" onContextMenu={(e) => {
        const el = (e.target as HTMLElement).closest('[data-slot=timeline-clip][data-cid]') as HTMLElement | null;
        if (!el || el.hasAttribute('data-rec')) return;
        e.preventDefault(); setMenu({ x: e.clientX, y: e.clientY, id: el.dataset.cid! });
      }}
      onDragOver={(e) => { if (e.dataTransfer.types.includes('application/x-arec-take')) e.preventDefault(); }}
      onDrop={(e) => {
        const id = e.dataTransfer.getData('application/x-arec-take'); if (!id) return;
        e.preventDefault();
        const lane = contentRef.current?.querySelector('.arec-lane') as HTMLElement | null; if (!lane) return;
        let t = Math.max(0, (e.clientX - lane.getBoundingClientRect().left) / stateRef.current.pps);
        if (stateRef.current.snapOn && stateRef.current.snap > 0) t = Math.round(t / stateRef.current.snap) * stateRef.current.snap;
        dispatch({ type: 'lib_insert', takeId: id, at: t });
      }}>
      <AuTimeline
        className="h-full min-h-0 flex-1 overflow-hidden rounded-none border-0 " style={{ ['--timeline-header-width' as string]: `${HEADER_W}px` }}
        duration={totalLen} zoom={s.pps} minZoom={MIN_PPS} maxZoom={MAX_PPS} tempo={60}
        source={clockSource}
        snapStep={s.snapOn && s.snap > 0 ? s.snap : undefined} snapPoints={s.snapOn ? snapPoints : undefined}
        onZoomChange={(z) => dispatch({ type: 'set_pps', pps: clamp(z, MIN_PPS, MAX_PPS) })}
        onPositionChange={(v) => { const t = Math.max(0, v); setClockT(t); if (stateRef.current.recording) return; dispatch({ type: 'seek', t, now: performance.now() }); }}
        onClipChange={onClipChange as never}
        onClipCommitted={onClipCommitted as never}
        onClipSelectedChange={onClipSelected as never}
      >
        <div className="flex min-h-0 flex-1">
          <TimelineViewport ref={setVp} className="flex flex-1 flex-col" scrollbar="hidden">
            <div className="relative flex w-max min-w-full flex-1 flex-col" ref={contentRef}>
              {/* Kopfband: Loop + Marker, Lineal mit Zeit-Ticks */}
              <div className="sticky top-0 z-40 flex w-max min-w-full shrink-0 border-b border-foreground/20 bg-background">
                <div className="corner">
                  <span className="ctitle">Spuren</span>
                  <span className="cdb">Pegel dBFS</span>
                  <div className="hwgrip" data-hw-grip role="separator" aria-label="Breite der Spurliste" title="Ziehen: Breite der Spurliste ändern (Doppelklick: Standard)"
                    onDoubleClick={() => dispatch({ type: 'set_settings', patch: { headerW: 400 } })}
                    onPointerDown={(e) => {
                      e.stopPropagation(); e.preventDefault();
                      const x0 = e.clientX, w0 = stateRef.current.settings.headerW;
                      const mv = (m: PointerEvent) => dispatch({ type: 'set_settings', patch: { headerW: clamp(Math.round(w0 + m.clientX - x0), 240, 720) } });
                      const up = () => { window.removeEventListener('pointermove', mv); window.removeEventListener('pointerup', up); };
                      window.addEventListener('pointermove', mv); window.addEventListener('pointerup', up);
                    }} />
                </div>
                <div className="flex min-w-0 flex-1 flex-col" onPointerDownCapture={rulerDown}>
                  <TimelineLane aria-label="Loop und Marker" className="mlane h-5 select-none whitespace-nowrap border-b text-xs"
                    onDoubleClick={(e) => { if (e.target === e.currentTarget) dispatch({ type: 'add_marker', t: clock.t }); }}>
                    {loopRange && (
                      <TimelineRegion region="loop" aria-label="Loop" value={loopRange} movable={!locked}
                        className={`arec-loop ${s.loopOn ? 'on' : 'off'}`}
                        onValueCommit={(v) => dispatch({ type: 'set_loop', range: { a: v[0], b: v[1] } })}>
                        <TimelineRegionHandle edge="start" aria-label="Loop Anfang" />
                        <TimelineRegionHandle edge="end" aria-label="Loop Ende" />
                      </TimelineRegion>
                    )}
                    {s.markers.map((m, i) => <MarkerFlag key={m.id} tb={s.timebase} m={m} selected={s.selMarker === m.id} maxW={Math.max(14, ((s.markers[i + 1]?.t ?? m.t + 60) - m.t) * s.pps - 6)} edit={!locked} dispatch={dispatch} onGo={() => dispatch({ type: 'goto', t: m.t, now: performance.now() })} />)}
                  </TimelineLane>
                  <TimelineRuler key={s.timebase} aria-label="Position (ziehen = Zeitauswahl, Klick = Cursor)" className="h-5 border-b-0 arec-ruler">
                    <TimelineTicks scale="time" />
                    {s.selection && <div className="selbar" style={unitStyle(s.selection.a, s.selection.b)} />}
                    <TimelinePlayhead key={phKey} />
                  </TimelineRuler>
                </div>
              </div>

              {rows.map((r) => {
                if (r.k === 'group') {
                  const blocks = new Map<string, { a: number; b: number; bad: boolean }>();
                  let liveStart: number | null = null;
                  for (const m of r.members) for (const c of clipsByTrack.get(m.id) ?? []) {
                    if (c.takeId === recTakeId) { liveStart = liveStart === null ? c.start : Math.min(liveStart, c.start); continue; } // läuft live (durchgehender Balken)
                    const o = blocks.get(c.takeId); const a = c.start, b = c.start + c.dur;
                    if (o) { o.a = Math.min(o.a, a); o.b = Math.max(o.b, b); } else blocks.set(c.takeId, { a, b, bad: !!takeById.get(c.takeId)?.bad });
                  }
                  return (
                    <div key={'g' + r.g.id} data-unit={`g:${r.g.id}`} className="unit">
                      <TimelineTrack track={`g:${r.g.id}`} height={GROUP_H} className="arow">
                        <GroupHeader g={r.g} members={r.members} onGrip={onGrip} />
                        <TimelineLane className="grouplane h-auto flex-1 border-b-0" style={gridLane} {...laneProps}>
                          {[...blocks.entries()].map(([id, b]) => (
                            <div key={id} className="gblock" style={{ ...unitStyle(b.a, b.b), background: b.bad ? BAD_COLOR : r.g.color, opacity: r.g.collapsed ? 0.75 : 0.35 }} />
                          ))}
                          {liveStart !== null && <LiveGroupBar start={liveStart} color={r.g.color} />}
                        </TimelineLane>
                      </TimelineTrack>
                    </div>
                  );
                }
                if (r.k === 'track') {
                  const cl = clipsByTrack.get(r.tr.id) ?? [];
                  const variant: Variant = r.compact ? 'strip' : 'full';
                  const chanRows = rows.filter((x) => x.k === 'chan' && x.tr.id === r.tr.id) as Extract<Row, { k: 'chan' }>[];
                  return (
                    <div key={'t' + r.tr.id} data-unit={`t:${r.tr.id}`} className="unit">
                      <TimelineTrack track={r.tr.id} height={r.h} minHeight={SZ.min} maxHeight={220} step={4}
                        onHeightCommitted={(h) => { if (!r.compact) dispatch({ type: 'track_height', id: r.tr.id, h: h ?? undefined }); }}
                        className={`arow ${r.tr.armed ? 'armedrow' : ''}`}>
                        <TrackHeader tr={r.tr} group={r.g} ranges={rangesByTrack.get(r.tr.id) ?? []} selected={s.selTracks.includes(r.tr.id)} compact={r.compact} height={r.h} hasClips={cl.length > 0 || s.takes.some((tk) => tk.trackIds.includes(r.tr.id))} onGrip={onGrip} chH={SZ.ch} />
                        <TimelineLane className="h-auto flex-1 border-b-0 arec-lane" style={gridLane} aria-label={r.tr.name} {...clipLane(r.tr.id, null)}>
                          {cl.map((c) => clipEl(c, r.tr, r.g, variant, r.h))}
                        </TimelineLane>
                        {!r.compact && <TimelineTrackResizeHandle aria-label={`${r.tr.name} Höhe`} />}
                      </TimelineTrack>
                      {chanRows.map((cr) => (
                        <TimelineTrack key={`c${cr.tr.id}:${cr.ch}`} track={`${cr.tr.id}~${cr.ch}`} height={SZ.ch} className="arow chanrow">
                          <ChanHeader tr={cr.tr} group={cr.g} ch={cr.ch} ranges={rangesByTrack.get(cr.tr.id) ?? []} chH={SZ.ch} />
                          <TimelineLane className="h-auto flex-1 border-b-0 arec-lane chanlane" style={gridLane} aria-label={`${cr.tr.name} ${FORMAT_CH[cr.tr.format][cr.ch]}`} {...clipLane(cr.tr.id, cr.ch)}>
                            {cl.map((c) => clipEl(c, cr.tr, cr.g, 'chan', SZ.ch, cr.ch))}
                          </TimelineLane>
                        </TimelineTrack>
                      ))}
                    </div>
                  );
                }
                return null;
              })}
              <div className="flex w-max min-w-full shrink grow" style={{ minHeight: 60 }}>
                <div className="filler-h sticky left-0 z-20 shrink-0 border-e" style={{ width: HEADER_W }} />
                <TimelineLane className="h-auto flex-1 border-b-0 arec-lane" style={gridLane} aria-label="Leer" {...laneProps} />
              </div>

              {/* Überlagerung über alle Spuren: Zeitauswahl, Loop-Bereich, Marker-Linien, Playhead */}
              <div className="pointer-events-none absolute bottom-0 z-[15]" style={{ left: HEADER_W, right: 0, top: RULER_PX }}>
                <TimelineLane className="pointer-events-none h-full border-b-0 bg-transparent" data-refuses-drop="">
                  {loopRange && <div className={`loopregion ${s.loopOn ? 'on' : ''}`} style={unitStyle(loopRange[0], loopRange[1])} />}
                  {s.selection && (
                    <div className="selregion" style={unitStyle(s.selection.a, s.selection.b)} data-selregion>
                      <span>{(s.selection.b - s.selection.a).toFixed(2)} s</span>
                      <RangeHandles sel={s.selection} env={s.envs.find((e) => Math.abs(e.a - s.selection!.a) < 1e-6 && Math.abs(e.b - s.selection!.b) < 1e-6)} pps={s.pps} />
                    </div>
                  )}
                  {s.envs.filter((e) => !(s.selection && Math.abs(e.a - s.selection.a) < 1e-6 && Math.abs(e.b - s.selection.b) < 1e-6)).map((e) => (
                    <div key={e.id} className="envmark" data-env style={unitStyle(e.a, e.b)} title={`Bereichs-Gain ${fmtDb(e.gainDb)}, Fade in ${e.fadeIn.toFixed(2)} s, Fade out ${e.fadeOut.toFixed(2)} s`}>{e.gainDb !== 0 ? fmtDb(e.gainDb) : 'Fade'}</div>
                  ))}
                  {s.recording && s.cutCursor !== null && <div className="cutline" data-cutline style={{ left: `calc(var(--timeline-unit) * ${s.cutCursor})` }}><span>Schnitt</span></div>}
                  {s.markers.map((m) => <div key={m.id} className="mline" data-sel={s.selMarker === m.id ? '' : undefined} style={{ left: `calc(var(--timeline-unit) * ${m.t})` }} />)}
                  <TimelinePlayhead key={phKey} className="playline" />
                </TimelineLane>
              </div>
            </div>
          </TimelineViewport>
          <TimelineTrackScrollbar />
        </div>
        <div className="flex shrink-0 items-stretch">
          <div className="shrink-0 border-e bg-background" style={{ width: HEADER_W }} />
          <TimelineScrollbar className="min-w-0 flex-1" />
        </div>
      </AuTimeline>
      {menu && <ClipMenu at={menu} onClose={() => setMenu(null)} />}
      {band && <div className="rubber" style={{ left: Math.min(band.x0, band.x1), top: Math.min(band.y0, band.y1), width: Math.abs(band.x1 - band.x0), height: Math.abs(band.y1 - band.y0) }} />}
      {hint && <div className={`drophint ${hint.startsWith('Ablegen auf') ? 'ok' : 'no'}`} role="status" data-drophint>{hint}</div>}
    </div>
  );
}
