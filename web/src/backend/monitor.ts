import { useSyncExternalStore } from 'react';
import { api, ApiError, whepOffer, type BeMonitorSel } from './api';
import { authHeader } from './auth';

/** Mithören per WebRTC (SPECIFICATION.md 8.1, 8.1.2, 13.2): eine Sitzung je Browser-Tab, Kanalwahl per PUT /monitor/{session}, WHEP-SDP-Austausch
 *  im Browser (RTCPeerConnection, nur Empfang), Keepalive, Wiederaufbau. Nur Kanalwahl; Pegel und Panorama gibt es nicht. */
export type MonState = 'off' | 'starting' | 'waiting' | 'connecting' | 'playing' | 'error';
export interface MonSnap { state: MonState; /** 404, 503 oder ein Fehlercode des Backends */ code: string | null; detail: string | null; selection: BeMonitorSel[]; downmix: boolean }
export type MonSel = { input: string; channel?: number };
export interface MonCb { ok: () => void; fail: (e: ApiError) => void }

let snap: MonSnap = { state: 'off', code: null, detail: null, selection: [], downmix: false };
const subs = new Set<() => void>();
const set = (p: Partial<MonSnap>) => { snap = { ...snap, ...p }; subs.forEach((f) => f()); };
export const useMonitor = (): MonSnap => useSyncExternalStore((l) => { subs.add(l); return () => { subs.delete(l); }; }, () => snap);
export const monitorSnap = () => snap;

export const WHEP_RETRY_404_MS = 700, WHEP_MAX_404 = 15, WHEP_RETRY_503_MS = 3000, WHEP_MAX_503 = 10, DEBOUNCE_MS = 150;

const rnd = () => Array.from(crypto.getRandomValues(new Uint8Array(4)), (b) => b.toString(16).padStart(2, '0')).join('');
const sid = `ui-${rnd()}`;
export const sessionId = () => sid;

let want: MonSel[] = [];
let pc: RTCPeerConnection | null = null;
let gen = 0; // erhöht bei jedem Abbau: ältere asynchrone Abläufe hören auf
let ka: number | undefined; let deb: number | undefined; let retryT: number | undefined;
let chain: Promise<void> = Promise.resolve();
let audio: HTMLAudioElement | null = null;
const sleep = (ms: number) => new Promise<void>((r) => { retryT = window.setTimeout(r, ms); });

function teardownPc() {
  gen++; clearTimeout(retryT);
  if (pc) { try { pc.close(); } catch { /* */ } pc = null; }
  if (audio) { audio.srcObject = null; }
}
function stopKeepalive() { clearInterval(ka); ka = undefined; }

function gathered(p: RTCPeerConnection, ms: number): Promise<void> {
  if (p.iceGatheringState === 'complete') return Promise.resolve();
  return new Promise((ok) => {
    const done = () => { p.removeEventListener('icegatheringstatechange', ch); clearTimeout(to); ok(); };
    const ch = () => { if (p.iceGatheringState === 'complete') done(); };
    const to = window.setTimeout(done, ms);
    p.addEventListener('icegatheringstatechange', ch);
  });
}

/** WHEP: Angebot senden, bei 404 (Strom noch nicht da) und 503 (MediaMTX fehlt) wiederholen */
async function connect(url: string) {
  const my = ++gen;
  const alive = () => my === gen;
  set({ state: 'connecting', code: null, detail: null });
  const p = new RTCPeerConnection({ iceServers: [] });
  pc = p;
  p.addTransceiver('audio', { direction: 'recvonly' });
  p.ontrack = (e) => {
    if (!audio) { audio = document.createElement('audio'); audio.autoplay = true; audio.style.display = 'none'; document.body.appendChild(audio); }
    audio.srcObject = e.streams[0] ?? new MediaStream([e.track]); void audio.play().catch(() => { /* Autoplay: der Klick auf den Kopfhörer zählt als Eingabe */ });
  };
  p.addEventListener('connectionstatechange', () => {
    if (!alive()) return;
    if (p.connectionState === 'connected') set({ state: 'playing', code: null, detail: null });
    else if (p.connectionState === 'failed') { set({ state: 'error', code: 'connection', detail: 'WebRTC-Verbindung ausgefallen, wird neu aufgebaut' }); teardownPc(); void sleep(2000).then(() => { if (want.length) void enqueue(want); }); }
  });
  try {
    await p.setLocalDescription(await p.createOffer());
    await gathered(p, 2000);
    if (!alive()) return;
    const sdp = p.localDescription?.sdp ?? '';
    let n404 = 0, n503 = 0;
    for (;;) {
      try {
        const ans = await whepOffer(url, sdp);
        if (!alive()) return;
        await p.setRemoteDescription({ type: 'answer', sdp: ans });
        if (alive() && p.connectionState === 'connected') set({ state: 'playing', code: null, detail: null });
        else if (alive() && snap.state !== 'playing') set({ state: 'connecting', code: null, detail: null });
        return;
      } catch (e) {
        if (!alive()) return;
        const st = e instanceof ApiError ? e.status : 0;
        if (st === 404 && n404++ < WHEP_MAX_404) { set({ state: 'waiting', code: '404', detail: null }); await sleep(WHEP_RETRY_404_MS); if (!alive()) return; continue; }
        if ((st === 503 || st === 0) && n503++ < WHEP_MAX_503) { set({ state: 'error', code: st === 0 ? 'network' : '503', detail: null }); await sleep(WHEP_RETRY_503_MS); if (!alive()) return; continue; }
        set({ state: 'error', code: st === 404 ? '404' : st === 503 ? '503' : 'whep', detail: null }); return;
      }
    }
  } catch { if (alive()) set({ state: 'error', code: 'whep', detail: null }); }
}

async function stop(quiet = false) {
  stopKeepalive(); teardownPc();
  if (!quiet) set({ state: 'off', code: null, detail: null, selection: [], downmix: false });
  try { await api.deleteMonitor(sid); } catch { /* keine Sitzung mehr oder Backend weg: egal */ }
}

function startKeepalive(seconds: number) {
  stopKeepalive();
  const every = Math.max(500, Math.min(10, 0.6 * seconds) * 1000);
  ka = window.setInterval(async () => {
    try { await api.keepalive(sid); } catch (e) {
      if (e instanceof ApiError && e.status === 404 && want.length) { teardownPc(); void enqueue(want); } // Sitzung beim Backend weg: neu starten
    }
  }, every);
}

async function sync(select: MonSel[], cb?: MonCb) {
  want = select;
  if (!select.length) { await stop(); cb?.ok(); return; }
  if (snap.state === 'off') set({ state: 'starting', code: null, detail: null });
  try {
    const a = await api.putMonitor(sid, select);
    if (want !== select) return; // inzwischen überholt
    set({ selection: a.selection ?? [], downmix: !!a.downmix, detail: a.state === 'connecting' && a.error ? a.error : null });
    startKeepalive(a.keepaliveSeconds ?? 15);
    cb?.ok();
    if (!pc && a.whepUrl) await connect(a.whepUrl);
  } catch (e) {
    if (!(e instanceof ApiError)) return;
    if (e.status === 0) { set({ state: 'error', code: 'network', detail: null }); return; }
    // Die Wahl wurde abgelehnt: die Sitzung bleibt mit der letzten gültigen Wahl (die Oberfläche setzt sie zurück)
    if (snap.state === 'starting') set({ state: 'off' });
    cb?.fail(e);
  }
}
function enqueue(select: MonSel[], cb?: MonCb) { chain = chain.then(() => sync(select, cb)).catch(() => { /* */ }); return chain; }

/** Kanalwahl setzen (mit kurzer Verzögerung zusammengefasst); `cb` wird für die letzte Wahl gerufen */
export function setMonitor(select: MonSel[], cb?: MonCb) {
  clearTimeout(deb); want = select;
  if (!select.length) { clearTimeout(deb); void enqueue(select, cb); return; }
  deb = window.setTimeout(() => { void enqueue(select, cb); }, DEBOUNCE_MS);
}
/** Beim Beenden der Oberfläche: Sitzung beenden */
export function closeMonitor() { clearTimeout(deb); want = []; void stop(); }
if (typeof window !== 'undefined') window.addEventListener('pagehide', () => { if (want.length) { try { void fetch(`/api/v1/monitor/${sid}`, { method: 'DELETE', keepalive: true, headers: authHeader() }); } catch { /* */ } } });
