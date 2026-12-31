import { memo, useEffect, useRef, useSyncExternalStore } from 'react';
import { drawWave } from './wave';
import { getWindow, subscribeWindow } from './clock';
import type { Format, SigKind } from './types';

interface Props {
  /** Clip-Anfang in Sekunden (auf der Timeline) und Länge */
  start: number; dur: number; srcOffset: number; gain: number;
  kind: SigKind; seed: number; format: Format; chs: number[]; stack: boolean;
  pps: number; h: number;
}
/**
 * Wellenform eines Clips (erfundene Hüllkurve, siehe wave.ts) auf einem Canvas.
 * Gezeichnet wird nur der sichtbare Ausschnitt (aus audio-ui onRangeChange), Farbe = CSS-Farbe des Clips (audio-ui: --primary).
 */
export const Wave = memo(function Wave(p: Props) {
  const ref = useRef<HTMLCanvasElement>(null);
  const win = useSyncExternalStore(subscribeWindow, getWindow);
  const X = p.start * p.pps, W = Math.max(2, p.dur * p.pps);
  let x0 = Math.max(0, win.q0 - X), x1 = Math.min(W, win.q1 - X);
  x0 = Math.floor(x0 / 256) * 256; x1 = Math.min(W, Math.ceil(x1 / 256) * 256);
  const cw = Math.max(0, Math.ceil(x1 - x0));
  useEffect(() => {
    const cv = ref.current; if (!cv || cw <= 0 || p.h < 4) return;
    cv.width = cw; cv.height = p.h;
    const ctx = cv.getContext('2d')!;
    const color = getComputedStyle(cv).color;
    drawWave(ctx, cw, p.h, { kind: p.kind, seed: p.seed, format: p.format, chs: p.chs, stack: p.stack, srcT0: p.srcOffset + x0 / p.pps, pps: p.pps, gain: p.gain, color });
  }, [cw, x0, p.h, p.pps, p.srcOffset, p.gain, p.kind, p.seed, p.stack, p.chs.join(','), p.format, p.start, p.dur > 0]);
  if (cw <= 0) return null;
  return <canvas ref={ref} style={{ position: 'absolute', left: x0, top: 0, width: cw, height: p.h, pointerEvents: 'none' }} />;
});
