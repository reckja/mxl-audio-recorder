import type { Format, SigKind } from './types';
import { clamp, h01 } from './util';

const sstep = (x: number) => { x = clamp(x, 0, 1); return x * x * (3 - 2 * x); };

/** Erfundene Hüllkurve (0..1) je Signaltyp. t in Sekunden Quellzeit. */
export function env(kind: SigKind, seed: number, t: number): number {
  const ph = ((seed % 1000) / 1000) * 6.283;
  switch (kind) {
    case 'kick': { const p = ((t % 1) + 1) % 1; return Math.exp(-p * 9) * 0.95 + 0.01; }
    case 'snare': { const p = (((t - 0.5) % 1) + 1) % 1; return Math.exp(-p * 7) * 0.8 + 0.01; }
    case 'hat': { const p = ((t % 0.25) + 0.25) % 0.25; return Math.exp(-p * 28) * 0.38 * (0.7 + 0.3 * (Math.floor(t / 0.25) % 2)) + 0.01; }
    case 'tom': { if (Math.floor(t / 2) % 4 < 3) return 0.015; const p = t % 0.5; return Math.exp(-p * 8) * 0.8 * (Math.floor(t / 0.5) % 2 ? 1 : 0.75); }
    case 'oh': { const p = t % 0.5; return 0.12 + Math.exp(-p * 6) * 0.3; }
    case 'speech': {
      const g = sstep(Math.sin(t * 0.37 + ph) * 2 + 0.6);
      const syl = Math.abs(Math.sin(t * 5.3 + ph)) * Math.abs(Math.sin(t * 1.7 + ph * 2));
      return g * (0.15 + 0.65 * syl) + 0.01;
    }
    case 'music': return 0.2 + 0.22 * Math.abs(Math.sin(t * 0.9 + ph)) * (0.6 + 0.4 * Math.sin(t * 0.13 + ph)) + 0.15 * Math.exp((-(((t % 0.5) + 0.5) % 0.5)) * 5);
    case 'amb': return 0.12 + 0.1 * Math.sin(t * 0.21 + ph) ** 2 + 0.3 * sstep(Math.sin(t * 0.05 + ph) * 3 - 1.2) * (0.7 + 0.3 * Math.sin(t * 3.1 + ph));
    case 'play': return 0.3 + 0.25 * Math.abs(Math.sin(t * 0.6 + ph));
  }
}

export function chScale(format: Format, ch: number): number {
  if (format === 'mono' || format === 'stereo') return 1;
  if (ch === 3) return 0.45; // LFE
  if (ch === 2) return 0.9;
  if (ch >= 6) return 0.6;
  if (ch >= 4) return 0.7;
  return 1;
}

export function peak(kind: SigKind, seed: number, ch: number, t0: number, t1: number, n: number): number {
  let m = 0;
  const s2 = kind === 'amb' || kind === 'music' || kind === 'play' ? seed + ch * 131 : seed;
  for (let i = 0; i < n; i++) {
    const t = t0 + ((t1 - t0) * (i + 0.5)) / n;
    const e = env(kind, s2, t);
    const r = 0.6 + 0.4 * h01(seed, ch, Math.floor(t * 300));
    if (e * r > m) m = e * r;
  }
  return Math.min(1, m);
}

export interface WaveOpts {
  kind: SigKind; seed: number; format: Format; chs: number[]; stack: boolean;
  srcT0: number; pps: number; gain: number; color: string; chShift?: number;
}
/** Zeichnet Wellenform. Canvas-Pixel x entspricht Quellzeit srcT0 + x/pps. */
export function drawWave(ctx: CanvasRenderingContext2D, w: number, h: number, o: WaveOpts) {
  ctx.clearRect(0, 0, w, h);
  const lanes = o.stack ? o.chs.length : 1;
  const lh = h / lanes;
  const n = o.pps < 20 ? 8 : o.pps < 100 ? 4 : 2;
  ctx.fillStyle = o.color;
  const g = Math.pow(10, o.gain / 20);
  for (let l = 0; l < lanes; l++) {
    const cy = l * lh + lh / 2;
    const amp = (lh / 2) * 0.92;
    for (let x = 0; x < w; x++) {
      const t0 = o.srcT0 + x / o.pps - (o.chShift ?? 0);
      const t1 = t0 + 1 / o.pps;
      let p = 0;
      if (o.stack) p = peak(o.kind, o.seed, o.chs[l], t0, t1, n) * chScale(o.format, o.chs[l]);
      else for (const c of o.chs) p = Math.max(p, peak(o.kind, o.seed, c, t0, t1, n) * chScale(o.format, c));
      p = Math.min(1, p * g);
      if (p <= 0.004) { ctx.fillRect(x, cy, 1, 1); continue; }
      const up = p * amp, dn = p * amp * (0.75 + 0.25 * h01(o.seed, o.chs[l], Math.floor(t0 * 500)));
      ctx.fillRect(x, cy - up, 1, up + dn);
    }
    if (l > 0) { ctx.globalAlpha = 0.25; ctx.fillRect(0, l * lh, w, 1); ctx.globalAlpha = 1; }
  }
}
