import type { Timebase } from './types';
export const clamp = (v: number, a: number, b: number) => Math.min(b, Math.max(a, v));
export function hash32(str: string): number {
  let h = 2166136261;
  for (let i = 0; i < str.length; i++) { h ^= str.charCodeAt(i); h = Math.imul(h, 16777619); }
  return h >>> 0;
}
export function h01(a: number, b: number, c: number): number {
  let x = (a ^ Math.imul(b + 1, 0x9e3779b1) ^ Math.imul(c | 0, 0x85ebca6b)) >>> 0;
  x = Math.imul(x ^ (x >>> 15), 0x2c1b3c6d);
  x = Math.imul(x ^ (x >>> 12), 0x297a2d39);
  x ^= x >>> 15;
  return (x >>> 0) / 4294967296;
}
const p2 = (n: number, l = 2) => String(Math.floor(n)).padStart(l, '0');
export function fmtHMS(t: number, ms = true): string {
  const neg = t < 0; t = Math.abs(t);
  const h = Math.floor(t / 3600), m = Math.floor((t % 3600) / 60), s = Math.floor(t % 60);
  const f = Math.floor((t % 1) * 1000);
  return (neg ? '-' : '') + `${p2(h)}:${p2(m)}:${p2(s)}` + (ms ? `.${p2(f, 3)}` : '');
}
export function fmtTb(t: number, tb: Timebase): string {
  switch (tb) {
    case 'rec': return fmtHMS(t);
    case 'clock': return fmtHMS(14 * 3600 + 3 * 60 + 12 + t);
    case 'mxl': { const v = 1798632037 + t; return `${Math.floor(v)}.${String(Math.floor((v % 1) * 1000)).padStart(3, '0')}`; }
    case 'ltc': {
      const tt = 10 * 3600 + t; const f = Math.floor((tt % 1) * 25);
      return `${fmtHMS(tt, false)}:${String(f).padStart(2, '0')}`;
    }
  }
}

/** Lineal-Beschriftung je Zeitbasis (aus Sekunden im Projekt) */
export function fmtRuler(t: number, step: number, tb: Timebase): string {
  const dec = step > 0 && isFinite(step) ? Math.min(3, Math.max(0, Math.ceil(-Math.log10(step) - 1e-9))) : 0;
  const hms = (v: number) => { const w = Math.round(v * 10 ** dec) / 10 ** dec; const h = Math.floor(w / 3600), m = Math.floor((w % 3600) / 60), s = w - h * 3600 - m * 60; return `${p2(h)}:${p2(m)}:${dec ? s.toFixed(dec).padStart(3 + dec, '0') : p2(s)}`; };
  switch (tb) {
    case 'rec': { const w = Math.round(t * 10 ** dec) / 10 ** dec; const m = Math.floor(w / 60); return `${m}:${dec ? (w - m * 60).toFixed(dec).padStart(3 + dec, '0') : p2(w - m * 60)}`; }
    case 'clock': return hms(14 * 3600 + 3 * 60 + 12 + t);
    case 'ltc': return hms(10 * 3600 + t);
    case 'mxl': { const v = (1798632037 + t) % 100000; return `…${dec ? v.toFixed(dec).padStart(6 + dec, '0') : p2(v, 5)}`; }
  }
}

export function fmtMS(t: number, dec = 0): string {
  const m = Math.floor(t / 60), s = t - m * 60;
  return `${m}:${dec ? s.toFixed(dec).padStart(3 + dec, '0') : p2(s)}`;
}
export const fmtDb = (db: number) => `${db > 0 ? '+' : db < 0 ? '−' : ''}${Math.abs(db).toFixed(1)} dB`;
export const fmtMs = (s: number) => `${s > 0 ? '+' : s < 0 ? '−' : ''}${Math.abs(Math.round(s * 1000))} ms`;
/** Dauer grob als "4 h 20 min" / "35 min" / "50 s" */
export function fmtDur(sec: number): string {
  if (!isFinite(sec)) return '∞';
  if (sec < 90) return `${Math.round(sec)} s`;
  const m = Math.round(sec / 60); const h = Math.floor(m / 60), mm = m % 60;
  return h ? `${h} h${mm ? ` ${mm} min` : ''}` : `${mm} min`;
}
