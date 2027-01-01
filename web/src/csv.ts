import { FORMATS, FORMAT_LABEL, type Format, type State } from './types';
import { orderedTracks, trackEmpty } from './store';

const q = (v: string) => (/[;"\n,]/.test(v) ? `"${v.replace(/"/g, '""')}"` : v);
export const CSV_HEAD = ['Nummer', 'NMOS-UUID', 'Name', 'Gruppe', 'Format'];
/** Format aus dem CSV-Text (Mono, Stereo, 3.0, 4.0 Quadro, 4.0 Ambisonics, 5.1, 7.1, 5.1.4, 7.1.4; Kurzformen erlaubt) */
export function parseFormat(txt: string): Format | null {
  const x = txt.trim().toLowerCase().replace(/\s+/g, ' ');
  const hit = FORMATS.find((f) => FORMAT_LABEL[f].toLowerCase() === x || f === x);
  if (hit) return hit;
  if (x === 'quadro' || x === 'quad' || x === '4.0') return '4.0';
  if (x === 'ambisonics' || x === 'ambisonic' || x === 'foa' || x === 'ambix') return 'amb1';
  return null;
}
export function namesCsv(s: State): string {
  const g = new Map(s.groups.map((x) => [x.id, x.name]));
  return [CSV_HEAD.join(';'), ...orderedTracks(s).map((t, i) => [String(i + 1), t.nmos, q(t.name), q(g.get(t.groupId) ?? ''), FORMAT_LABEL[t.format]].join(';'))].join('\n') + '\n';
}
function parseLine(line: string, d: string): string[] {
  const out: string[] = []; let cur = ''; let inq = false;
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (inq) { if (c === '"') { if (line[i + 1] === '"') { cur += '"'; i++; } else inq = false; } else cur += c; }
    else if (c === '"') inq = true; else if (c === d) { out.push(cur); cur = ''; } else cur += c;
  }
  out.push(cur); return out.map((x) => x.trim());
}
export interface CsvRow { line: number; raw: string; trackId?: string; num?: number; nmos?: string; from?: { name: string; group: string }; name?: string; group?: string; newGroup?: boolean; format?: Format; fromFormat?: Format; error?: string; note?: string; changed: boolean }
export function previewCsv(s: State, text: string): { rows: CsvRow[]; errors: number; changes: number } {
  const lines = text.replace(/\r/g, '').split('\n'); const rows: CsvRow[] = [];
  const ord = orderedTracks(s); const gname = new Map(s.groups.map((g) => [g.id, g.name]));
  const first = lines.find((l) => l.trim()) ?? '';
  const d = [';', ',', '\t'].reduce((b, x) => (first.split(x).length > first.split(b).length ? x : b), ';');
  const seen = new Set<string>();
  lines.forEach((raw, i) => {
    if (!raw.trim()) return;
    const f = parseLine(raw, d);
    if (i === 0 && /nummer|nr/i.test(f[0]) && !/^\d+$/.test(f[0])) return; // Kopfzeile
    const r: CsvRow = { line: i + 1, raw, changed: false };
    rows.push(r);
    if (f.length < 4) { r.error = `4 oder 5 Spalten erwartet (Nummer; NMOS-UUID; Name; Gruppe; Format), gefunden: ${f.length}`; return; }
    const [n, u, name, group, fmtTxt] = f;
    r.nmos = u || undefined;
    if (n) { if (!/^\d+$/.test(n)) { r.error = `Nummer „${n}“ ist keine ganze Zahl`; return; } r.num = Number(n); }
    let tr = u ? ord.find((t) => t.nmos.toLowerCase() === u.toLowerCase()) : undefined;
    if (u && !tr) { r.error = `NMOS-UUID ${u} ist keiner Spur zugeordnet`; return; }
    if (!tr) {
      if (r.num === undefined) { r.error = 'Weder Nummer noch NMOS-UUID angegeben'; return; }
      tr = ord[r.num - 1];
      if (!tr) { r.error = `Spurnummer ${r.num} existiert nicht (1–${ord.length})`; return; }
    } else if (r.num !== undefined && ord[r.num - 1]?.id !== tr.id) r.note = `Nummer ${r.num} passt nicht zur UUID, die UUID gilt (Spur ${ord.indexOf(tr) + 1})`;
    if (seen.has(tr.id)) { r.error = `Spur „${tr.name}“ kommt in der Datei mehrfach vor`; return; }
    seen.add(tr.id);
    if (!name) { r.error = 'Name ist leer'; return; }
    let fmt: Format | undefined;
    if (fmtTxt) {
      if (fmtTxt.trim() === '4') { r.error = 'Format „4“ ist nicht eindeutig: meinst du „4.0“ (4.0 Quadro) oder „4.0 Ambisonics“? Bitte den vollen Namen schreiben.'; return; }
      const pf = parseFormat(fmtTxt);
      if (!pf) { r.error = `Format „${fmtTxt}“ unbekannt (erlaubt: ${FORMATS.map((x) => FORMAT_LABEL[x]).join(', ')})`; return; }
      if (pf !== tr.format) {
        if (tr.conn) { r.error = `Format von „${tr.name}“ folgt der Verbindung (verbunden mit ${tr.conn.name}, ${tr.conn.ch} ch): nur bei nicht verbundenen Eingängen änderbar`; return; }
        if (!trackEmpty(s, tr.id)) { r.error = `Format von „${tr.name}“ nicht änderbar: die Spur ist nicht leer (nur leere Spuren; auch Takes in der Library mit Kanaldaten dieser Spur zählen)`; return; }
        if (s.recording?.trackIds.includes(tr.id)) { r.error = `Format von „${tr.name}“ nicht änderbar: die Spur nimmt gerade auf`; return; }
        fmt = pf;
      }
    }
    r.format = fmt; r.fromFormat = tr.format;
    r.trackId = tr.id; r.from = { name: tr.name, group: gname.get(tr.groupId) ?? '' };
    r.name = name; r.group = group || r.from.group;
    r.newGroup = !s.groups.some((g) => g.name.toLowerCase() === r.group!.toLowerCase());
    r.changed = r.name !== r.from.name || r.group.toLowerCase() !== r.from.group.toLowerCase() || !!fmt;
  });
  return { rows, errors: rows.filter((r) => r.error).length, changes: rows.filter((r) => r.changed && !r.error).length };
}
