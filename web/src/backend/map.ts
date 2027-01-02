import { isFormat, type Format, type Group, type Track } from '../types';
import type { BeInput } from './api';
import type { TrackOverlay } from './project';

/** Im Live-Modus gibt es genau eine Gruppe (Gruppen sind noch nicht am Backend, 12.4) */
export const LIVE_GROUP_ID = 'g-live';
export const liveGroup = (old?: Group): Group => ({ id: LIVE_GROUP_ID, name: 'Inputs', color: old?.color ?? '#4f8fd6', collapsed: old?.collapsed ?? false });

/** Verbindungsanzeige einer Spur (3.6, 12.2): grau none, grün sig, orange pending/nosig, rot armnone/err */
export type LiveConn = 'none' | 'armnone' | 'err' | 'pending' | 'nosig' | 'sig';
export function liveConn(i: Pick<BeInput, 'armedUnconnected' | 'connection' | 'live'>): LiveConn {
  if (i.live?.lastError) return 'err';
  if (i.armedUnconnected) return 'armnone';
  switch (i.connection.state) {
    case 'connected': return 'sig';
    case 'no_signal': return 'nosig';
    case 'pending': return 'pending';
    default: return 'none';
  }
}

/** Spurformat aus dem Eingang: `format` des Backends; ohne Verbindung null, dann Platzhalter Mono (die Oberfläche zeigt "–") */
export function formatOf(i: Pick<BeInput, 'format' | 'channels'>): Format {
  if (i.format && isFormat(i.format)) return i.format;
  if (i.channels > 0 && isFormat(`n${i.channels}`)) return `n${i.channels}` as Format;
  return 'mono';
}

/** Eingang des Backends als Spur der Oberfläche; lokale Eigenschaften (Farbe, Höhe, aufgeklappt) bleiben erhalten */
export function trackFromInput(i: BeInput, old?: Track, ov?: TrackOverlay, firstGroup?: string): Track {
  const live = i.connection.state !== 'disconnected';
  return {
    mute: false, solo: false, monitor: false, expanded: false, folded: false, kind: 'music', ...old,
    thru: i.thru ?? true, id: i.id, name: i.name ?? i.label, format: formatOf(i), groupId: ov?.groupId ?? firstGroup ?? LIVE_GROUP_ID, armed: i.armed, input: i.label,
    nameUser: i.nameUser, nmos: i.nmosId, be: i,
    ...(ov ? { mute: ov.mute, solo: ov.solo, expanded: ov.expanded && formatOf(i) !== 'mono', folded: ov.folded, color: ov.color, height: ov.height } : {}),
    conn: live ? { id: i.connection.flowId ?? i.connection.senderId ?? i.id, name: i.name ?? i.label, ch: i.channels, silent: i.connection.state === 'no_signal' } : null,
  };
}
