import { wsProtocols } from './auth';

/** WebSocket /api/v1/ws mit Wiederaufbau (wachsende Wartezeit). Der Server sendet nur; die erste Nachricht ist der ganze Zustand. */
export type WsStatus = 'connecting' | 'connected' | 'disconnected';
export interface WsOpts { onMessage: (m: { type: string; [k: string]: unknown }) => void; onStatus: (s: WsStatus) => void; minMs?: number; maxMs?: number; /** Verbindung kam nicht zustande (zum Beispiel 401: der Browser meldet nur "geschlossen") */ onRejected?: () => void }

export function openWs(o: WsOpts): () => void {
  const min = o.minMs ?? 500, max = o.maxMs ?? 10000;
  let ws: WebSocket | null = null, timer = 0, wait = min, stopped = false, opened = false;
  const url = `${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/api/v1/ws`;
  const connect = () => {
    if (stopped) return;
    o.onStatus('connecting');
    opened = false;
    try { ws = new WebSocket(url, wsProtocols()); } catch { retry(); return; }
    ws.onopen = () => { opened = true; o.onStatus('connected'); };
    ws.onmessage = (e) => {
      wait = min; // erste Nachricht erhalten: Backoff zurücksetzen
      try { const m = JSON.parse(String(e.data)); if (m && typeof m.type === 'string') o.onMessage(m); } catch { /* ungültige Nachricht ignorieren */ }
    };
    ws.onclose = () => { ws = null; if (!stopped) { o.onStatus('disconnected'); if (!opened) o.onRejected?.(); retry(); } };
    ws.onerror = () => { /* onclose folgt */ };
  };
  const retry = () => { if (stopped) return; clearTimeout(timer); timer = window.setTimeout(connect, wait); wait = Math.min(max, wait * 2); };
  connect();
  return () => { stopped = true; clearTimeout(timer); ws?.close(); };
}
