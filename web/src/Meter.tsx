import { memo, useEffect, useMemo, useRef, useSyncExternalStore } from 'react';
import { Meter as AudioMeter } from '@/components/audio-ui/meter';
import type { MeterFrame } from '@/components/audio-ui/meter/levels';
import { clock, registerMeter, shownT } from './clock';
import { env } from './wave';
import type { SigKind } from './types';
import { liveMeters } from './backend/live';
import { hash32, h01 } from './util';

/**
 * Simulierte Pegel. Die Anzeige selbst ist audio-ui (Meter: Kanalbalken, Peak-Hold-Strich, Warn-/Clip-Farben);
 * hier wird nur die Quelle simuliert, die audio-ui "live" abonniert (kein React-Render pro Frame).
 */
interface Params {
  n: number; chIdx?: number[]; kind: SigKind; seedKey: string; armed: boolean; ranges: [number, number][]; /** nichts verbunden: Meter bleiben leer */ dead?: boolean;
  /** Live-Modus: echte Pegel des Backends (WebSocket meters) unter seedKey = Eingangs-Id statt der Simulation */ live?: boolean;
}
/** Clip-Anzeige je Kanal: ab -0,5 dBFS gehalten, bis per Klick zurückgesetzt (hier im Browser, nicht im Server) */
const clipHold = new Map<string, boolean>();
const clipLs = new Set<() => void>();
let clipVer = 0;
const setClip = (k: string, v: boolean) => { if ((clipHold.get(k) ?? false) !== v) { clipHold.set(k, v); clipVer++; clipLs.forEach((l) => l()); } };
export const resetClip = (k: string) => setClip(k, false);
export const useClipVersion = () => useSyncExternalStore((l) => { clipLs.add(l); return () => { clipLs.delete(l); }; }, () => clipVer);
export const isClipped = (k: string) => clipHold.get(k) ?? false;
const MIN = -60;

function createSource(get: () => Params) {
  const listeners = new Set<() => void>();
  let frame: MeterFrame = { levels: [], peaks: [] };
  let unreg: (() => void) | null = null;
  let lv: number[] = [], pk: number[] = [], pkT: number[] = [];
  let last = performance.now();
  let idle = false;
  const barsOf = (q: Params) => q.chIdx ?? Array.from({ length: q.n }, (_, i) => i);
  const ensure = () => {
    const bars = barsOf(get());
    if (lv.length !== bars.length) { lv = bars.map(() => MIN); pk = bars.map(() => MIN); pkT = bars.map(() => 0); idle = false; frame = { levels: [...lv], peaks: [...pk] }; }
    return bars;
  };
  const tick = (now: number) => {
    const q = get();
    const bars = ensure();
    const dt = Math.min(0.1, (now - last) / 1000); last = now;
    const tNow = shownT();
    // Pegel laufen auch nur bei "scharf" (Pre-Record), bei Wiedergabe nur unter Clips der Spur
    const lm = q.live ? liveMeters.get(q.seedKey) : undefined;
    const fresh = !!lm && now - lm.at < 600; // Live: keine Meldung seit 0,6 s (getrennt, kein Signal): Meter fallen auf leer
    const active = q.live ? fresh : !q.dead && (q.armed || (clock.playing && q.ranges.some((r) => tNow >= r[0] && tNow <= r[1])));
    if (!active && idle) return;
    const seed = hash32(q.seedKey);
    const tt = clock.playing ? tNow : now / 1000;
    let moving = false;
    for (let i = 0; i < bars.length; i++) {
      const ch = bars[i];
      let target = MIN;
      if (active && q.live) {
        target = Math.max(MIN, Math.min(0, lm!.peak[ch] ?? MIN));
        if (target >= -0.5) setClip(`${q.seedKey}~${ch}`, true);
      } else if (active) {
        const e = env(q.kind, seed + (q.kind === 'amb' || q.kind === 'music' || q.kind === 'play' ? ch * 131 : 0), tt + ch * 0.011);
        const r = 0.78 + 0.22 * h01(seed, ch, Math.floor(now / 55));
        target = Math.max(MIN, 20 * Math.log10(Math.max(1e-4, e * r)) - 2 - (ch === 3 ? 8 : 0) + (q.kind === 'kick' ? 4 : 0));
        if (target >= -0.5) setClip(`${q.seedKey}~${ch}`, true);
      }
      if (target > lv[i]) lv[i] = target; else lv[i] = Math.max(target, lv[i] - 26 * dt);
      if (lv[i] >= pk[i]) { pk[i] = lv[i]; pkT[i] = now; } else if (now - pkT[i] > 1500) pk[i] = Math.max(lv[i], pk[i] - 14 * dt);
      if (lv[i] > MIN + 0.1 || pk[i] > MIN + 0.1) moving = true;
    }
    idle = !active && !moving;
    frame = { levels: [...lv], peaks: [...pk] };
    listeners.forEach((l) => l());
  };
  return {
    getSnapshot: () => { ensure(); return frame; },
    subscribe(l: () => void) {
      listeners.add(l);
      if (!unreg) unreg = registerMeter(tick);
      return () => { listeners.delete(l); if (!listeners.size && unreg) { unreg(); unreg = null; } };
    },
  };
}

interface Props extends Params { height: number; barW: number }
/** Senkrechte Pegelanzeige einer Spur (Balken nebeneinander) oder eines Kanals: audio-ui Meter, vertical, -60..0 dBFS, mit Clip-LEDs */
export const Meter = memo(function Meter(p: Props) {
  const ref = useRef<Params>(p); ref.current = p;
  const src = useMemo(() => createSource(() => ref.current), []);
  useClipVersion();
  useEffect(() => { /* Quelle wird vom Meter abonniert */ }, []);
  const bars = p.chIdx ?? Array.from({ length: p.n }, (_, i) => i);
  const gap = 1;
  const w = bars.length * p.barW + (bars.length - 1) * gap;
  const led = 4;
  return (
    <div style={{ width: w, height: p.height }} className="meterbox" data-bars={bars.length}>
      <div className="cliprow" style={{ height: led, gap }}>
        {bars.map((ch) => {
          const k = `${p.seedKey}~${ch}`;
          return <i key={ch} className={isClipped(k) ? 'on' : ''} data-clip-led={k} title={isClipped(k) ? 'Clip (0 dBFS erreicht) – Klick setzt zurück' : 'Clip-Anzeige'} style={{ width: p.barW }}
            onPointerDown={(e) => { e.stopPropagation(); resetClip(k); }} />;
        })}
      </div>
      <AudioMeter
        aria-label="Pegel"
        orientation="vertical" scale="linear" min={-60} max={0} warnThreshold={-12} clipThreshold={-0.5}
        source={src}
        className="gap-px"
        style={{ ['--meter-thickness' as string]: `${p.barW}px`, width: w, height: p.height - led - 1 } as React.CSSProperties}
      />
    </div>
  );
});
