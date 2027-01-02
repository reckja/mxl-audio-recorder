import { useEffect, useState } from 'react';
import { useApp } from './ctx';
import { Modal, Btn } from './ui';
import { t } from './i18n';
import { api, downloadExport, type BeExport, type BeProject } from './backend/api';
import { getToken } from './backend/auth';
import { liveCmd, useLive } from './backend/live';
import { errMsg } from './backend/messages';
import { getOrigin } from './backend/project';

const SR = 48000;
const ERR_TXT: Record<string, string> = {
  source_missing: 'Ein Take fehlt in der Bibliothek, ist nicht fertig oder seine Datei fehlt',
  io_error: 'Schreibfehler (voller Datenträger?)',
  interrupted: 'Durch einen Neustart des Backends unterbrochen',
};
const STATE_TXT: Record<string, string> = { queued: 'wartet', running: 'läuft', done: 'fertig', failed: 'fehlgeschlagen', cancelled: 'abgebrochen' };
const mb = (b: number) => (b >= 1e9 ? `${(b / 1e9).toFixed(1)} GB` : `${Math.max(0.1, b / 1e6).toFixed(1)} MB`);
const hms = (unix: number) => new Date(unix * 1000).toLocaleTimeString('de-CH', { hour: '2-digit', minute: '2-digit', second: '2-digit' });

function JobRow({ j }: { j: BeExport }) {
  const { dispatch } = useApp();
  const pct = j.state === 'done' ? 100 : Math.round(Math.min(1, Math.max(0, j.progress.fraction)) * 100);
  const active = j.state === 'queued' || j.state === 'running';
  const blob = async () => {
    try { const { blob: b, name } = await downloadExport(j.id); const u = URL.createObjectURL(b); const a = document.createElement('a'); a.href = u; a.download = name; document.body.appendChild(a); a.click(); a.remove(); setTimeout(() => URL.revokeObjectURL(u), 10000); }
    catch (e) { dispatch({ type: 'toast', msg: errMsg(e) }); }
  };
  return (
    <div className={`expjob ${j.state}`} data-export-job={j.id} data-export-state={j.state}>
      <div className="expjob-head">
        <b>{hms(j.createdUnix)}</b> <span className="dim">{t(STATE_TXT[j.state] ?? j.state)}</span>
        {j.throttled && <em className="preview" data-export-throttled>{t('gedrosselt (Aufnahme hat Vorrang)')}</em>}
        <span className="grow" />
        {active && <button className="mini txt" data-export-cancel onClick={() => void liveCmd.cancelExport(j.id)}>{t('Abbrechen')}</button>}
        {j.state === 'done' && <a className="mini txt" data-export-download href={`/api/v1/exports/${j.id}/download`} download="" onClick={(e) => { if (getToken()) { e.preventDefault(); void blob(); } }}>{t('Herunterladen (ZIP)')}</a>}
        {!active && <button className="mini txt danger-t" data-export-delete title={t('Job und Dateien löschen')} onClick={() => void liveCmd.deleteExport(j.id)}>&times;</button>}
      </div>
      {(active || j.state === 'done') && <div className="progress"><div style={{ width: `${pct}%` }} /><span data-export-progress>{pct} %</span></div>}
      {j.state === 'failed' && j.error && <div className="note warnnote" data-export-error>{t(ERR_TXT[j.error.code] ?? `Fehler: ${j.error.code}`)}</div>}
      {j.files.length > 0 && <div className="dim small">{j.files.slice(0, 6).map((f) => <div key={f.name} data-export-file={f.name}>{f.name} · {f.channels} ch · {f.bitDepth === 32 ? '32 bit float' : `${f.bitDepth} bit`} · {mb(f.bytes)}{f.rf64 ? ' · RF64' : ''}</div>)}{j.files.length > 6 && <div>&hellip; {j.files.length - 6} {t('weitere')}</div>}</div>}
      {j.skipped.length > 0 && <div className="dim small" data-export-skipped>{t('Übersprungen')}: {j.skipped.map((x) => `${x.track} (${x.reason === 'muted' ? t('stumm') : t('nicht solo')})`).join(', ')}</div>}
    </div>
  );
}

/** Export im Live-Modus (SPECIFICATION.md 9.3, 9.4, 13.2): Jobs des Backends anlegen, verfolgen, abbrechen, herunterladen */
export function LiveExportDialog() {
  const { state: s, dispatch } = useApp();
  const l = useLive();
  const close = () => dispatch({ type: 'set', patch: { dialog: null } });
  const [proj, setProj] = useState<BeProject | null>(null);
  useEffect(() => { let off = false; api.project().then((p) => { if (!off) setProj(p); }).catch((e) => { if (!off) dispatch({ type: 'toast', msg: errMsg(e) }); }); return () => { off = true; }; }, []);
  const ms = [...(proj?.markers ?? [])].sort((a, b) => a.t - b.t);
  const groups = proj?.groups ?? [];
  const [scope, setScope] = useState<'all' | 'tracks' | 'group'>('all');
  const [checked, setChecked] = useState<string[]>(s.selTracks);
  const [groupId, setGroupId] = useState('');
  const [range, setRange] = useState<'all' | 'markers' | 'free' | 'sections' | 'sel'>('all');
  const [mA, setMA] = useState(''); const [mB, setMB] = useState('');
  const [freeA, setFreeA] = useState(0); const [freeB, setFreeB] = useState(60);
  const [secs, setSecs] = useState<string[] | null>(null);
  const [bits, setBits] = useState<16 | 24 | 32>(24);
  const [dither, setDither] = useState<'tpdf' | 'none'>('tpdf');
  const [split, setSplit] = useState<'track' | 'channel'>('track');
  const [cue, setCue] = useState(false); const [bad, setBad] = useState(false); const [ms6, setMs6] = useState(true); const [running, setRunning] = useState(true);
  const show = s.mode === 'show'; const rec = !!s.recording;
  const a0 = mA || ms[0]?.id || ''; const b0 = mB || ms[1]?.id || '';
  const secIds = secs ?? ms.slice(0, -1).map((m) => m.id);
  const gid = groupId || groups[0]?.id || '';
  const origin = getOrigin(); // Anfang des Projekts (wie die Zeitachse der Timeline): der freie Bereich und die Auswahl zählen ab hier
  const tsel = s.selection;
  const noTracks = scope === 'tracks' && checked.length === 0;
  const noRange = (range === 'markers' && (!a0 || !b0 || a0 === b0)) || (range === 'sections' && secIds.length === 0) || (range === 'free' && !(freeB > freeA)) || (range === 'sel' && !tsel);
  const go = () => {
    const body: Record<string, unknown> = {};
    if (scope === 'tracks') body.tracks = checked; else if (scope === 'group') body.groupId = gid;
    body.range = range === 'all' ? { kind: 'all' } : range === 'free' ? { kind: 'free', a: origin + Math.round(freeA * SR), b: origin + Math.round(freeB * SR) }
      : range === 'sel' && tsel ? { kind: 'selection', a: origin + Math.round(tsel.a * SR), b: origin + Math.round(tsel.b * SR) } : range === 'markers' ? { kind: 'markers', from: a0, to: b0 } : { kind: 'sections', markers: secIds };
    Object.assign(body, { bitDepth: bits, dither, split, container: 'auto', markers: cue ? 'cue' : 'none', includeBad: bad, applyMuteSolo: ms6 });
    if (rec && !running) body.includeRunning = false;
    void liveCmd.createExport(body);
  };
  const jobs = [...l.exports].sort((a, b) => b.createdUnix - a.createdUnix);
  const sel = (id: string, v: string, set: (x: string) => void) => <select data-export-marker={id} value={v} onChange={(e) => { set(e.target.value); setRange('markers'); }}>{ms.map((m) => <option key={m.id} value={m.id}>{m.name} ({((m.t - origin) / SR).toFixed(1)} s)</option>)}</select>;
  return (
    <Modal title="Exportieren" width={760} onClose={close}>
      <div data-live-export>
        {show && <div className="note lockednote" data-export-show-note>{t('Show-Mode: neue Exporte sind gesperrt. Fortschritt, Abbrechen, Herunterladen und Löschen gehen weiter.')}</div>}
        {rec && <div className="note" data-export-rec>{t('Läuft während der Aufnahme: fertige Takes und der laufende Take bis jetzt (nur das bereits Gespeicherte). Gedrosselt, niedrige Priorität, pausiert bei vollem Schreibpuffer; die Aufnahme hat Vorrang.')}
          <label className="check"><input type="checkbox" data-export-running checked={running} onChange={(e) => setRunning(e.target.checked)} /> {t('laufenden Take einschließen')}</label></div>}
        <div className="exp-grid">
          <fieldset disabled={show}><legend>Umfang</legend>
            <label className="radio"><input type="radio" data-export-scope="all" checked={scope === 'all'} onChange={() => setScope('all')} /> Ganze Session ({s.tracks.length} Spuren)</label>
            <label className="radio"><input type="radio" data-export-scope="tracks" checked={scope === 'tracks'} onChange={() => setScope('tracks')} /> Ausgewählte Spuren</label>
            <label className="radio"><input type="radio" data-export-scope="group" disabled={groups.length === 0} checked={scope === 'group'} onChange={() => setScope('group')} /> Gruppe
              <select data-export-group value={gid} onChange={(e) => { setGroupId(e.target.value); setScope('group'); }}>{groups.map((g) => <option key={g.id} value={g.id}>{g.name}</option>)}</select>
            </label>
            <div className="chk-list" style={{ opacity: scope === 'tracks' ? 1 : 0.45 }}>
              {s.tracks.map((tr) => <label key={tr.id} className="check"><input type="checkbox" data-export-track={tr.id} disabled={scope !== 'tracks'} checked={checked.includes(tr.id)} onChange={() => setChecked((c) => (c.includes(tr.id) ? c.filter((x) => x !== tr.id) : [...c, tr.id]))} /> {tr.name}</label>)}
            </div>
          </fieldset>
          <fieldset disabled={show}><legend>Zeitbereich</legend>
            <label className="radio"><input type="radio" data-export-range="all" checked={range === 'all'} onChange={() => setRange('all')} /> Gesamter Zeitbereich{rec ? ' (bis jetzt)' : ''}</label>
            <div className="mkrange"><label className="radio"><input type="radio" data-export-range="markers" disabled={ms.length < 2} checked={range === 'markers'} onChange={() => setRange('markers')} /> Von Marker bis Marker</label>
              <div className="mkpair">{sel('a', a0, setMA)}<span>bis</span>{sel('b', b0, setMB)}</div></div>
            <label className="radio"><input type="radio" data-export-range="free" checked={range === 'free'} onChange={() => setRange('free')} /> Freier Zeitbereich
              <input type="number" className="num" data-export-free-a value={freeA} min={0} onChange={(e) => { setFreeA(Number(e.target.value)); setRange('free'); }} /> bis <input type="number" className="num" data-export-free-b value={freeB} min={0} onChange={(e) => { setFreeB(Number(e.target.value)); setRange('free'); }} /> s</label>
            <label className={`radio ${tsel ? '' : 'soon'}`} title={tsel ? undefined : t('Erst einen Zeitbereich im Lineal markieren')}><input type="radio" data-export-range="sel" disabled={!tsel} checked={range === 'sel' && !!tsel} onChange={() => setRange('sel')} /> {t('Markierter Bereich')}{tsel ? ` (${tsel.a.toFixed(2)} bis ${tsel.b.toFixed(2)} s)` : ''}</label>
            <label className="radio"><input type="radio" data-export-range="sections" disabled={ms.length < 2} checked={range === 'sections'} onChange={() => setRange('sections')} /> Mehrere Abschnitte zwischen Markern</label>
            {range === 'sections' && <div className="chk-list" data-export-sections>{ms.slice(0, -1).map((m, i) => <label key={m.id} className="check"><input type="checkbox" checked={secIds.includes(m.id)} onChange={() => setSecs(secIds.includes(m.id) ? secIds.filter((x) => x !== m.id) : [...secIds, m.id])} /> {m.name} &rarr; {ms[i + 1].name}</label>)}</div>}
          </fieldset>
        </div>
        <fieldset className="expopts" disabled={show}><legend>{t('Format')}</legend>
          <label className="radio">{t('Bit-Tiefe')} <select data-export-bits value={bits} onChange={(e) => setBits(Number(e.target.value) as 16 | 24 | 32)}><option value={16}>16 bit</option><option value={24}>24 bit</option><option value={32}>32 bit float</option></select></label>
          <label className="radio">Dither <select data-export-dither value={dither} disabled={bits === 32} onChange={(e) => setDither(e.target.value as 'tpdf' | 'none')}><option value="tpdf">TPDF</option><option value="none">{t('aus')}</option></select></label>
          <label className="radio">{t('Dateien') } <select data-export-split value={split} onChange={(e) => setSplit(e.target.value as 'track' | 'channel')}><option value="track">{t('eine je Spur')}</option><option value="channel">{t('eine je Kanal')}</option></select></label>
          <label className="check"><input type="checkbox" data-export-cue checked={cue} onChange={(e) => setCue(e.target.checked)} /> {t('Marker als cue-Punkte')}</label>
          <label className="check"><input type="checkbox" data-export-bad checked={bad} onChange={(e) => setBad(e.target.checked)} /> {t('schlechte Clips einschließen')}</label>
          <label className="check"><input type="checkbox" data-export-mutesolo checked={ms6} onChange={(e) => setMs6(e.target.checked)} /> {t('Mute und Solo anwenden')}</label>
        </fieldset>
        <div className="note">{t('48 kHz, BWF mit bext und iXML; über 4 GiB automatisch RF64. Der Export ist eine Kopie, das Projekt bleibt unverändert.')}</div>
        {jobs.length > 0 && <div className="expjobs" data-export-jobs>{jobs.map((j) => <JobRow key={j.id} j={j} />)}</div>}
        <div className="modal-actions"><span className="grow" />
          <button className="btn" onClick={close}>{t('Schließen')}</button>
          <Btn className="btn primary" data-export-start locked={show} disabled={noTracks || noRange || !proj} title={noTracks ? t('Keine Spur gewählt') : noRange ? t('Zeitbereich prüfen') : undefined} onClick={go}>{t('Export starten')}</Btn>
        </div>
      </div>
    </Modal>
  );
}
