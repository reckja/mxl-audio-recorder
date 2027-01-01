import { useSyncExternalStore } from 'react';

/** Token der HTTP-Schnittstelle (SPECIFICATION.md 13.2 und 14.1): nur in sessionStorage, nie in der Adresse, nie im Log, nie angezeigt. */
const KEY = 'arec.token';
export const getToken = (): string | null => { try { return sessionStorage.getItem(KEY); } catch { return null; } };
const store = (t: string | null) => { try { if (t === null) sessionStorage.removeItem(KEY); else sessionStorage.setItem(KEY, t); } catch { /* ohne Speicher: nur im Arbeitsspeicher */ mem = t; } };
let mem: string | null = null;

export interface AuthSnap { asking: boolean; rejected: boolean }
let snap: AuthSnap = { asking: false, rejected: false };
const subs = new Set<() => void>();
const set = (s: AuthSnap) => { snap = s; subs.forEach((f) => f()); };
export const useAuth = (): AuthSnap => useSyncExternalStore((l) => { subs.add(l); return () => { subs.delete(l); }; }, () => snap);

let pending: Promise<void> | null = null;
let done: (() => void) | null = null;
/** Fragt den Benutzer nach dem Token (ein Dialog für alle wartenden Anfragen); `rejected`: das bisherige Token wurde abgelehnt */
function ask(rejected: boolean): Promise<void> {
  if (!pending) { pending = new Promise<void>((ok) => { done = ok; }); }
  set({ asking: true, rejected: rejected || snap.rejected });
  return pending;
}
/** Vom Dialog: Token übernehmen und alle wartenden Anfragen wiederholen */
export function submitToken(t: string) {
  store(t.trim()); const f = done; pending = null; done = null;
  set({ asking: false, rejected: false }); f?.();
}
/** Antwort 401: war das gesendete Token noch das gültige, wird es verworfen und neu gefragt; sonst genügt die Wiederholung mit dem neuen */
export async function onUnauthorized(sent: string | null): Promise<void> {
  const cur = getToken() ?? mem;
  if (cur !== null && cur !== sent) return;
  store(null); mem = null;
  await ask(sent !== null);
}
export const authHeader = (): Record<string, string> => { const t = getToken() ?? mem; return t ? { authorization: `Bearer ${t}` } : {}; };
/** Unterprotokolle des WebSocket: das Token reist nie in der Adresse */
export const wsProtocols = (): string[] => { const t = getToken() ?? mem; return t ? ['arec.v1', `arec.token.${t}`] : ['arec.v1']; };
