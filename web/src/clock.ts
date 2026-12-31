import { useSyncExternalStore } from 'react';

/** d = Anzeige-Verzögerung in s (Mithören): Cursor und Meter zeigen t - d, alles andere arbeitet mit der echten Position t */
export const clock = { t: 0, d: 0, playing: false, recording: false };
export const shownT = () => Math.max(0, clock.t - clock.d);
const ls = new Set<() => void>();
export function setClockT(t: number) { if (t !== clock.t) { clock.t = t; ls.forEach((l) => l()); } }
export function subscribeClock(l: () => void) { ls.add(l); return () => { ls.delete(l); }; }
export function useClockT(): number {
  return useSyncExternalStore(subscribeClock, () => clock.t);
}

const meters = new Set<(now: number) => void>();
let raf = 0;
function loop() {
  const now = performance.now();
  meters.forEach((f) => f(now));
  raf = meters.size ? requestAnimationFrame(loop) : 0;
}
export function registerMeter(fn: (now: number) => void) {
  meters.add(fn);
  if (!raf) raf = requestAnimationFrame(loop);
  return () => { meters.delete(fn); };
}

/** Zoom-Anker (Zeit unter einer Bildschirm-x-Position soll beim Zoomen stehen bleiben) */
export const zoomAnchor = { t: 0, x: 0, pending: false };
export const view = { scrollEl: null as HTMLDivElement | null, pps: 4.4, center: false };

/** Sichtbares Zeitfenster der Timeline (aus audio-ui onRangeChange), auf 256-px-Blöcke gerundet, damit Wellenformen beim Scrollen nicht pixelweise neu gezeichnet werden */
export interface WinSnap { q0: number; q1: number; pps: number }
let winSnap: WinSnap = { q0: 0, q1: 2000, pps: 4.4 };
const winLs = new Set<() => void>();
export function setWindow(from: number, to: number, pps: number) {
  const q0 = Math.floor((from * pps - 300) / 256) * 256, q1 = Math.ceil((to * pps + 300) / 256) * 256;
  if (q0 !== winSnap.q0 || q1 !== winSnap.q1 || pps !== winSnap.pps) { winSnap = { q0, q1, pps }; winLs.forEach((l) => l()); }
}
export const subscribeWindow = (l: () => void) => { winLs.add(l); return () => { winLs.delete(l); }; };
export const getWindow = () => winSnap;

/** Live-Position als audio-ui "PositionSource": die Timeline folgt ihr ohne React-Render (Playhead gleitet per CSS-Variable) */
export const clockSource = { getSnapshot: () => shownT(), subscribe: subscribeClock };
