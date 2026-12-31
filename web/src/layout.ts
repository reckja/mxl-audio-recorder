import type { RowSize } from './types';
export const HEADER_W = 300;
export const RULER_H = 40; // Marker-/Loop-Band 20 + Lineal 20
export const GROUP_H = 26;
export const STRIP_H = 26;
export const METER_W = 92;
export const MIN_PPS = 0.4;
export const MAX_PPS = 300;
/** Zeilenhöhen je Einstellung: Spurzeile, Kanalzeile, kleinste Spurhöhe */
export const ROW_SIZES: Record<RowSize, { track: number; ch: number; min: number }> = {
  compact: { track: 40, ch: 24, min: 34 },
  normal: { track: 56, ch: 32, min: 40 },
  large: { track: 84, ch: 46, min: 60 },
};
export const ROW_LABEL: Record<RowSize, string> = { compact: 'kompakt', normal: 'normal', large: 'gross' };
