import { FORMAT_CH, type Format } from './types';

/** Heruntermischen fürs Mithören (nur Anzeige und Vorschau; die Aufnahme bleibt diskret).
 * ITU-R BS.775: Center und Surrounds -3 dB, Höhenkanäle -6 dB, LFE weggelassen. Gewichte (links, rechts) linear. */
const C3 = Math.SQRT1_2; // -3 dB
const H6 = 0.5; // -6 dB
export function downmixGain(fmt: Format, chName: string): [number, number] {
  if (fmt === 'amb1') { // Ambisonics (AmbiX W Y Z X): einfache virtuelle Stereo-Mikrofone aus W und Y; Z und X nicht verwendet (Annahme)
    return chName === 'W' ? [C3, C3] : chName === 'Y' ? [0.5, -0.5] : [0, 0];
  }
  if (fmt === 'mono') return [C3, C3];
  if (/^n\d+$/.test(fmt)) { const i = Number(chName) - 1; return i % 2 === 0 ? [1, 0] : [0, 1]; } // Block ohne Surround-Bedeutung: abwechselnd links/rechts (Annahme)
  if (chName === 'LFE') return [0, 0];
  if (chName === 'C') return [C3, C3];
  if (/^L/.test(chName)) return /^L[a-z]*t/.test(chName) ? [H6, 0] : /^L(s|ss|rs)$/.test(chName) ? [C3, 0] : [1, 0];
  if (/^R/.test(chName)) return /^R[a-z]*t/.test(chName) ? [0, H6] : /^R(s|ss|rs)$/.test(chName) ? [0, C3] : [0, 1];
  return [0, 0];
}
export const dbOf = (g: number) => (g <= 0 ? null : Math.round(20 * Math.log10(g) * 10) / 10);
export const gainText = (g: [number, number]): string => {
  const part = (v: number, side: string) => { const d = dbOf(v); return d === null ? '' : `${side} ${d === 0 ? '0' : String(d).replace('-', '−')} dB`; };
  const t = [part(g[0], 'L'), part(g[1], 'R')].filter(Boolean).join(' · ');
  return t || 'nicht im Downmix (LFE)';
};
export const needsDownmix = (fmt: Format) => FORMAT_CH[fmt].length >= 3;
