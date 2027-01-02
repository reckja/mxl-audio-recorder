import { memo, useEffect, useRef, useSyncExternalStore } from 'react';
import { isLive } from './backend/live';
import { getTile, peaksVersion, subscribePeaks, TILE } from './backend/peaks';
import { drawWave } from './wave';
import { getWindow, subscribeWindow } from './clock';
import type { Format, SigKind } from './types';

interface Props {
  /** Clip-Anfang in Sekunden (auf der Timeline) und Länge */
  start: number; dur: number; srcOffset: number; gain: number;
  kind: SigKind; seed: number; format: Format; chs: number[]; stack: boolean;
  pps: number; h: number;
  /** Live-Modus: echte Wellenform dieses Takes und Slots aus dem Backend (sonst erfundene Hüllkurve, Demo) */ takeId?: string; slot?: string;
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
  const real = isLive() && !!p.takeId && !!p.slot;
  const pv = useSyncExternalStore(subscribePeaks, peaksVersion);
  useEffect(() => {
    const cv = ref.current; if (!cv || cw <= 0 || p.h < 4) return;
    cv.width = cw; cv.height = p.h;
    const ctx = cv.getContext('2d')!;
    const color = getComputedStyle(cv).color;
    if (real) {
      ctx.clearRect(0, 0, cw, p.h);
      const lanes = p.stack ? p.chs.length : 1; const lh = p.h / lanes; const amp = (lh / 2) * 0.92; const g = Math.pow(10, p.gain / 20);
      const off = Math.round(p.srcOffset * 48000), dur = Math.round(p.dur * 48000);
      ctx.fillStyle = color;
      for (let l = 0; l < lanes; l++) {
        const cy = l * lh + lh / 2; const chs = p.stack ? [p.chs[l]] : p.chs;
        for (let x = 0; x < cw; x++) {
          const px = x0 + x; const tile = Math.floor(px / TILE); const col = px - tile * TILE;
          let lo = 0, hi = 0;
          for (const c of chs) { const t = getTile(p.takeId!, p.slot!, c, p.pps, tile, off, dur); if (t && col < t.max.length) { lo = Math.min(lo, t.min[col]); hi = Math.max(hi, t.max[col]); } }
          const top = cy - Math.min(1, hi * g) * amp, bot = cy - Math.max(-1, lo * g) * amp;
          ctx.fillRect(x, top, 1, Math.max(1, bot - top));
        }
        if (l > 0) { ctx.globalAlpha = 0.25; ctx.fillRect(0, l * lh, cw, 1); ctx.globalAlpha = 1; }
      }
      return;
    }
    drawWave(ctx, cw, p.h, { kind: p.kind, seed: p.seed, format: p.format, chs: p.chs, stack: p.stack, srcT0: p.srcOffset + x0 / p.pps, pps: p.pps, gain: p.gain, color });
  }, [pv, cw, x0, p.h, p.pps, p.srcOffset, p.gain, p.kind, p.seed, p.stack, p.chs.join(','), p.format, p.start, p.dur > 0]);
  if (cw <= 0) return null;
  return <canvas ref={ref} style={{ position: 'absolute', left: x0, top: 0, width: cw, height: p.h, pointerEvents: 'none' }} />;
});
