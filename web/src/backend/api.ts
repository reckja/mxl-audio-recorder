/** REST-Schicht des Live-Modus (docs/api.md, SPECIFICATION.md 12.2). Gleicher Origin, Präfix /api/v1, JSON. */

export type ConnState = 'disconnected' | 'pending' | 'connected' | 'no_signal';
export interface BeLive { gapEvents: number; gapFrames: number; overrunFrames: number; readErrors: number; writeErrors: number; recordedFrames: number; bufferFill: number; lastError: string | null }
export interface BeInput {
  id: string; number: number; nmosId: string; label: string; name: string | null; nameUser: boolean;
  format: string | null; channels: number; armed: boolean; armedUnconnected: boolean;
  connection: { state: ConnState; domainId?: string; flowId?: string; senderId?: string };
  level: { peakDb: number; rmsDb: number } | null; live: BeLive | null;
}
export interface BeStatus { connectedChannels: number; armedUnconnected: number; writeBufferFill: number; freeBytes: number | null }
export interface BeRecording { takeId: string; name: string; startIndex: number }
export interface BeState {
  version: string; mode: 'edit' | 'show'; engine: { available: boolean; error: string | null; realtime: boolean };
  recording: BeRecording | null; inputs: BeInput[]; status: BeStatus;
}
export interface BeTakeFile { slot: string; channel: number; part: number; file: string; startIndex: number; frames: number }
export interface BeTake {
  id: string; name: string; createdUnix: number; complete: boolean; startIndex: number; sampleRate: number; fileFormat: string;
  durationFrames: number | null; files: BeTakeFile[];
}

export class ApiError extends Error {
  constructor(public status: number, public code: string, message: string) { super(message); }
}

async function req<T>(method: string, path: string, body?: unknown): Promise<T> {
  let r: Response;
  try {
    r = await fetch('/api/v1' + path, { method, headers: body !== undefined ? { 'content-type': 'application/json' } : undefined, body: body !== undefined ? JSON.stringify(body) : undefined });
  } catch (e) { throw new ApiError(0, 'network', (e as Error).message); }
  if (r.status === 204) return undefined as T;
  let j: unknown = null;
  try { j = await r.json(); } catch { /* kein JSON */ }
  if (!r.ok) {
    const e = (j as { error?: { code?: string; message?: string } } | null)?.error;
    throw new ApiError(r.status, e?.code ?? 'internal', e?.message ?? `HTTP ${r.status}`);
  }
  return j as T;
}

export const api = {
  state: () => req<BeState>('GET', '/state'),
  inputs: () => req<{ inputs: BeInput[] }>('GET', '/inputs'),
  createInput: () => req<BeInput>('POST', '/inputs'),
  deleteInput: (id: string) => req<void>('DELETE', `/inputs/${encodeURIComponent(id)}`),
  patchInput: (id: string, patch: { name?: string | null; armed?: boolean }) => req<BeInput>('PATCH', `/inputs/${encodeURIComponent(id)}`, patch),
  armAll: (armed: boolean) => req<{ changed: number; unconnected: number }>('POST', '/inputs/arm', { armed }),
  setMode: (mode: 'edit' | 'show') => req<{ mode: 'edit' | 'show' }>('PUT', '/mode', { mode }),
  record: () => req<{ recording: BeRecording }>('POST', '/transport/record', {}),
  stop: () => req<{ take: BeTake }>('POST', '/transport/stop'),
  takes: () => req<{ takes: BeTake[] }>('GET', '/takes'),
  deleteTake: (id: string) => req<void>('DELETE', `/takes/${encodeURIComponent(id)}`),
};

/** Prüft, ob unter demselben Origin ein aRec-Backend antwortet (JSON mit apiVersion; eine HTML-Fallback-Seite zählt nicht) */
export async function probeBackend(timeoutMs = 1500): Promise<{ name: string; version: string; apiVersion: number } | null> {
  if (typeof location === 'undefined' || (location.protocol !== 'http:' && location.protocol !== 'https:')) return null;
  const ac = new AbortController(); const to = setTimeout(() => ac.abort(), timeoutMs);
  try {
    const r = await fetch('/api/v1/version', { signal: ac.signal });
    if (!r.ok) return null;
    const j = await r.json();
    return j && typeof j === 'object' && typeof j.apiVersion === 'number' ? j : null;
  } catch { return null; } finally { clearTimeout(to); }
}
