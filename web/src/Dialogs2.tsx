import { useEffect, useMemo, useRef, useState } from 'react';
import { useApp } from './ctx';
import { Modal } from './ui';
import { FORMATS, FORMAT_CH, FORMAT_LABEL, MAX_CONN_CH, SENDERS, formatForCh, type Format } from './types';
import { mockUuid, LOCK_MSG, nextInput, sumConn, SWATCHES, dataRate, ringLimitSec } from './store';
import { learning, KEY_ACTIONS, FIXED_KEYS, assignKey, comboLabel, comboOf, exportKeys, importKeys, resetKeys, useKeymap } from './keymap';
import { buildZip, parseZip, projectJson, validateProject, type Validation } from './project';
import { namesCsv, previewCsv } from './csv';
import { fromB64, toB64 } from './zip';
import { fmtDur } from './util';
import { ILock } from './Icons';

const useClose = () => { const { dispatch } = useApp(); return () => dispatch({ type: 'set', patch: { dialog: null } }); };

/** Kopieren mit Rückfall (die Zwischenablage-API kann im eingebetteten Rahmen gesperrt sein) */
async function copyText(text: string, el?: HTMLTextAreaElement | null): Promise<boolean> {
  try { await navigator.clipboard.writeText(text); return true; } catch { /* Rückfall */ }
  try {
    const ta = el ?? Object.assign(document.createElement('textarea'), { value: text });
    if (!el) document.body.appendChild(ta);
    ta.select(); const ok = document.execCommand('copy');
    if (!el) ta.remove();
    return ok;
  } catch { return false; }
}
/** Herunterladen; im Artifact-Rahmen kann das blockiert sein, deshalb gibt es immer auch Kopieren/Einfügen */
function download(name: string, data: BlobPart, type: string): boolean {
  try {
    const url = URL.createObjectURL(new Blob([data], { type }));
    const a = document.createElement('a'); a.href = url; a.download = name; document.body.appendChild(a); a.click(); a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 2000); return true;
  } catch { return false; }
}
const stamp = () => new Date().toISOString().slice(0, 16).replace(/[-:T]/g, '');

function Msg({ ok, children }: { ok?: boolean; children: React.ReactNode }) { return <div className={`msg ${ok === false ? 'bad' : ok ? 'good' : ''}`} role="status">{children}</div>; }

// ------------------------------------------------------------------ Tastaturkürzel
export function ShortcutDialog() {
  const { state: s } = useApp();
  const close = useClose();
  const km = useKeymap();
  const locked = s.mode === 'show';
  const [learn, setLearn] = useState<string | null>(null);
  const [msg, setMsg] = useState<{ ok: boolean; t: string } | null>(null);
  const [imp, setImp] = useState('');
  const out = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    learning.on = !!learn;
    if (!learn) return;
    const h = (e: KeyboardEvent) => {
      e.preventDefault(); e.stopPropagation(); e.stopImmediatePropagation();
      if (e.key === 'Escape') { setLearn(null); setMsg(null); return; }
      const c = comboOf(e); if (!c) return;
      const r = assignKey(learn, c);
      setMsg({ ok: r.ok, t: r.msg });
      if (r.ok) setLearn(null);
    };
    window.addEventListener('keydown', h, true);
    return () => { window.removeEventListener('keydown', h, true); learning.on = false; };
  }, [learn]);
  const doImport = (text: string) => { const r = importKeys(text); setMsg({ ok: r.ok, t: r.msg }); };
  return (
    <Modal title="Tastaturkürzel" width={760} onClose={close}>
      {locked && <div className="note lockednote"><ILock size={12} /> {LOCK_MSG}: die Tabelle ist gesperrt (ansehen ist möglich).</div>}
      <p className="mtext">Klicken Sie bei einer Aktion auf <b>Ändern</b> (Lernmodus) und drücken Sie die neue Taste oder Kombination. Ein USB-Shuttle, der Tasten sendet, lässt sich so ebenfalls zuordnen. Die Belegung wird in diesem Browser gespeichert.</p>
      <div className="kgrid">
        <table className="exp-table ktable" data-keys-table><tbody>
          {KEY_ACTIONS.map((a) => (
            <tr key={a.id} data-key-row={a.id} className={learn === a.id ? 'learning' : ''}>
              <td>{a.label}</td>
              <td>{learn === a.id ? <em className="pressnow">Taste drücken … (Esc = abbrechen)</em> : <kbd data-key-combo>{comboLabel(km[a.id])}</kbd>}</td>
              <td className="kact">
                <button className="btn sm" data-key-learn={a.id} disabled={locked} title={locked ? LOCK_MSG : 'Lernmodus: neue Taste drücken'} onClick={() => { setMsg(null); setLearn(learn === a.id ? null : a.id); }}>{learn === a.id ? 'läuft …' : 'Ändern'}</button>
              </td>
            </tr>
          ))}
          {FIXED_KEYS.map(([k, v]) => <tr key={k} className="kfixed"><td>{v}</td><td><kbd>{k}</kbd></td><td className="dim kact">fest</td></tr>)}
        </tbody></table>
        <div className="kside">
          <div className="lic-h">Exportieren</div>
          <textarea ref={out} readOnly rows={7} value={exportKeys()} data-keys-export aria-label="Tastaturkürzel als JSON" />
          <div className="row">
            <button className="btn sm" data-keys-copy onClick={async () => setMsg({ ok: await copyText(exportKeys(), out.current), t: 'In die Zwischenablage kopiert' })}>Kopieren</button>
            <button className="btn sm" onClick={() => setMsg({ ok: download(`arec-tastaturkuerzel.json`, exportKeys(), 'application/json'), t: 'Datei wird geladen (falls der Browser Downloads hier erlaubt, sonst Kopieren verwenden)' })}>Als Datei laden</button>
          </div>
          <div className="lic-h">Importieren</div>
          <textarea rows={4} value={imp} placeholder="JSON hier einfügen …" data-keys-import aria-label="Tastaturkürzel einfügen" onChange={(e) => setImp(e.target.value)} />
          <div className="row">
            <button className="btn sm" data-keys-apply disabled={locked || !imp.trim()} onClick={() => doImport(imp)}>Einfügen und anwenden</button>
            <label className="btn sm filebtn">Datei wählen<input type="file" accept=".json,application/json" data-keys-file disabled={locked} onChange={async (e) => { const f = e.target.files?.[0]; if (f) doImport(await f.text()); e.target.value = ''; }} /></label>
          </div>
        </div>
      </div>
      {msg && <Msg ok={msg.ok}>{msg.t}</Msg>}
      <div className="modal-actions"><button className="btn" disabled={locked} onClick={() => { resetKeys(); setMsg({ ok: true, t: 'Standardbelegung wiederhergestellt' }); }}>Standard wiederherstellen</button><span className="grow" /><button className="btn primary" onClick={close}>Schließen</button></div>
    </Modal>
  );
}

// ------------------------------------------------------------------ Projekt
export function ProjectDialog() {
  const { state: s, dispatch } = useApp();
  const close = useClose();
  const json = useMemo(() => projectJson(s), [s.groups, s.tracks, s.takes, s.clips, s.markers, s.settings]);
  const [text, setText] = useState('');
  const [val, setVal] = useState<(Validation & { src: string }) | null>(null);
  const [msg, setMsg] = useState<{ ok: boolean; t: string } | null>(null);
  const out = useRef<HTMLTextAreaElement>(null);
  const check = (t: string) => {
    const tt = t.trim();
    if (!tt) { setVal(null); return; }
    if (tt.startsWith('{')) setVal({ ...validateProject(tt), src: 'JSON' });
    else { try { setVal({ ...parseZip(fromB64(tt)), src: 'ZIP (Text)' }); } catch { setVal({ ok: false, errors: ['Weder JSON noch ZIP als Base64-Text erkannt'], warnings: [], src: '?' }); } }
  };
  const readFile = async (f: File) => {
    if (/\.zip$/i.test(f.name) || f.type.includes('zip')) setVal({ ...parseZip(new Uint8Array(await f.arrayBuffer())), src: `ZIP ${f.name}` });
    else { const t = await f.text(); setText(t); setVal({ ...validateProject(t), src: f.name }); }
  };
  return (
    <Modal title="Projekt exportieren / importieren" width={820} onClose={close}>
      <div className="exp-grid">
        <fieldset><legend>Export (JSON: lesbar, mit Version)</legend>
          <textarea ref={out} readOnly rows={9} value={json} data-project-json aria-label="Projekt als JSON" />
          <div className="row wrap">
            <button className="btn sm" data-project-copy onClick={async () => setMsg({ ok: await copyText(json, out.current), t: 'JSON kopiert' })}>JSON kopieren</button>
            <button className="btn sm" data-project-download onClick={() => setMsg({ ok: download(`arec-projekt-${stamp()}.json`, json, 'application/json'), t: 'JSON-Datei wird geladen (Downloads können im Rahmen gesperrt sein, dann Kopieren verwenden)' })}>JSON laden</button>
            <button className="btn sm" data-project-zip onClick={() => setMsg({ ok: download(`arec-projekt-${stamp()}.zip`, buildZip(s) as unknown as BlobPart, 'application/zip'), t: 'ZIP wird geladen: project.json plus audio/ mit stummen Platzhalter-WAVs (der Prototyp hat kein echtes Audio)' })}>ZIP laden</button>
            <button className="btn sm" data-project-zip-copy onClick={async () => setMsg({ ok: await copyText(toB64(buildZip(s))), t: 'ZIP als Base64-Text kopiert (zum Einfügen unten)' })}>ZIP als Text kopieren</button>
          </div>
          <div className="dim small">Das ZIP enthält <code>project.json</code> und <code>audio/</code> mit einer stummen Platzhalter-WAV je Spur (Kanalzahl wie das Format, Endung <code>_PLATZHALTER.wav</code>).</div>
        </fieldset>
        <fieldset><legend>Import (JSON oder ZIP)</legend>
          <textarea rows={9} value={text} data-project-import placeholder="JSON oder ZIP (Base64-Text) hier einfügen …" aria-label="Projekt einfügen" onChange={(e) => { setText(e.target.value); check(e.target.value); }} />
          <div className="row wrap">
            <label className="btn sm filebtn">Datei wählen (.json / .zip)<input type="file" accept=".json,.zip,application/json,application/zip" data-project-file onChange={async (e) => { const f = e.target.files?.[0]; if (f) await readFile(f); e.target.value = ''; }} /></label>
            <button className="btn sm" onClick={() => check(text)}>Prüfen</button>
          </div>
          {val && (
            <div className={`valbox ${val.ok ? 'good' : 'bad'}`} data-validation>
              <b>{val.ok ? `Gültig (${val.src}): ${val.data?.tracks.length} Spuren, ${val.data?.clips.length} Clips, ${val.data?.takes.length} Takes` : `Nicht importierbar (${val.src}):`}</b>
              {val.errors.slice(0, 12).map((e, i) => <div key={i} className="err">• {e}</div>)}
              {val.errors.length > 12 && <div className="err">… und {val.errors.length - 12} weitere</div>}
              {val.warnings.slice(0, 6).map((e, i) => <div key={i} className="wrn">• {e}</div>)}
            </div>
          )}
        </fieldset>
      </div>
      <div className="note">Der Import ersetzt Gruppen, Spuren, Clips, Takes und Marker des Projekts und setzt den Undo-Verlauf zurück. Beides geht nur im Edit-Mode.</div>
      {msg && <Msg ok={msg.ok}>{msg.t}</Msg>}
      <div className="modal-actions"><span className="grow" /><button className="btn" onClick={close}>Schließen</button>
        <button className="btn primary" data-project-apply disabled={!val?.ok || s.mode === 'show'} onClick={() => { if (val?.data) { dispatch({ type: 'project_load', data: val.data as never }); close(); } }}>Importieren</button></div>
    </Modal>
  );
}

// ------------------------------------------------------------------ Namen per CSV
export function CsvDialog() {
  const { state: s, dispatch } = useApp();
  const close = useClose();
  const csv = useMemo(() => namesCsv(s), [s.tracks, s.groups]);
  const [text, setText] = useState('');
  const out = useRef<HTMLTextAreaElement>(null);
  const [msg, setMsg] = useState<{ ok: boolean; t: string } | null>(null);
  const prev = useMemo(() => (text.trim() ? previewCsv(s, text) : null), [text, s.tracks, s.groups]);
  const apply = () => {
    if (!prev) return;
    dispatch({ type: 'csv_apply', rows: prev.rows.filter((r) => r.changed && !r.error && r.trackId).map((r) => ({ trackId: r.trackId!, name: r.name, group: r.group, format: r.format })) });
    close();
  };
  return (
    <Modal title="Namen per CSV" width={860} onClose={close}>
      <div className="exp-grid csvgrid">
        <fieldset><legend>Export</legend>
          <textarea ref={out} readOnly rows={8} value={csv} data-csv-export aria-label="Namen als CSV" />
          <div className="row wrap">
            <button className="btn sm" data-csv-copy onClick={async () => setMsg({ ok: await copyText(csv, out.current), t: 'CSV kopiert' })}>Kopieren</button>
            <button className="btn sm" onClick={() => setMsg({ ok: download(`arec-spurnamen-${stamp()}.csv`, '\ufeff' + csv, 'text/csv'), t: 'CSV-Datei wird geladen (sonst Kopieren verwenden)' })}>Als Datei laden</button>
          </div>
          <div className="dim small">Spalten: Nummer; NMOS-UUID (optional); Name; Gruppe; Format (Mono, Stereo, 3.0, 4.0 Quadro, 4.0 Ambisonics, 5.1, 7.1, 5.1.4, 7.1.4). Das Format gilt nur bei nicht verbundenen Eingängen (bei verbundenen folgt es der Verbindung: Zeilenfehler) und lässt sich nur bei leeren Spuren ändern, sonst gibt es einen Zeilenfehler (der Rest wird angewendet); im Show-Mode gesperrt. Die Zuordnung beim Import läuft über die UUID, sonst über die Nummer.</div>
        </fieldset>
        <fieldset><legend>Import</legend>
          <textarea rows={8} value={text} data-csv-import placeholder="CSV hier einfügen …" aria-label="CSV einfügen" onChange={(e) => setText(e.target.value)} />
          <div className="row wrap">
            <label className="btn sm filebtn">Datei wählen (.csv)<input type="file" accept=".csv,text/csv,text/plain" data-csv-file onChange={async (e) => { const f = e.target.files?.[0]; if (f) setText((await f.text()).replace(/^\ufeff/, '')); e.target.value = ''; }} /></label>
          </div>
        </fieldset>
      </div>
      {prev && (
        <div className="csvprev" data-csv-preview>
          <div className="prevhead"><b>Vorschau:</b> {prev.changes} Änderung(en), {prev.errors} Fehler, {prev.rows.length - prev.changes - prev.errors} unverändert</div>
          <table className="exp-table"><tbody>
            {prev.rows.map((r) => (
              <tr key={r.line} className={r.error ? 'rowerr' : r.changed ? 'rowchg' : 'rowsame'} data-csv-row={r.line}>
                <td className="dim">Zeile {r.line}</td>
                <td>{r.error ? <span className="err">Fehler: {r.error}</span> : (<>
                  <b>{(r.num ?? '') || (r.trackId ? '' : '')}</b> {r.from!.name !== r.name ? <>{r.from!.name} &rarr; <b>{r.name}</b></> : r.name}
                  {r.from!.group.toLowerCase() !== r.group!.toLowerCase() && <> · Gruppe {r.from!.group} &rarr; <b>{r.group}</b>{r.newGroup ? ' (neu)' : ''}</>}
                  {r.format && <> · Format {FORMAT_LABEL[r.fromFormat!]} &rarr; <b>{FORMAT_LABEL[r.format]}</b></>}
                  {!r.changed && <span className="dim"> · keine Änderung</span>}
                  {r.note && <span className="wrn"> · {r.note}</span>}
                </>)}</td>
              </tr>
            ))}
          </tbody></table>
        </div>
      )}
      {msg && <Msg ok={msg.ok}>{msg.t}</Msg>}
      <div className="modal-actions"><span className="grow" /><button className="btn" onClick={close}>Schließen</button>
        <button className="btn primary" data-csv-apply disabled={!prev || prev.changes === 0 || s.mode === 'show'} onClick={apply}>{prev ? `${prev.changes} Änderung(en) übernehmen` : 'Übernehmen'}</button></div>
    </Modal>
  );
}

// ------------------------------------------------------------------ Ringaufnahme
export function RingDialog() {
  const { state: s, dispatch } = useApp();
  const close = useClose();
  const recording = !!s.recording;
  const locked = s.mode === 'show' || recording;
  const r = s.settings.ring;
  const rate = dataRate(s);
  const armedCh = s.tracks.filter((t) => t.armed).reduce((a, t) => a + FORMAT_CH[t.format].length, 0);
  const sec = ringLimitSec(s, rate);
  const gbForTime = (r.minutes * 60 * rate) / 1e9;
  const set = (patch: Partial<typeof r>) => dispatch({ type: 'set_ring', patch });
  const h = Math.floor(r.minutes / 60), m = r.minutes % 60;
  const timeLabel = fmtDur(r.minutes * 60);
  return (
    <Modal title="Ringaufnahme" width={620} onClose={close}>
      {s.mode === 'show' && <div className="note lockednote"><ILock size={12} /> {LOCK_MSG}: die Ringaufnahme lässt sich nur im Edit-Mode ändern.</div>}
      {recording && <div className="note lockednote" data-ring-recnote><ILock size={12} /> Während der Aufnahme nur Anzeige: Ringaufnahme und Limit lassen sich erst nach dem Stop ändern.</div>}
      <label className="switch bigsw"><input type="checkbox" data-ring-on checked={r.on} disabled={locked} onChange={(e) => set({ on: e.target.checked })} /><span className="sw-track"><span className="sw-knob" /></span> Ringaufnahme einschalten <span className="dim">(aus = Aufnahme läuft, bis der Speicher voll ist)</span></label>
      <fieldset className="ringset" disabled={locked}><legend>Limit der Aufnahme</legend>
        <div className="ringrow" data-ring-row="time">
          <input type="radio" name="ringby" data-ring-by="time" id="rb-time" checked={r.by === 'time'} onChange={() => set({ by: 'time' })} />
          <label htmlFor="rb-time">Nach Zeit</label>
          <span className="nu"><input type="number" min={0} className="num" data-ring-h value={h} disabled={r.by !== 'time'} onChange={(e) => set({ minutes: Math.max(1, Math.round(Number(e.target.value) * 60 + m)) })} /><span className="unit">h</span></span>
          <span className="nu"><input type="number" min={0} max={59} className="num" data-ring-m value={m} disabled={r.by !== 'time'} onChange={(e) => set({ minutes: Math.max(1, Math.round(h * 60 + Number(e.target.value))) })} /><span className="unit">min</span></span>
          <span className="equiv" data-ring-equiv="time">{rate > 0 ? `≈ ${gbForTime >= 10 ? Math.round(gbForTime) : gbForTime.toFixed(1)} GB` : ''}</span>
        </div>
        <div className="ringrow" data-ring-row="size">
          <input type="radio" name="ringby" data-ring-by="size" id="rb-size" checked={r.by === 'size'} onChange={() => set({ by: 'size' })} />
          <label htmlFor="rb-size">Nach Speicherplatz</label>
          <span className="nu"><input type="number" min={1} className="num wide" data-ring-gb value={r.gb} disabled={r.by !== 'size'} onChange={(e) => set({ gb: Math.max(1, Number(e.target.value)) })} /><span className="unit">GB</span></span>
          <span className="equiv" data-ring-equiv="size">{rate > 0 ? `≈ ${fmtDur(r.by === 'size' ? sec : (r.gb * 1e9) / rate)}` : ''}</span>
        </div>
        <div className="ringcalc" data-ring-calc>
          {rate <= 0 ? 'Keine Spur scharf: Umrechnung nicht möglich.' : r.by === 'time'
            ? <><b>{timeLabel}</b> entsprechen ca. <b>{gbForTime >= 10 ? Math.round(gbForTime) : gbForTime.toFixed(1)} GB</b></>
            : <><b>{r.gb} GB</b> entsprechen ca. <b>{fmtDur(sec)}</b></>}
          <span className="dim"> – berechnet aus {armedCh} scharfen Kanälen, 48 kHz, {s.settings.bitDepth === 32 ? '32 bit float' : '24 bit'} ({(rate / 1e6).toFixed(2)} MB/s)</span>
        </div>
        <label className="radio">Bittiefe
          <select data-bitdepth disabled={locked} value={s.settings.bitDepth} onChange={(e) => dispatch({ type: 'set_settings', patch: { bitDepth: Number(e.target.value) as 24 | 32 } })}><option value={24}>24 bit</option><option value={32}>32 bit float</option></select>
        </label>
      </fieldset>
      <label className="switch bigsw"><input type="checkbox" data-ring-protect checked={r.protect} disabled={locked} onChange={(e) => set({ protect: e.target.checked })} /><span className="sw-track"><span className="sw-knob" /></span> Gute Takes schützen <span className="dim">(als schlecht markierte Takes werden zuerst überschrieben)</span></label>
      <label className="radio freerow">Freier Speicher (Mock)
        <input type="number" min={1} className="num wide" data-freegb disabled={locked} value={s.settings.freeGB} onChange={(e) => dispatch({ type: 'set_settings', patch: { freeGB: Math.max(1, Number(e.target.value)) } })} /> GB <span className="dim">&ndash; Grundlage für „noch ca. …“ in der Statusleiste</span>
      </label>
      <div className="note">Das Limit gilt für die ganze Aufnahme. Geschrieben wird in Segmenten von etwa 10 Minuten (bei kleinen Limits kürzer), gelöscht wird immer das älteste ganze Segment. Während der Ringaufnahme zeigt die Oberfläche, wie viel Zeit im Fenster liegt. Alles simuliert.</div>
      <div className="modal-actions"><span className="grow" /><button className="btn primary" onClick={close}>Schließen</button></div>
    </Modal>
  );
}

// ------------------------------------------------------------------ Erstellen
export function CreateGroupDialog() {
  const { state: s, dispatch } = useApp();
  const close = useClose();
  const [name, setName] = useState('Neue Gruppe');
  const [color, setColor] = useState(SWATCHES[s.groups.length % SWATCHES.length]);
  const ok = () => { dispatch({ type: 'create_group', name, color }); close(); };
  return (
    <Modal title="Gruppe erstellen" width={420} onClose={close}>
      <label className="field">Name<input autoFocus data-create-name value={name} onFocus={(e) => e.currentTarget.select()} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => { e.stopPropagation(); if (e.key === 'Enter') ok(); if (e.key === 'Escape') close(); }} /></label>
      <div className="swrow big"><span>Farbe</span>{SWATCHES.map((c) => <button key={c} className={`sw ${color === c ? 'on' : ''}`} style={{ background: c }} onClick={() => setColor(c)} title={c} />)}</div>
      <div className="modal-actions"><span className="grow" /><button className="btn" onClick={close}>Abbrechen</button><button className="btn primary" data-create-ok onClick={ok}>Erstellen</button></div>
    </Modal>
  );
}
export function CreateTrackDialog() {
  const { state: s, dispatch } = useApp();
  const close = useClose();
  const [name, setName] = useState(`Spur ${s.tracks.length + 1}`);
  const [format, setFormat] = useState<Format>('mono');
  const [groupId, setGroupId] = useState(s.groups[0]?.id ?? '');
  const input = nextInput(s);
  const flow = { uuid: mockUuid('flow' + input) };
  const [sid, setSid] = useState('');
  const sender = SENDERS.find((x) => x.id === sid) ?? null;
  const used = sumConn(s);
  const ok = () => { if (!groupId) return; if (sender && used + sender.ch > MAX_CONN_CH) return; dispatch({ type: 'create_track', name, format, groupId, input, sender }); close(); };
  return (
    <Modal title="Spur erstellen" width={460} onClose={close}>
      <div className="formgrid">
        <label className="field">Name<input autoFocus data-create-name value={name} onFocus={(e) => e.currentTarget.select()} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => { e.stopPropagation(); if (e.key === 'Enter') ok(); if (e.key === 'Escape') close(); }} /></label>
        <label className="field">Format
          <select data-create-format value={sender ? formatForCh(sender.ch) : format} disabled={!!sender} onChange={(e) => setFormat(e.target.value as Format)}>{FORMATS.map((f) => <option key={f} value={f}>{FORMAT_LABEL[f]} ({FORMAT_CH[f].join(' ')})</option>)}{sender && !FORMATS.includes(formatForCh(sender.ch) as never) && <option value={formatForCh(sender.ch)}>{FORMAT_LABEL[formatForCh(sender.ch)]}</option>}</select>
        </label>
        <label className="field">Gruppe
          <select data-create-group value={groupId} onChange={(e) => setGroupId(e.target.value)}>{s.groups.map((g) => <option key={g.id} value={g.id}>{g.name}</option>)}</select>
        </label>
        <label className="field">Verbunden mit (NMOS-Sender, simuliert)
          <select data-create-sender value={sid} onChange={(e) => setSid(e.target.value)}>
            <option value="">nichts verbunden</option>
            {SENDERS.map((x) => <option key={x.id} value={x.id} disabled={used + x.ch > MAX_CONN_CH}>{`${x.name} · ${x.ch} ch${used + x.ch > MAX_CONN_CH ? ' (zu viele Kanäle)' : ''}`}</option>)}
          </select>
        </label>
        <div className="dim small" data-create-input>{`Eingang: ${input} (neuer Empfänger) · Flow-ID ${flow.uuid}`}</div>
        {sender && <div className="dim small">{`Format folgt der Verbindung: ${FORMAT_LABEL[formatForCh(sender.ch)]}`}</div>}
      </div>
      <div className="modal-actions"><span className="grow" /><button className="btn" onClick={close}>Abbrechen</button><button className="btn primary" data-create-ok onClick={ok}>Erstellen</button></div>
    </Modal>
  );
}
