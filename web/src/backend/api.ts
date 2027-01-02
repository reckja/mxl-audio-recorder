import { authHeader, getToken, onUnauthorized } from './auth';

/** REST-Schicht des Live-Modus (docs/api.md, SPECIFICATION.md 12.2). Gleicher Origin, Präfix /api/v1, JSON. */

export type ConnState = 'disconnected' | 'pending' | 'connected' | 'no_signal';
export interface BeLive { gapEvents: number; gapFrames: number; overrunFrames: number; readErrors: number; writeErrors: number; recordedFrames: number; bufferFill: number; lastError: string | null }
export interface BeInput {
  id: string; number: number; nmosId: string; label: string; name: string | null; nameUser: boolean;
  format: string | null; channels: number; armed: boolean; armedUnconnected: boolean;
  connection: { state: ConnState; domainId?: string; flowId?: string; senderId?: string };
  level: { peakDb: number; rmsDb: number } | null; live: BeLive | null;
  thru?: boolean; thruLive?: BeThruLive | null;
}
export interface BeThruLive { active: boolean; domainId: string | null; flowId: string | null; frames: number; errors: number; lastError: string | null }
export interface BeRingConfig { on: boolean; by: 'time' | 'size'; minutes: number; gb: number; protect: boolean }
export interface BeRingStatus {
  active: boolean; takeId: string | null; segmentFrames: number; segments: number; windowFrames: number; windowBytes: number; prunedSegments: number; prunedTakes: number;
  limitExceeded: boolean; limitFrames: number | null; limitBytes: number | null; rateBytesPerSecond: number | null; recordableFrames: number | null; freeBytes: number | null;
}
export interface BeRing { config: BeRingConfig; status: BeRingStatus }
export interface BeMonitorSel { input: string; channel: number | null; connected: boolean; channels: number; format: string | null; mode: 'mono' | 'stereo' | 'downmix' | 'channel' }
export interface BeMonitor { session: string; path?: string; whepUrl?: string; state: 'connecting' | 'playing' | 'stopped'; error?: string | null; keepaliveSeconds?: number; selection?: BeMonitorSel[]; downmix?: boolean }
export interface BeStatus { connectedChannels: number; armedUnconnected: number; writeBufferFill: number; freeBytes: number | null }
export interface BeRecording { takeId: string; name: string; startIndex: number }
export interface BeState {
  version: string; mode: 'edit' | 'show'; engine: { available: boolean; error: string | null; realtime: boolean };
  recording: BeRecording | null; inputs: BeInput[]; status: BeStatus; ring?: BeRing;
}
export interface BeTakeFile { slot: string; channel: number; part: number; file: string; startIndex: number; frames: number }
export interface BeTake {
  id: string; name: string; createdUnix: number; complete: boolean; startIndex: number; sampleRate: number; fileFormat: string;
  durationFrames: number | null; files: BeTakeFile[]; ring?: boolean; good?: boolean;
}

export interface BeExportFile { name: string; track: string; section: string; channels: number; bitDepth: number; frames: number; bytes: number; rf64: boolean; state: 'pending' | 'writing' | 'done' }
export interface BeExport {
  id: string; state: 'queued' | 'running' | 'done' | 'failed' | 'cancelled' | 'deleted'; createdUnix: number; startedUnix: number | null; finishedUnix: number | null; options: Record<string, unknown>;
  progress: { framesDone: number; framesTotal: number; fraction: number; filesDone: number; filesTotal: number; current: string | null };
  throttled: boolean; recording: boolean; estimatedBytes: number; files: BeExportFile[]; skipped: { track: string; reason: string }[]; clippedSamples: number; error: { code: string; message: string } | null;
}
export type BeExportRange = { kind: 'all' } | { kind: 'free' | 'selection'; a: number; b: number } | { kind: 'markers'; from: string; to: string } | { kind: 'sections'; markers?: string[] };
/** Projekt (SPECIFICATION.md 12.7): Zeit in Frames (48 kHz) auf dem Takt der Plattform, Kanalindizes 0-basiert */
export type BeFadeShape = 'fast' | 'linear' | 'slow' | 'smooth';
export interface BeGroup { id: string; name: string; color: string; collapsed: boolean }
export interface BeTrackP { id: string; name: string; format: string; nmosId?: string | null; groupId: string; color?: string; mute: boolean; solo: boolean; expanded: boolean; folded: boolean; height?: number }
export interface BeTakeMeta { id: string; name?: string; note: string; bad: boolean; color?: string }
export interface BeClip {
  id: string; trackId: string; takeId: string; start: number; dur: number; srcOffset: number; gainDb: number; refAlign: number; chOffset: number[];
  color?: string; muted?: boolean; bad?: boolean; fadeIn: number; fadeOut: number; fadeInShape: BeFadeShape; fadeOutShape: BeFadeShape;
  fmt?: string; chTaken?: number[]; src?: { trackId: string; ch: number }; live?: boolean;
}
export interface BeMarker { id: string; t: number; name: string; takeId?: string }
export interface BeEnv { id: string; a: number; b: number; gainDb: number; fadeIn: number; fadeOut: number; inShape: BeFadeShape; outShape: BeFadeShape }
export interface BeColl<T> { upsert: T[]; remove: string[] }
export interface BeDelta { groups?: BeColl<BeGroup>; tracks?: BeColl<BeTrackP>; takes?: BeColl<BeTakeMeta>; clips?: BeColl<BeClip>; markers?: BeColl<BeMarker>; envs?: BeColl<BeEnv>; order?: { groups?: string[]; tracks?: string[] } }
export interface BeProject {
  groups: BeGroup[]; tracks: BeTrackP[]; takes: BeTakeMeta[]; clips: BeClip[]; markers: BeMarker[]; envs: BeEnv[]; revision: number; canUndo: boolean; canRedo: boolean;
}
/** Antwort jedes Änderungskommandos (und Inhalt der WebSocket-Meldung `project`, dort mit `event`) */
export interface BeOutcome { revision: number; canUndo: boolean; canRedo: boolean; changed: boolean; created: string[]; delta: BeDelta; removed?: BeClip[]; clamped?: boolean }
export interface BePeaks { takeId: string; slot: string; channel: number; from: number; to: number; columns: number; framesPerColumn: number; min: number[]; max: number[] }
export type BeLevel = 'group' | 'block' | 'channel';
export interface BeClipPatch { gainDb?: number; muted?: boolean; bad?: boolean | null; color?: string | null; fadeIn?: number; fadeOut?: number; fadeInShape?: BeFadeShape; fadeOutShape?: BeFadeShape; chOffset?: number[] }

export class ApiError extends Error {
  constructor(public status: number, public code: string, message: string) { super(message); }
}

/** Eine Anfrage; 401 fragt (einmal für alle) nach dem Token und wiederholt die Anfrage danach */
async function raw(method: string, path: string, body?: unknown, extra?: Record<string, string>, text?: string): Promise<Response> {
  for (;;) {
    const sent = getToken();
    let r: Response;
    const headers: Record<string, string> = { ...authHeader(), ...(extra ?? {}) };
    if (body !== undefined) headers['content-type'] = 'application/json';
    try { r = await fetch('/api/v1' + path, { method, headers, body: text ?? (body !== undefined ? JSON.stringify(body) : undefined) }); } catch (e) { throw new ApiError(0, 'network', (e as Error).message); }
    if (r.status !== 401) return r;
    await onUnauthorized(sent);
  }
}
async function req<T>(method: string, path: string, body?: unknown): Promise<T> {
  const r = await raw(method, path, body);
  if (r.status === 204) return undefined as T;
  let j: unknown = null;
  try { j = await r.json(); } catch { /* kein JSON */ }
  if (!r.ok) {
    const e = (j as { error?: { code?: string; message?: string } } | null)?.error;
    throw new ApiError(r.status, e?.code ?? 'internal', e?.message ?? `HTTP ${r.status}`);
  }
  return j as T;
}
/** WHEP: SDP-Angebot senden; Antwort 201 mit der SDP-Antwort, sonst ApiError mit Statuscode */
export async function whepOffer(url: string, sdp: string): Promise<string> {
  const r = await raw('POST', url.replace(/^\/api\/v1/, ''), undefined, { 'content-type': 'application/sdp' }, sdp);
  if (!r.ok) { let c = ''; try { c = ((await r.json()) as { error?: { code?: string } }).error?.code ?? ''; } catch { /* */ } throw new ApiError(r.status, c || 'internal', `HTTP ${r.status}`); }
  return r.text();
}

export const api = {
  state: () => req<BeState>('GET', '/state'),
  inputs: () => req<{ inputs: BeInput[] }>('GET', '/inputs'),
  createInput: () => req<BeInput>('POST', '/inputs'),
  deleteInput: (id: string) => req<void>('DELETE', `/inputs/${encodeURIComponent(id)}`),
  patchInput: (id: string, patch: { name?: string | null; armed?: boolean; thru?: boolean }) => req<BeInput>('PATCH', `/inputs/${encodeURIComponent(id)}`, patch),
  armAll: (armed: boolean) => req<{ changed: number; unconnected: number }>('POST', '/inputs/arm', { armed }),
  setMode: (mode: 'edit' | 'show') => req<{ mode: 'edit' | 'show' }>('PUT', '/mode', { mode }),
  record: () => req<{ recording: BeRecording }>('POST', '/transport/record', {}),
  stop: () => req<{ take: BeTake }>('POST', '/transport/stop'),
  takes: () => req<{ takes: BeTake[] }>('GET', '/takes'),
  ring: () => req<BeRing>('GET', '/ring'),
  putRing: (patch: Partial<BeRingConfig>) => req<BeRing>('PUT', '/ring', patch),
  patchTake: (id: string, patch: { good: boolean }) => req<BeTake>('PATCH', `/takes/${encodeURIComponent(id)}`, patch),
  putMonitor: (session: string, select: { input: string; channel?: number }[]) => req<BeMonitor>('PUT', `/monitor/${session}`, { select }),
  keepalive: (session: string) => req<void>('POST', `/monitor/${session}/keepalive`),
  deleteMonitor: (session: string) => req<void>('DELETE', `/monitor/${session}`),
  project: () => req<BeProject>('GET', '/project'),
  undo: () => req<BeOutcome>('POST', '/project/undo'),
  redo: () => req<BeOutcome>('POST', '/project/redo'),
  createGroup: (b: { name?: string; color?: string }) => req<BeOutcome>('POST', '/project/groups', b),
  patchGroup: (id: string, b: { name?: string; color?: string; index?: number; collapsed?: boolean }) => req<BeOutcome>('PATCH', `/project/groups/${encodeURIComponent(id)}`, b),
  patchTrack: (id: string, b: { groupId?: string; index?: number; color?: string | null; height?: number | null; mute?: boolean; solo?: boolean; expanded?: boolean; folded?: boolean; coalesce?: string }) => req<BeOutcome>('PATCH', `/project/tracks/${encodeURIComponent(id)}`, b),
  clips: (op: 'split' | 'delete' | 'duplicate' | 'move' | 'drop' | 'trim' | 'patch' | 'paste', b: Record<string, unknown>) => req<BeOutcome>('POST', `/project/clips/${op}`, b),
  syncClip: (id: string) => req<BeOutcome>('POST', `/project/clips/${encodeURIComponent(id)}/sync`),
  range: (b: { op: 'mute' | 'delete' | 'cut' | 'copy' | 'duplicate' | 'normalize'; a: number; b: number; trackIds?: string[] }) => req<BeOutcome>('POST', '/project/range', b),
  putEnv: (b: Record<string, unknown>) => req<BeOutcome>('PUT', '/project/envs', b),
  createMarker: (b: { t: number; name?: string }) => req<BeOutcome>('POST', '/project/markers', b),
  patchMarker: (id: string, b: { t?: number; name?: string; coalesce?: string }) => req<BeOutcome>('PATCH', `/project/markers/${encodeURIComponent(id)}`, b),
  deleteMarker: (id: string) => req<BeOutcome>('DELETE', `/project/markers/${encodeURIComponent(id)}`),
  patchProjectTake: (id: string, b: { name?: string | null; note?: string; bad?: boolean; color?: string | null }) => req<BeOutcome>('PATCH', `/project/takes/${encodeURIComponent(id)}`, b),
  insertTake: (id: string, b: { at: number; trackIds?: string[] }) => req<BeOutcome>('POST', `/project/takes/${encodeURIComponent(id)}/insert`, b),
  removeTake: (id: string) => req<BeOutcome>('POST', `/project/takes/${encodeURIComponent(id)}/remove`),
  peaks: (takeId: string, q: { slot: string; channel: number; columns: number; from: number; to: number }) =>
    req<BePeaks>('GET', `/takes/${encodeURIComponent(takeId)}/peaks?slot=${encodeURIComponent(q.slot)}&channel=${q.channel}&columns=${q.columns}&from=${q.from}&to=${q.to}`),
  exports: () => req<{ exports: BeExport[] }>('GET', '/exports'),
  createExport: (body: Record<string, unknown>) => req<BeExport>('POST', '/exports', body),
  cancelExport: (id: string) => req<BeExport>('POST', `/exports/${id}/cancel`),
  deleteExport: (id: string) => req<void>('DELETE', `/exports/${id}`),
  deleteTake: (id: string) => req<void>('DELETE', `/takes/${encodeURIComponent(id)}`),
};

/** Prüft, ob unter demselben Origin ein aRec-Backend antwortet (JSON mit apiVersion; eine HTML-Fallback-Seite zählt nicht) */
export async function probeBackend(timeoutMs = 1500): Promise<{ name: string; version: string; apiVersion: number } | null> {
  if (typeof location === 'undefined' || (location.protocol !== 'http:' && location.protocol !== 'https:')) return null;
  const ac = new AbortController(); const to = setTimeout(() => ac.abort(), timeoutMs);
  try {
    const r = await fetch('/api/v1/version', { signal: ac.signal });
    // 401 mit code unauthorized: das Backend ist da, es verlangt ein Token (die Version kommt nach der Anmeldung mit dem Zustand)
    if (r.status === 401) { const e = await r.json().catch(() => null); return e?.error?.code === 'unauthorized' ? { name: '', version: '', apiVersion: 1 } : null; }
    if (!r.ok) return null;
    const j = await r.json();
    return j && typeof j === 'object' && typeof j.apiVersion === 'number' ? j : null;
  } catch { return null; } finally { clearTimeout(to); }
}

/** ZIP eines Exports mit Token holen (ein Link kann keinen Authorization-Header senden); Name aus Content-Disposition */
export async function downloadExport(id: string): Promise<{ blob: Blob; name: string }> {
  const r = await raw('GET', `/exports/${id}/download`);
  if (!r.ok) { let c = ''; try { c = ((await r.json()) as { error?: { code?: string } }).error?.code ?? ''; } catch { /* */ } throw new ApiError(r.status, c || 'internal', `HTTP ${r.status}`); }
  const cd = r.headers.get('content-disposition') ?? ''; const m = /filename="?([^";]+)"?/.exec(cd);
  return { blob: await r.blob(), name: m ? m[1] : `export-${id.slice(0, 8)}.zip` };
}
