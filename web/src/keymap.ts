import { useSyncExternalStore } from 'react';

export interface KeyAction { id: string; label: string; def: string }
export const KEY_ACTIONS: KeyAction[] = [
  { id: 'play', label: 'Wiedergabe / Stop', def: 'Space' },
  { id: 'record', label: 'Aufnahme', def: 'R' },
  { id: 'split', label: 'Teilen am Cursor', def: 'C' },
  { id: 'delete', label: 'Auswahl löschen', def: 'Delete' },
  { id: 'marker', label: 'Marker setzen', def: 'M' },
  { id: 'zoomIn', label: 'Zoom rein', def: '2' },
  { id: 'zoomOut', label: 'Zoom raus', def: '1' },
  { id: 'home', label: 'Zum Anfang', def: 'Home' },
  { id: 'loop', label: 'Loop aus Zeitauswahl', def: 'Mod+L' },
  { id: 'duplicate', label: 'Duplizieren', def: 'Mod+D' },
  { id: 'copy', label: 'Kopieren', def: 'Mod+C' },
  { id: 'cut', label: 'Ausschneiden', def: 'Mod+X' },
  { id: 'paste', label: 'Einfügen', def: 'Mod+V' },
  { id: 'undo', label: 'Rückgängig', def: 'Mod+Z' },
  { id: 'redo', label: 'Wiederherstellen', def: 'Mod+Shift+Z' },
];
/** Feste Zweitbelegungen (nicht änderbar) */
export const KEY_ALIASES: Record<string, string> = { Backspace: 'delete', '+': 'zoomIn', '=': 'zoomIn', '-': 'zoomOut', _: 'zoomOut', 'Mod+Y': 'redo' };
export const FIXED_KEYS: [string, string][] = [['Esc', 'Auswahl aufheben'], ['Alt (halten)', 'Einzelkanal umschalten'], ['Strg/⌘ + Mausrad', 'Zoom'], ['Entf (Marker gewählt)', 'Marker löschen']];

export const learning = { on: false };
const KEY = 'arec.keys.v1';
const defaults = () => Object.fromEntries(KEY_ACTIONS.map((a) => [a.id, a.def])) as Record<string, string>;
function load(): Record<string, string> {
  try {
    const o = JSON.parse(localStorage.getItem(KEY) ?? 'null');
    if (o && typeof o === 'object') return { ...defaults(), ...sanitize(o) };
  } catch { /* ignorieren */ }
  return defaults();
}
function sanitize(o: Record<string, unknown>) {
  const out: Record<string, string> = {};
  for (const a of KEY_ACTIONS) if (typeof o[a.id] === 'string' && (o[a.id] as string).length > 0 && (o[a.id] as string).length < 40) out[a.id] = o[a.id] as string;
  return out;
}
let map = load();
const ls = new Set<() => void>();
const save = () => { try { localStorage.setItem(KEY, JSON.stringify(map)); } catch { /* ignorieren */ } ls.forEach((l) => l()); };
export const getKeymap = () => map;
export function useKeymap() { return useSyncExternalStore((l) => { ls.add(l); return () => { ls.delete(l); }; }, getKeymap); }

/** Tastenkombination aus einem Tastaturereignis (null bei reinem Modifier) */
export function comboOf(e: KeyboardEvent, ignoreAlt = false): string | null {
  if (['Control', 'Shift', 'Alt', 'Meta', 'AltGraph', 'CapsLock'].includes(e.key)) return null;
  let k: string;
  if (/^Digit\d$/.test(e.code)) k = e.code.slice(5);
  else if (/^Key[A-Z]$/.test(e.code)) k = e.code.slice(3);
  else if (/^Numpad\d$/.test(e.code)) k = 'Num' + e.code.slice(6);
  else if (e.key === ' ') k = 'Space';
  else k = e.key.length === 1 ? e.key.toUpperCase() : e.key;
  return `${e.ctrlKey || e.metaKey ? 'Mod+' : ''}${e.altKey && !ignoreAlt ? 'Alt+' : ''}${e.shiftKey ? 'Shift+' : ''}${k}`;
}
export const comboLabel = (c: string) => c.replace('Mod+', 'Strg/⌘+').replace('Space', 'Leertaste').replace('Delete', 'Entf').replace(/\+/g, ' + ').replace(/ \+ $/, '+');
export function matchAction(e: KeyboardEvent, ignoreAlt = false): string | null {
  const c = comboOf(e, ignoreAlt); if (!c) return null;
  for (const a of KEY_ACTIONS) if (map[a.id] === c) return a.id;
  return KEY_ALIASES[c] ?? null;
}
const RESERVED = ['Escape', 'Alt+', 'Tab'];
/** Weist eine Kombination zu; meldet Konflikte (nichts wird geändert) */
export function assignKey(id: string, combo: string): { ok: boolean; msg: string } {
  if (RESERVED.some((r) => combo === r || (r.endsWith('+') && combo === r.slice(0, -1)))) return { ok: false, msg: `${comboLabel(combo)} ist reserviert` };
  const other = KEY_ACTIONS.find((a) => a.id !== id && map[a.id] === combo);
  if (other) return { ok: false, msg: `${comboLabel(combo)} ist bereits belegt durch „${other.label}“` };
  if (KEY_ALIASES[combo] && KEY_ALIASES[combo] !== id) return { ok: false, msg: `${comboLabel(combo)} ist fest belegt (${KEY_ACTIONS.find((a) => a.id === KEY_ALIASES[combo])?.label})` };
  map = { ...map, [id]: combo }; save();
  return { ok: true, msg: `${KEY_ACTIONS.find((a) => a.id === id)?.label}: ${comboLabel(combo)}` };
}
export function resetKeys() { map = defaults(); save(); }
export const exportKeys = () => JSON.stringify({ format: 'arec-shortcuts', version: 1, keys: map }, null, 2);
export function importKeys(text: string): { ok: boolean; msg: string } {
  let o: { format?: string; version?: number; keys?: Record<string, unknown> };
  try { o = JSON.parse(text); } catch (e) { return { ok: false, msg: 'Kein gültiges JSON: ' + (e as Error).message }; }
  if (!o || o.format !== 'arec-shortcuts') return { ok: false, msg: 'Kein aRec-Tastaturkürzel-Export (format ≠ arec-shortcuts)' };
  if (o.version !== 1) return { ok: false, msg: `Nicht unterstützte Version ${String(o.version)}` };
  const keys = sanitize((o.keys ?? {}) as Record<string, unknown>);
  const vals = Object.values({ ...defaults(), ...keys });
  const dup = vals.find((v, i) => vals.indexOf(v) !== i);
  if (dup) return { ok: false, msg: `Doppelt belegt: ${comboLabel(dup)}` };
  map = { ...defaults(), ...keys }; save();
  return { ok: true, msg: `${Object.keys(keys).length} Kürzel importiert` };
}
