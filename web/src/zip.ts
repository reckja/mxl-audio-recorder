/** Minimaler ZIP-Schreiber/-Leser ohne Kompression (Methode 0 "stored"), mit CRC-32. Eigener Code, keine Abhängigkeit. */
const TABLE = (() => { const t = new Uint32Array(256); for (let n = 0; n < 256; n++) { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; t[n] = c >>> 0; } return t; })();
export function crc32(b: Uint8Array): number { let c = 0xffffffff; for (let i = 0; i < b.length; i++) c = TABLE[(c ^ b[i]) & 255] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; }
const enc = new TextEncoder(), dec = new TextDecoder();

export function writeZip(files: { name: string; data: Uint8Array }[]): Uint8Array {
  const parts: Uint8Array[] = []; const central: Uint8Array[] = []; let off = 0;
  const u16 = (v: DataView, o: number, x: number) => v.setUint16(o, x, true), u32 = (v: DataView, o: number, x: number) => v.setUint32(o, x, true);
  for (const f of files) {
    const name = enc.encode(f.name), crc = crc32(f.data);
    const lh = new Uint8Array(30 + name.length); const v = new DataView(lh.buffer);
    u32(v, 0, 0x04034b50); u16(v, 4, 20); u16(v, 6, 0x0800); u16(v, 8, 0); u16(v, 10, 0); u16(v, 12, 0x21); u32(v, 14, crc); u32(v, 18, f.data.length); u32(v, 22, f.data.length); u16(v, 26, name.length); u16(v, 28, 0);
    lh.set(name, 30);
    const ch = new Uint8Array(46 + name.length); const c = new DataView(ch.buffer);
    u32(c, 0, 0x02014b50); u16(c, 4, 20); u16(c, 6, 20); u16(c, 8, 0x0800); u16(c, 10, 0); u16(c, 12, 0); u16(c, 14, 0x21); u32(c, 16, crc); u32(c, 20, f.data.length); u32(c, 24, f.data.length); u16(c, 28, name.length); u32(c, 42, off);
    ch.set(name, 46);
    parts.push(lh, f.data); central.push(ch); off += lh.length + f.data.length;
  }
  const csize = central.reduce((a, b) => a + b.length, 0);
  const end = new Uint8Array(22); const e = new DataView(end.buffer);
  u32(e, 0, 0x06054b50); u16(e, 8, files.length); u16(e, 10, files.length); u32(e, 12, csize); u32(e, 16, off);
  const all = [...parts, ...central, end]; const out = new Uint8Array(all.reduce((a, b) => a + b.length, 0));
  let p = 0; for (const a of all) { out.set(a, p); p += a.length; }
  return out;
}
export function readZip(buf: Uint8Array): { files: Map<string, Uint8Array>; problems: string[] } {
  const files = new Map<string, Uint8Array>(); const problems: string[] = [];
  const v = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
  let eocd = -1; for (let i = buf.length - 22; i >= Math.max(0, buf.length - 70000); i--) if (v.getUint32(i, true) === 0x06054b50) { eocd = i; break; }
  if (eocd < 0) { problems.push('Kein ZIP-Archiv (Dateiende-Kennung fehlt)'); return { files, problems }; }
  const n = v.getUint16(eocd + 10, true); let p = v.getUint32(eocd + 16, true);
  for (let i = 0; i < n; i++) {
    if (p + 46 > buf.length || v.getUint32(p, true) !== 0x02014b50) { problems.push('Beschädigtes Inhaltsverzeichnis'); break; }
    const method = v.getUint16(p + 10, true), crc = v.getUint32(p + 16, true), csz = v.getUint32(p + 20, true);
    const nl = v.getUint16(p + 28, true), xl = v.getUint16(p + 30, true), cl = v.getUint16(p + 32, true), lo = v.getUint32(p + 42, true);
    const name = dec.decode(buf.subarray(p + 46, p + 46 + nl));
    p += 46 + nl + xl + cl;
    if (method !== 0) { problems.push(`${name}: Kompression ${method} wird nicht unterstützt (nur unkomprimierte ZIPs)`); continue; }
    const lnl = v.getUint16(lo + 26, true), lxl = v.getUint16(lo + 28, true); const s = lo + 30 + lnl + lxl;
    const data = buf.slice(s, s + csz);
    if (crc32(data) !== crc) { problems.push(`${name}: Prüfsumme (CRC-32) stimmt nicht`); continue; }
    files.set(name, data);
  }
  return { files, problems };
}
export const textBytes = (s: string) => enc.encode(s);
export const bytesText = (b: Uint8Array) => dec.decode(b);
export function toB64(b: Uint8Array): string { let s = ''; for (let i = 0; i < b.length; i += 8192) s += String.fromCharCode(...b.subarray(i, i + 8192)); return btoa(s); }
export function fromB64(t: string): Uint8Array { const s = atob(t.replace(/\s+/g, '')); const b = new Uint8Array(s.length); for (let i = 0; i < s.length; i++) b[i] = s.charCodeAt(i); return b; }
