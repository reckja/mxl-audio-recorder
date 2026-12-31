import { useRef, type PointerEvent as RPE } from 'react';
import { useApp } from './ctx';
import { FADE_SHAPES, type Env, type FadeShape } from './types';
import { LOCK_MSG } from './store';
import { fmtDb } from './util';

/** Kurvenform eines Fades: 0 = stumm, 1 = voll */
export const fadeCurve = (shape: FadeShape, x: number) => (shape === 'fast' ? 1 - (1 - x) * (1 - x) : shape === 'slow' ? x * x : shape === 'smooth' ? x * x * (3 - 2 * x) : x);
const nextShape = (s: FadeShape): FadeShape => FADE_SHAPES[(FADE_SHAPES.findIndex((f) => f.id === s) + 1) % FADE_SHAPES.length].id;

/**
 * Griffe am markierten Bereich (Konzept wie audio-ui, eigener Code): Gain-Griff oben in der Mitte (hoch/runter ziehen, Marke in dB),
 * Fade-Griffe oben in den Ecken (ziehen = Länge, Klick = nächste Kurvenform: schnell, linear, langsam, glatt).
 * Wirkt als nicht-destruktive Hüllkurve auf den Bereich, es wird nichts geschnitten.
 */
export function RangeHandles({ sel, env, pps }: { sel: { a: number; b: number }; env?: Env; pps: number }) {
  const { state: s, dispatch } = useApp();
  const locked = s.mode === 'show';
  const e0 = env ?? { gainDb: 0, fadeIn: 0, fadeOut: 0, inShape: 'linear' as FadeShape, outShape: 'linear' as FadeShape };
  const dur = sel.b - sel.a;
  const set = (patch: Partial<Env>) => dispatch({ type: 'env_set', a: sel.a, b: sel.b, patch });
  const ref = useRef(e0); ref.current = e0;
  const drag = (ev: RPE, move: (dx: number, dy: number) => void, click?: () => void) => {
    ev.stopPropagation(); ev.preventDefault();
    if (locked) { dispatch({ type: 'toast', msg: LOCK_MSG }); return; }
    const x0 = ev.clientX, y0 = ev.clientY; let moved = false;
    const mv = (m: PointerEvent) => { const dx = m.clientX - x0, dy = m.clientY - y0; if (!moved && Math.abs(dx) + Math.abs(dy) < 3) return; moved = true; move(dx, dy); };
    const up = () => { window.removeEventListener('pointermove', mv); window.removeEventListener('pointerup', up); if (!moved) click?.(); };
    window.addEventListener('pointermove', mv); window.addEventListener('pointerup', up);
  };
  const g0 = useRef(0), f0 = useRef(0);
  const W = Math.max(1, dur * pps);
  const poly = (len: number, shape: FadeShape, rev: boolean) => {
    const w = Math.min(W, len * pps); if (w < 2) return '';
    const pts: string[] = [];
    for (let i = 0; i <= 12; i++) { const x = i / 12; const y = 1 - fadeCurve(shape, rev ? 1 - x : x); pts.push(`${(x * w).toFixed(1)},${(y * 16).toFixed(1)}`); }
    return `0,16 ${pts.join(' ')} ${w.toFixed(1)},16`;
  };
  return (
    <>
      {e0.fadeIn > 0 && <svg className="rfade in" width={Math.min(W, e0.fadeIn * pps)} height={16} data-fade-curve="in"><polygon points={poly(e0.fadeIn, e0.inShape, false)} /></svg>}
      {e0.fadeOut > 0 && <svg className="rfade out" width={Math.min(W, e0.fadeOut * pps)} height={16} data-fade-curve="out"><polygon points={poly(e0.fadeOut, e0.outShape, true)} /></svg>}
      <button className="rhandle gain" data-range-gain title="Gain des Bereichs: hoch/runter ziehen, Doppelklick = 0 dB" onPointerDown={(e) => { g0.current = ref.current.gainDb; drag(e, (_dx, dy) => set({ gainDb: g0.current - dy * 0.1 })); }}
        onDoubleClick={(e) => { e.stopPropagation(); if (!locked) set({ gainDb: 0 }); }}>{e0.gainDb === 0 ? '± dB' : fmtDb(e0.gainDb)}</button>
      <button className="rhandle fade in" data-range-fade="in" title={`Fade in: ziehen = Länge, Klick = Kurvenform (${FADE_SHAPES.find((f) => f.id === e0.inShape)?.label})`}
        onPointerDown={(e) => { f0.current = ref.current.fadeIn; drag(e, (dx) => set({ fadeIn: f0.current + dx / pps }), () => set({ inShape: nextShape(ref.current.inShape) })); }}>{e0.fadeIn > 0 ? FADE_SHAPES.find((f) => f.id === e0.inShape)?.label : ''}</button>
      <button className="rhandle fade out" data-range-fade="out" title={`Fade out: ziehen = Länge, Klick = Kurvenform (${FADE_SHAPES.find((f) => f.id === e0.outShape)?.label})`}
        onPointerDown={(e) => { f0.current = ref.current.fadeOut; drag(e, (dx) => set({ fadeOut: f0.current - dx / pps }), () => set({ outShape: nextShape(ref.current.outShape) })); }}>{e0.fadeOut > 0 ? FADE_SHAPES.find((f) => f.id === e0.outShape)?.label : ''}</button>
    </>
  );
}
