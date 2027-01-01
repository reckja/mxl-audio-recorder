import { useEffect, useRef, useState } from 'react';
import { useApp } from './ctx';
import { Modal } from './ui';
import { FORMAT_CH, FORMAT_LABEL, type Track } from './types';
import { fmtHMS } from './util';
import { clock } from './clock';
import { liveCmd, useLive } from './backend/live';
export { ListenDialog } from './Listen';
export { CreateGroupDialog, CreateTrackDialog, CsvDialog, ProjectDialog, RingDialog, ShortcutDialog } from './Dialogs2';
import audioUiLicense from '../THIRD_PARTY_LICENSES/audio-ui-LICENSE.txt?raw';
import apacheLicense from '../THIRD_PARTY_LICENSES/ui-sdk-LICENSE-Apache-2.0.txt?raw';

/** Letzte Zahl im Namen hochzählen ("Song 2" -> "Song 3", "Song 2 Intro" -> "Song 3 Intro"), sonst " 2" anhängen; vorhandene Namen werden übersprungen */
export function nextName(prev: string, fallback: string, taken: string[] = []): string {
  if (!prev) return fallback;
  const bump = (name: string): string => {
    const re = /(\d+)(?!.*\d)/; const m = re.exec(name);
    if (!m) return `${name} 2`;
    return name.slice(0, m.index) + String(Number(m[1]) + 1).padStart(m[1].length, '0') + name.slice(m.index + m[1].length);
  };
  let n = bump(prev); let guard = 0;
  while (taken.includes(n) && guard++ < 500) n = bump(n);
  return n;
}

export function TakeDialog() {
  const { state: s, dispatch } = useApp();
  const take = s.takes.find((t) => t.id === s.takeDialog?.takeId);
  const prev = [...s.takes].filter((t) => t.id !== take?.id && t.seq < (take?.seq ?? 1e9)).sort((a, b) => b.seq - a.seq)[0];
  const [text, setText] = useState(() => nextName(prev?.name ?? '', take?.name ?? '', s.takes.filter((x) => x.id !== take?.id).map((x) => x.name)));
  const [note, setNote] = useState('');
  const [confirmDel, setConfirmDel] = useState(false);
  const inp = useRef<HTMLInputElement>(null);
  // Name vorausgefüllt und markiert: Tippen überschreibt
  useEffect(() => { inp.current?.focus(); inp.current?.select(); }, []);
  if (!take) return null;
  const show = s.mode === 'show';
  const res = (choice: 'keep' | 'bad' | 'delete') => dispatch({ type: 'take_resolve', choice, text, note });
  const groups = s.groups.filter((g) => take.groupIds.includes(g.id));
  return (
    <Modal title={`Aufnahme beendet – ${take.name}`} width={520}>
      <div className="take-info">
        <div className="stripes">{groups.map((g) => <i key={g.id} style={{ background: g.color }} title={g.name} />)}</div>
        <div>
          <div><b>{take.dur.toFixed(1)} s</b> ab {fmtHMS(take.start, false)} &middot; {take.trackIds.length} Spuren</div>
          <div className="dim">{groups.map((g) => g.name).join(', ')}</div>
        </div>
      </div>
      <label className="field">Take-Name <span className="dim">(vorausgefüllt mit dem letzten Namen, letzte Zahl hochgezählt)</span>
        <input ref={inp} data-take-name value={text} placeholder="z. B. Song 3" onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => { if (e.key === 'Enter') res('keep'); }} />
      </label>
      <label className="field">Notiz <span className="dim">(optional; wenn ausgefüllt, wird sie als Markertext verwendet, sonst der Take-Name)</span>
        <input data-take-note value={note} placeholder="z. B. Einsatz verpasst, Gitarre verstimmt" onChange={(e) => setNote(e.target.value)}
          onKeyDown={(e) => { if (e.key === 'Enter') res('keep'); }} />
      </label>
      {show && <div className="note">Show-Mode: Take kann nicht gel&ouml;scht werden. Markieren Sie ihn ggf. als schlechten Take.</div>}
      {confirmDel ? (
        <div className="confirmbox">
          <span>Take wirklich unwiderruflich l&ouml;schen?</span>
          <button className="btn danger" onClick={() => res('delete')}>Ja, l&ouml;schen</button>
          <button className="btn" onClick={() => setConfirmDel(false)}>Abbrechen</button>
        </div>
      ) : (
        <div className="modal-actions">
          {!show && <button className="btn danger-o" onClick={() => setConfirmDel(true)}>L&ouml;schen&hellip;</button>}
          <span className="grow" />
          <button className="btn" onClick={() => res('bad')} title="Take bleibt abspielbar, wird grau dargestellt">Schlechter Take</button>
          <button className="btn primary" onClick={() => res('keep')}>Behalten</button>
        </div>
      )}
    </Modal>
  );
}

export function ConfirmDialog() {
  const { state: s, dispatch } = useApp();
  const live = useLive();
  const c = s.confirm; if (!c) return null;
  if (c.kind === 'edit_mode') {
    return (
      <Modal title="Zur&uuml;ck in den Edit-Mode?" width={460} onClose={() => dispatch({ type: 'confirm_close' })}>
        <p className="mtext">Im Edit-Mode werden Format-, Gruppen- und Routing-&Auml;nderungen, Schneiden, Verschieben, L&ouml;schen von Takes und Export wieder freigegeben. Bei laufender Veranstaltung besteht die Gefahr versehentlicher &Auml;nderungen.</p>
        <div className="modal-actions"><span className="grow" />
          <button className="btn" onClick={() => dispatch({ type: 'confirm_close' })}>Im Show-Mode bleiben</button>
          <button className="btn primary" onClick={() => dispatch({ type: 'set_mode', mode: 'edit' })}>Edit-Mode aktivieren</button>
        </div>
      </Modal>
    );
  }
  if (c.kind === 'delete_input') {
    const tr = s.tracks.find((t) => t.id === c.id);
    return (
      <Modal title="Spur l&ouml;schen?" width={440} tone="danger" onClose={() => dispatch({ type: 'confirm_close' })}>
        <p className="mtext" data-confirm="delete-input">Die Spur <b data-notr>{tr?.name ?? c.id}</b> wird entfernt, ebenso ihr NMOS-Receiver (eine bestehende Verbindung wird gel&ouml;st). Bereits aufgenommene Takes bleiben erhalten. Das Backend lehnt das ab, solange die Spur scharf ist, aufnimmt oder der Show-Mode aktiv ist.</p>
        <div className="modal-actions"><span className="grow" />
          <button className="btn" onClick={() => dispatch({ type: 'confirm_close' })}>Abbrechen</button>
          <button className="btn danger" data-confirm-ok onClick={() => { dispatch({ type: 'confirm_close' }); void liveCmd.deleteInput(c.id); }}>L&ouml;schen</button>
        </div>
      </Modal>
    );
  }
  if (c.kind === 'delete_live_take') {
    const lt = live.takes.find((t) => t.id === c.takeId);
    return (
      <Modal title="Take l&ouml;schen?" width={440} tone="danger" onClose={() => dispatch({ type: 'confirm_close' })}>
        <p className="mtext" data-confirm="delete-take"><b data-notr>{lt?.name ?? c.takeId}</b> wird mit allen Audiodateien vom Speicher gel&ouml;scht. Das ist endg&uuml;ltig: kein Papierkorb, kein R&uuml;ckg&auml;ngig.</p>
        <div className="modal-actions"><span className="grow" />
          <button className="btn" onClick={() => dispatch({ type: 'confirm_close' })}>Abbrechen</button>
          <button className="btn danger" data-confirm-ok onClick={() => { dispatch({ type: 'confirm_close' }); void liveCmd.deleteTake(c.takeId); }}>L&ouml;schen</button>
        </div>
      </Modal>
    );
  }
  const take = s.takes.find((t) => t.id === c.takeId);
  return (
    <Modal title="Take l&ouml;schen?" width={440} tone="danger" onClose={() => dispatch({ type: 'confirm_close' })}>
      <p className="mtext">{take?.name} und alle zugeh&ouml;rigen Clips werden aus der Library und der Timeline entfernt. Das ist endg&uuml;ltig: kein Papierkorb, auch R&uuml;ckg&auml;ngig (Strg+Z) holt ihn nicht zur&uuml;ck.</p>
      <div className="modal-actions"><span className="grow" />
        <button className="btn" onClick={() => dispatch({ type: 'confirm_close' })}>Abbrechen</button>
        <button className="btn danger" onClick={() => dispatch({ type: 'delete_take', takeId: c.takeId })}>L&ouml;schen</button>
      </div>
    </Modal>
  );
}

const outFmt = (t: Track) => (t.format === 'mono' ? 'Mono-WAV' : t.format === 'stereo' ? 'Stereo-WAV' : t.format === 'amb1' ? 'Ambisonics-WAV (4 ch, AmbiX W Y Z X, SN3D, Name im iXML)' : `Multichannel-WAV (${FORMAT_CH[t.format].length} ch)`);
const safeName = (n: string) => n.replace(/[^A-Za-z0-9äöüÄÖÜ_.-]+/g, '_');

export function ExportDialog() {
  const { state: s, dispatch } = useApp();
  const rec = s.recording;
  const [scope, setScope] = useState<'all' | 'tracks' | 'group'>('all');
  const [groupId, setGroupId] = useState(s.groups[0]?.id ?? '');
  const [range, setRange] = useState<'all' | 'markers' | 'free' | 'sel' | 'sections'>('all');
  const ms = [...s.markers].sort((a, b) => a.t - b.t);
  const [mA, setMA] = useState(ms[0]?.id ?? ''); const [mB, setMB] = useState(ms[1]?.id ?? '');
  const [freeA, setFreeA] = useState(0); const [freeB, setFreeB] = useState(60);
  const [secs, setSecs] = useState<string[]>(ms.slice(0, -1).map((m) => m.id));
  const [prog, setProg] = useState<number | null>(null);
  const [checked, setChecked] = useState<string[]>(s.selTracks.length ? s.selTracks : []);
  const tracks = scope === 'all' ? s.tracks : scope === 'group' ? s.tracks.filter((t) => t.groupId === groupId) : s.tracks.filter((t) => checked.includes(t.id));
  const nowT = rec ? Math.max(0, clock.t) : Infinity; // laufender Take: nur das bereits Gespeicherte (bis jetzt)
  const endAll = Math.min(nowT, Math.max(0, ...s.clips.map((c) => c.start + c.dur)));
  const startAll = Math.min(...s.clips.map((c) => c.start), 1e9);
  const mk = (id: string) => ms.find((m) => m.id === id);
  // Abschnitte (Start, Ende, Name)
  const sections: { a: number; b: number; name: string }[] = (() => {
    if (range === 'all') return [{ a: startAll, b: endAll, name: 'Session' }];
    if (range === 'sel') return s.selection ? [{ a: s.selection.a, b: s.selection.b, name: 'Bereich' }] : [];
    if (range === 'free') return [{ a: freeA, b: freeB, name: `Zeit_${freeA}-${freeB}s` }];
    if (range === 'markers') { const a = mk(mA), b = mk(mB); return a && b && b.t > a.t ? [{ a: a.t, b: b.t, name: safeName(a.name) }] : []; }
    return ms.slice(0, -1).filter((m) => secs.includes(m.id)).map((m, _i, _arr) => { const nx = ms[ms.findIndex((x) => x.id === m.id) + 1]; return { a: m.t, b: nx.t, name: safeName(m.name) }; });
  })().map((x) => ({ ...x, b: Math.min(x.b, nowT) })).filter((x) => x.b > x.a);
  const dur = sections.reduce((a, x) => a + (x.b - x.a), 0);
  const bytes = tracks.reduce((a, t) => a + FORMAT_CH[t.format].length * 3 * 48000 * Math.max(0, dur), 0);
  const big = tracks.some((t) => FORMAT_CH[t.format].length * 3 * 48000 * dur > 4 * 1024 ** 3);
  const files = sections.flatMap((x) => tracks.map((t) => (sections.length > 1 || range === 'sections' || range === 'markers' ? `${x.name}_${safeName(t.name)}.wav` : `${safeName(t.name)}.wav`)));
  useEffect(() => {
    if (prog === null || prog >= 1) return;
    // während der Aufnahme gedrosselt (niedrige Priorität), die Aufnahme hat Vorrang
    const id = setTimeout(() => setProg((p) => Math.min(1, (p ?? 0) + (rec ? 0.012 : 0.04) + Math.random() * (rec ? 0.01 : 0.05))), rec ? 220 : 90);
    return () => clearTimeout(id);
  }, [prog, rec]);
  const close = () => dispatch({ type: 'set', patch: { dialog: null } });
  const sel = (id: string, v: string, set: (x: string) => void) => <select data-export-marker={id} value={v} onChange={(e) => { set(e.target.value); setRange('markers'); }}>{ms.map((m) => <option key={m.id} value={m.id}>{m.name} ({m.t.toFixed(1)} s)</option>)}</select>;
  return (
    <Modal title="Exportieren" width={720} onClose={close}>
      {rec && <div className="note" data-export-rec>Läuft während der Aufnahme: fertige Takes und der laufende Take bis jetzt (nur das bereits Gespeicherte). Gedrosselt, niedrige Priorität, pausiert bei vollem Schreibpuffer; die Aufnahme hat Vorrang.</div>}
      <div className="exp-grid">
        <fieldset><legend>Umfang</legend>
          <label className="radio"><input type="radio" checked={scope === 'all'} onChange={() => setScope('all')} /> Ganze Session ({s.tracks.length} Spuren)</label>
          <label className="radio"><input type="radio" checked={scope === 'tracks'} onChange={() => setScope('tracks')} /> Ausgew&auml;hlte Spuren</label>
          <label className="radio"><input type="radio" checked={scope === 'group'} onChange={() => setScope('group')} /> Gruppe
            <select value={groupId} onChange={(e) => { setGroupId(e.target.value); setScope('group'); }}>{s.groups.map((g) => <option key={g.id} value={g.id}>{g.name}</option>)}</select>
          </label>
          <div className="chk-list" style={{ opacity: scope === 'tracks' ? 1 : 0.45 }}>
            {s.tracks.map((t) => (
              <label key={t.id} className="check"><input type="checkbox" disabled={scope !== 'tracks'} checked={checked.includes(t.id)} onChange={() => setChecked((c) => (c.includes(t.id) ? c.filter((x) => x !== t.id) : [...c, t.id]))} /> {t.name}</label>
            ))}
          </div>
        </fieldset>
        <fieldset><legend>Zeitbereich</legend>
          <label className="radio"><input type="radio" data-export-range="all" checked={range === 'all'} onChange={() => setRange('all')} /> Gesamter Zeitbereich{rec ? ' (bis jetzt)' : ''}</label>
          <div className="mkrange"><label className="radio"><input type="radio" data-export-range="markers" disabled={ms.length < 2} checked={range === 'markers'} onChange={() => setRange('markers')} /> Von Marker bis Marker</label>
            <div className="mkpair">{sel('a', mA, setMA)}<span>bis</span>{sel('b', mB, setMB)}</div></div>
          <label className="radio"><input type="radio" data-export-range="free" checked={range === 'free'} onChange={() => setRange('free')} /> Freier Zeitbereich
            <input type="number" className="num" data-export-free-a value={freeA} min={0} onChange={(e) => { setFreeA(Number(e.target.value)); setRange('free'); }} /> bis <input type="number" className="num" data-export-free-b value={freeB} min={0} onChange={(e) => { setFreeB(Number(e.target.value)); setRange('free'); }} /> s</label>
          <label className="radio"><input type="radio" data-export-range="sel" disabled={!s.selection} checked={range === 'sel'} onChange={() => setRange('sel')} /> Markierter Bereich {s.selection ? `(${(s.selection.b - s.selection.a).toFixed(1)} s)` : '(keiner markiert)'}</label>
          <label className="radio"><input type="radio" data-export-range="sections" disabled={ms.length < 2} checked={range === 'sections'} onChange={() => setRange('sections')} /> Mehrere Abschnitte zwischen Markern</label>
          {range === 'sections' && (
            <div className="chk-list" data-export-sections>
              {ms.slice(0, -1).map((m, i) => <label key={m.id} className="check"><input type="checkbox" checked={secs.includes(m.id)} onChange={() => setSecs((c) => (c.includes(m.id) ? c.filter((x) => x !== m.id) : [...c, m.id]))} /> {m.name} &rarr; {ms[i + 1].name} ({(ms[i + 1].t - m.t).toFixed(1)} s)</label>)}
            </div>
          )}
        </fieldset>
      </div>
      <table className="exp-table" data-export-files><tbody>
        {files.length === 0 && <tr><td className="dim">Keine Datei: Spuren und Zeitbereich pr&uuml;fen</td></tr>}
        {files.slice(0, 8).map((f, i) => <tr key={f + i}><td>{f}</td><td className="dim">{tracks[i % Math.max(1, tracks.length)] ? outFmt(tracks[i % tracks.length]) : ''}</td></tr>)}
        {files.length > 8 && <tr><td className="dim" colSpan={2}>&hellip; und {files.length - 8} weitere Dateien ({files.length} insgesamt)</td></tr>}
      </tbody></table>
      <div className="note">48 kHz / 24 bit. Mono &rarr; Mono-WAV, Stereo &rarr; Stereo-WAV, alle weiteren Formate (3.0, 4.0 Quadro, 4.0 Ambisonics, 5.1, 7.1, 5.1.4, 7.1.4) &rarr; Multichannel-WAV. Dateien als BWF (<code>bext</code>-Zeitreferenz aus MXL-Flow-Zeit){big ? ', größer als 4 GiB automatisch als RF64' : '; ab 4 GiB automatisch RF64'}. Der Export ist eine <b>Kopie</b>: das Original bleibt vollst&auml;ndig. Gesch&auml;tzte Gr&ouml;&szlig;e: {(bytes / 1024 ** 2).toFixed(0)} MiB.</div>
      {prog !== null && (
        <div className="progress"><div style={{ width: `${prog * 100}%` }} /><span>{prog >= 1 ? 'Simulation abgeschlossen – es wurden keine Dateien geschrieben' : `Export läuft (Simulation${rec ? ', gedrosselt' : ''}) ${Math.round(prog * 100)} %`}</span></div>
      )}
      <div className="modal-actions"><span className="grow" />
        <button className="btn" onClick={close}>Schlie&szlig;en</button>
        <button className="btn primary" data-export-start disabled={files.length === 0 || (prog !== null && prog < 1)} onClick={() => setProg(0)}>Export starten (Simulation)</button>
      </div>
    </Modal>
  );
}

const OTHERS: [string, string][] = [
  ['React / React DOM', 'MIT'], ['@ui-sdk/core, @ui-sdk/react (Vercel Labs, Grundlage von audio-ui)', 'Apache-2.0'],
  ['Tailwind CSS', 'MIT'], ['clsx, tailwind-merge', 'MIT'], ['class-variance-authority', 'Apache-2.0'],
];
export function LicenseDialog() {
  const { dispatch } = useApp();
  const close = () => dispatch({ type: 'set', patch: { dialog: null } });
  return (
    <Modal title="Open-Source-Hinweise" width={720} onClose={close}>
      <p className="mtext">Die Oberfl&auml;che (Timeline, Clips, Zoom, Raster, Loop, Zeitauswahl, Marker, Spurreihenfolge, Pegelanzeige) basiert auf
        <b> audio-ui</b> &ndash; <code>https://github.com/ouestlabs/audio-ui</code> &ndash; MIT-Lizenz, Copyright (c) 2025 Ouest Labs.
        Teile des Quellcodes sind unter <code>src/vendor/audio-ui/</code> mit Herkunftsvermerk eingebunden.</p>
      <div className="lic-h">audio-ui &ndash; MIT License</div>
      <pre className="lic" style={{ maxHeight: 'none' }}>{audioUiLicense}</pre>
      <div className="lic-h">Weitere Komponenten</div>
      <table className="exp-table"><tbody>{OTHERS.map(([n, l]) => <tr key={n}><td>{n}</td><td>{l}</td></tr>)}</tbody></table>
      <div className="lic-h">Apache License 2.0 (@ui-sdk, class-variance-authority)</div>
      <pre className="lic">{apacheLicense}</pre>
      <div className="modal-actions"><span className="grow" /><button className="btn primary" onClick={close}>Schlie&szlig;en</button></div>
    </Modal>
  );
}
