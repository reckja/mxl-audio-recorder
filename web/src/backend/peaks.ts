import { api } from './api';
import { SR } from './project';

/** Wellenform aus dem Backend (`GET /takes/{id}/peaks`, SPECIFICATION.md 12.7): Kacheln von 512 Spalten je Clip, Auflösung folgt dem Zoom.
 *  Fertige Takes ändern sich nie, darum reicht ein Zwischenspeicher im Arbeitsspeicher (LRU). Ein Take ohne Dateien oder noch nicht fertig bleibt leer. */
export const TILE = 512;
interface Tile { min: Float32Array; max: Float32Array }
const cache = new Map<string, Tile | null>();
const failedAt = new Map<string, number>();
const inflight = new Set<string>();
const wanted = new Map<string, () => Promise<void>>();
const subs = new Set<() => void>();
let timer: ReturnType<typeof setTimeout> | null = null;
let version = 0;
export const subscribePeaks = (f: () => void) => { subs.add(f); return () => { subs.delete(f); }; };
export const peaksVersion = () => version;
export const requestLog: string[] = []; // nur für Tests

const keyOf = (takeId: string, slot: string, ch: number, pps: number, tile: number, off: number) => `${takeId}|${slot}|${ch}|${pps.toFixed(3)}|${off}|${tile}`;

function flush() {
  timer = null;
  const jobs = [...wanted.values()]; wanted.clear();
  void (async () => { for (const j of jobs.slice(0, 64)) await j(); })();
}
/** Kachel holen: liefert sie, wenn sie da ist, sonst wird sie (leicht verzögert) geladen und die Abonnenten werden benachrichtigt.
 *  `off` = Clip-Anfang in der Quelle (Frames ab Take-Start), `dur` = Clip-Länge (Frames), `tile` = Nummer der Kachel ab Clip-Anfang bei `pps` */
export function getTile(takeId: string, slot: string, ch: number, pps: number, tile: number, off: number, dur: number): Tile | null | undefined {
  const k = keyOf(takeId, slot, ch, pps, tile, off);
  if (cache.has(k)) { const v = cache.get(k)!; cache.delete(k); cache.set(k, v); return v; }
  if (inflight.has(k)) return undefined;
  const bad = failedAt.get(k); if (bad && Date.now() - bad < 4000) return null;
  wanted.set(k, async () => {
    if (inflight.has(k) || cache.has(k)) return;
    inflight.add(k);
    const fpp = SR / pps; // Frames je Pixel
    const from = Math.round(off + tile * TILE * fpp);
    const to = Math.min(off + dur, Math.round(off + (tile + 1) * TILE * fpp));
    const cols = Math.max(1, Math.min(TILE, Math.round((to - from) / fpp)));
    try {
      if (to <= from) throw new Error('empty');
      requestLog.push(`${takeId} ${slot} ${ch + 1} ${from} ${to} ${cols}`);
      const r = await api.peaks(takeId, { slot, channel: ch + 1, columns: cols, from, to });
      cache.set(k, { min: Float32Array.from(r.min), max: Float32Array.from(r.max) });
      if (cache.size > 1500) cache.delete(cache.keys().next().value as string);
    } catch { failedAt.set(k, Date.now()); }
    inflight.delete(k); version++; subs.forEach((f) => f());
  });
  if (!timer) timer = setTimeout(flush, 90);
  return undefined;
}
