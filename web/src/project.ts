import { FORMATS, isFormat, FORMAT_CH, type Clip, type Format, type Group, type Marker, type State, type Take, type Track } from './types';
import { bytesText, readZip, textBytes, writeZip } from './zip';

export const PROJECT_FORMAT = 'arec-project';
export const PROJECT_VERSION = 1;

export interface ProjectFile {
  format: string; version: number; exportedAt: string; note: string;
  settings: { rowSize: string; bitDepth: number; sampleRate: number; ring: unknown; autoTake: boolean; snap: number; timebase: string };
  groups: Group[]; tracks: Track[]; takes: Take[]; clips: Clip[]; markers: Marker[];
}

export function exportProject(s: State): ProjectFile {
  return {
    format: PROJECT_FORMAT, version: PROJECT_VERSION, exportedAt: new Date().toISOString(),
    note: 'aRec UI-Prototyp: Audio ist simuliert. Im ZIP liegen nur stumme Platzhalter-WAVs.',
    settings: { rowSize: s.settings.rowSize, bitDepth: s.settings.bitDepth, sampleRate: 48000, ring: s.settings.ring, autoTake: s.settings.autoTake, snap: s.snap, timebase: s.timebase },
    groups: s.groups, tracks: s.tracks, takes: s.takes, clips: s.clips, markers: s.markers,
  };
}
export const projectJson = (s: State) => JSON.stringify(exportProject(s), null, 2);

export interface Validation { ok: boolean; errors: string[]; warnings: string[]; data?: ProjectFile }
const isNum = (x: unknown): x is number => typeof x === 'number' && Number.isFinite(x);
const isStr = (x: unknown): x is string => typeof x === 'string';

/** Prüft Version und Struktur; meldet alle Probleme mit Fundstelle */
export function validateProject(text: string): Validation {
  const errors: string[] = [], warnings: string[] = [];
  let o: Record<string, unknown>;
  try { o = JSON.parse(text); } catch (e) { return { ok: false, errors: ['Kein gültiges JSON: ' + (e as Error).message], warnings }; }
  if (!o || typeof o !== 'object' || Array.isArray(o)) return { ok: false, errors: ['Oberste Ebene ist kein Objekt'], warnings };
  if (o.format !== PROJECT_FORMAT) errors.push(`format ist „${String(o.format)}“, erwartet „${PROJECT_FORMAT}“`);
  if (!isNum(o.version)) errors.push('version fehlt oder ist keine Zahl');
  else if (o.version > PROJECT_VERSION) errors.push(`Projektversion ${o.version} ist neuer als diese aRec-Version (unterstützt: ${PROJECT_VERSION})`);
  else if (o.version < 1) errors.push(`Ungültige Projektversion ${o.version}`);
  for (const k of ['groups', 'tracks', 'takes', 'clips', 'markers']) if (!Array.isArray(o[k])) errors.push(`${k} fehlt oder ist keine Liste`);
  if (errors.length) return { ok: false, errors, warnings };
  const groups = o.groups as Group[], tracks = o.tracks as Track[], takes = o.takes as Take[], clips = o.clips as Clip[], markers = o.markers as Marker[];
  const gid = new Set<string>(), tid = new Set<string>(), kid = new Set<string>(), cid = new Set<string>();
  groups.forEach((g, i) => {
    if (!g || !isStr(g.id) || !isStr(g.name)) { errors.push(`groups[${i}]: id/name fehlt`); return; }
    if (gid.has(g.id)) errors.push(`groups[${i}]: doppelte id ${g.id}`); gid.add(g.id);
    if (!isStr(g.color)) errors.push(`groups[${i}] (${g.name}): color fehlt`);
  });
  tracks.forEach((t, i) => {
    if (!t || !isStr(t.id) || !isStr(t.name)) { errors.push(`tracks[${i}]: id/name fehlt`); return; }
    if (tid.has(t.id)) errors.push(`tracks[${i}]: doppelte id ${t.id}`); tid.add(t.id);
    if (!isFormat(t.format)) errors.push(`tracks[${i}] (${t.name}): unbekanntes Format „${String(t.format)}“ (erlaubt: ${FORMATS.join(', ')})`);
    if (!gid.has(t.groupId)) errors.push(`tracks[${i}] (${t.name}): Gruppe „${String(t.groupId)}“ existiert nicht`);
    if (!isStr(t.nmos)) warnings.push(`tracks[${i}] (${t.name}): keine NMOS-UUID`);
  });
  takes.forEach((k, i) => {
    if (!k || !isStr(k.id)) { errors.push(`takes[${i}]: id fehlt`); return; }
    if (kid.has(k.id)) errors.push(`takes[${i}]: doppelte id ${k.id}`); kid.add(k.id);
    if (!isNum(k.start) || !isNum(k.dur)) errors.push(`takes[${i}] (${k.name}): start/dur keine Zahlen`);
    if (!isStr(k.name)) errors.push(`takes[${i}]: name fehlt`);
  });
  clips.forEach((c, i) => {
    if (!c || !isStr(c.id)) { errors.push(`clips[${i}]: id fehlt`); return; }
    if (cid.has(c.id)) errors.push(`clips[${i}]: doppelte id ${c.id}`); cid.add(c.id);
    if (!tid.has(c.trackId)) errors.push(`clips[${i}]: Spur „${String(c.trackId)}“ existiert nicht`);
    if (!kid.has(c.takeId)) errors.push(`clips[${i}]: Take „${String(c.takeId)}“ existiert nicht`);
    if (!isNum(c.start) || !isNum(c.dur) || !isNum(c.srcOffset) || !isNum(c.gainDb) || !isNum(c.refAlign)) errors.push(`clips[${i}]: start/dur/srcOffset/gainDb/refAlign müssen Zahlen sein`);
    else if (c.dur < 0 || c.start < 0) errors.push(`clips[${i}]: negative Zeit`);
    const tr = tracks.find((t) => t.id === c.trackId);
    if (tr && isFormat(tr.format) && (!Array.isArray(c.chOffset) || c.chOffset.length !== FORMAT_CH[isFormat(c.fmt) ? c.fmt : tr.format].length)) errors.push(`clips[${i}]: chOffset hat nicht ${FORMAT_CH[tr.format].length} Einträge (Format ${tr.format})`);
  });
  markers.forEach((m, i) => { if (!m || !isStr(m.id) || !isNum(m.t) || !isStr(m.name)) errors.push(`markers[${i}]: id/t/name ungültig`); });
  return { ok: errors.length === 0, errors, warnings, data: errors.length ? undefined : (o as unknown as ProjectFile) };
}

/** Stummes Platzhalter-WAV (PCM, 48 kHz, 24 bit), eindeutig als Platzhalter gekennzeichnet (LIST/INFO ICMT) */
export function placeholderWav(channels: number, label: string): Uint8Array {
  const frames = 480, bps = 3;
  const cmt = textBytes(`aRec PLATZHALTER - kein echtes Audio (UI-Prototyp): ${label}\0`);
  const cmtPad = cmt.length % 2 ? cmt.length + 1 : cmt.length;
  const listLen = 4 + 8 + cmtPad;
  const dataLen = frames * channels * bps;
  const buf = new Uint8Array(12 + 24 + 8 + listLen + 8 + dataLen); const v = new DataView(buf.buffer);
  const w4 = (o: number, s: string) => { for (let i = 0; i < 4; i++) buf[o + i] = s.charCodeAt(i); };
  w4(0, 'RIFF'); v.setUint32(4, buf.length - 8, true); w4(8, 'WAVE');
  w4(12, 'fmt '); v.setUint32(16, 16, true); v.setUint16(20, 1, true); v.setUint16(22, channels, true); v.setUint32(24, 48000, true);
  v.setUint32(28, 48000 * channels * bps, true); v.setUint16(32, channels * bps, true); v.setUint16(34, 24, true);
  let o = 36; w4(o, 'LIST'); v.setUint32(o + 4, listLen, true); w4(o + 8, 'INFO'); w4(o + 12, 'ICMT'); v.setUint32(o + 16, cmt.length, true); buf.set(cmt, o + 20); o += 8 + listLen;
  w4(o, 'data'); v.setUint32(o + 4, dataLen, true);
  return buf;
}
export const wavChannels = (b: Uint8Array) => (b.length > 24 ? new DataView(b.buffer, b.byteOffset).getUint16(22, true) : 0);
const safe = (n: string) => n.replace(/[^A-Za-z0-9äöüÄÖÜ_.-]+/g, '_');
export const wavName = (t: Track, i: number) => `audio/${String(i + 1).padStart(2, '0')}_${safe(t.name)}_PLATZHALTER.wav`;

export function buildZip(s: State): Uint8Array {
  const files: { name: string; data: Uint8Array }[] = [{ name: 'project.json', data: textBytes(projectJson(s)) }];
  files.push({ name: 'audio/LIES-MICH.txt', data: textBytes('aRec UI-Prototyp.\nDie WAV-Dateien in diesem Ordner sind stumme PLATZHALTER (10 ms, 48 kHz, 24 bit) mit der Kanalzahl der jeweiligen Spur.\nEs gibt kein echtes Audio, da der Prototyp alles simuliert.\n') });
  s.tracks.forEach((t, i) => files.push({ name: wavName(t, i), data: placeholderWav(FORMAT_CH[t.format].length, `${t.name} (${t.format})`) }));
  return writeZip(files);
}
export function parseZip(buf: Uint8Array): Validation {
  const { files, problems } = readZip(buf);
  if (problems.length && !files.size) return { ok: false, errors: problems, warnings: [] };
  const pj = files.get('project.json');
  if (!pj) return { ok: false, errors: [...problems, 'project.json fehlt im ZIP'], warnings: [] };
  const v = validateProject(bytesText(pj));
  v.errors.unshift(...problems);
  v.ok = v.errors.length === 0; if (!v.ok) v.data = undefined;
  if (v.data) {
    (v.data.tracks as Track[]).forEach((t, i) => {
      const w = files.get(wavName(t, i));
      if (!w) v.warnings.push(`audio: ${wavName(t, i)} fehlt`);
      else if (wavChannels(w) !== FORMAT_CH[t.format].length) v.warnings.push(`audio: ${t.name} hat ${wavChannels(w)} Kanäle, erwartet ${FORMAT_CH[t.format].length}`);
    });
  }
  return v;
}
export type { Format };
