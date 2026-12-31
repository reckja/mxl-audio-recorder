import { useSyncExternalStore, type Dispatch } from 'react';
import { clock, setClockT, view } from './clock';
import type { Action } from './store';
import { MAX_PPS, MIN_PPS } from './layout';
import { clamp } from './util';

/** Der audio-ui-Viewport (Scroll-Container der Timeline), von Timeline.tsx gesetzt */
const pauseSubs = new Set<() => void>(); let paused = false;
/** `manual` = Mitte-halten pausiert (manuell gescrollt); Änderungen werden gemeldet, damit der Knopf es anzeigen kann */
export const viewport = {
  el: null as HTMLElement | null, headerW: 300,
  get manual() { return paused; },
  set manual(v: boolean) { if (v !== paused) { paused = v; pauseSubs.forEach((f) => f()); } },
};
export const usePaused = () => useSyncExternalStore((cb) => { pauseSubs.add(cb); return () => { pauseSubs.delete(cb); }; }, () => paused);
/** Cursor in die Mitte des sichtbaren Spurbereichs scrollen (Modus "Mitte halten"); links von 0 kann nicht gescrollt werden, dort läuft der Cursor von links ein */
export function centerNow() {
  const el = viewport.el; if (!el) return;
  const laneW = el.clientWidth - viewport.headerW;
  const target = Math.max(0, clock.t * view.pps - laneW / 2);
  if (Math.abs(el.scrollLeft - target) > 0.5) el.scrollLeft = target;
}

/** Zoom über unseren Zustand (audio-ui bekommt ihn als kontrollierte `zoom`-Prop); die Zeit unter dem Anker bleibt an ihrer Bildschirmposition */
export function zoomTo(dispatch: Dispatch<Action>, np: number, anchorT?: number, anchorX?: number) {
  const el = viewport.el; const old = view.pps;
  np = clamp(np, MIN_PPS, MAX_PPS);
  if (Math.abs(np - old) < 1e-9) return;
  if (el) {
    const laneW = el.clientWidth - viewport.headerW;
    let x = anchorX, t = anchorT;
    if (view.center) { x = laneW / 2; t = clock.t; }
    if (x === undefined || t === undefined) {
      const px = clock.t * old - el.scrollLeft;
      x = px >= 0 && px <= laneW ? px : laneW / 2;
      t = (el.scrollLeft + x) / old;
    }
    const fix = () => { el.scrollLeft = Math.max(0, t! * np - x!); };
    dispatch({ type: 'set_pps', pps: np });
    // audio-ui schreibt die Playhead-Einheit beim Herauszoomen erst mit der nächsten Positionsänderung: kurz anstupsen
    const nudge = () => setClockT(clock.t + 1e-6);
    requestAnimationFrame(() => { fix(); nudge(); requestAnimationFrame(() => { fix(); nudge(); }); });
  } else dispatch({ type: 'set_pps', pps: np });
}
export const zoomBy = (dispatch: Dispatch<Action>, factor: number) => zoomTo(dispatch, view.pps * factor);
export function scrollToTime(t: number) {
  const el = viewport.el; if (!el) return;
  const laneW = el.clientWidth - viewport.headerW;
  const x = t * view.pps - el.scrollLeft;
  if (x >= 20 && x <= laneW - 20) return; // schon sichtbar: nicht scrollen
  el.scrollLeft = Math.max(0, t * view.pps - laneW * 0.2);
}
