import { useEffect, useRef, useState } from 'react';
import { useApp } from './ctx';
import { Modal } from './ui';
import { ILock } from './Icons';
import { LOCK_MSG } from './store';
import { fmtDur } from './util';
import { getLang, t } from './i18n';
import { liveCmd, useLive } from './backend/live';

const SR = 48000;
export const gbText = (b: number) => { const g = b / 1e9; return `${g >= 10 ? Math.round(g) : g.toFixed(1)} GB`; };
const segWord = (n: number) => (getLang() === 'en' ? (n === 1 ? 'segment' : 'segments') : n === 1 ? 'Segment' : 'Segmente');

/** Zahlenfeld mit Entwurf: Tippen ändert erst nach einer kurzen Pause (oder beim Verlassen) die Einstellung im Backend */
function NumField({ value, onCommit, disabled, ...rest }: { value: number; onCommit: (v: number) => void; disabled?: boolean; min?: number; max?: number; className?: string; 'data-ring-h'?: string; 'data-ring-m'?: string; 'data-ring-gb'?: string }) {
  const [draft, setDraft] = useState(String(value));
  const timer = useRef<number>(0); const dirty = useRef(false);
  useEffect(() => { if (!dirty.current) setDraft(String(value)); }, [value]);
  const commit = (txt: string) => { clearTimeout(timer.current); dirty.current = false; const v = Number(txt); if (txt.trim() !== '' && Number.isFinite(v) && v !== value) onCommit(v); else setDraft(String(value)); };
  return <input type="number" {...rest} disabled={disabled} value={draft}
    onChange={(e) => { dirty.current = true; setDraft(e.target.value); clearTimeout(timer.current); const v = e.target.value; timer.current = window.setTimeout(() => commit(v), 400); }}
    onBlur={(e) => { if (dirty.current) commit(e.target.value); }} />;
}

/** Ringaufnahme im Live-Modus (SPECIFICATION.md 3.1, 13.2): Einstellung und Status kommen vom Backend */
export function LiveRingDialog() {
  const { state: s, dispatch } = useApp();
  const l = useLive();
  const close = () => dispatch({ type: 'set', patch: { dialog: null } });
  const recording = !!s.recording;
  const locked = s.mode === 'show' || recording;
  const r = l.ring?.config; const st = l.ring?.status;
  const put = (patch: Parameters<typeof liveCmd.putRing>[0]) => { void liveCmd.putRing(patch); };
  if (!r) return <Modal title="Ringaufnahme" width={620} onClose={close}><div className="note">{t('Die Einstellung wird vom Backend geladen …')}</div><div className="modal-actions"><span className="grow" /><button className="btn primary" onClick={close}>{t('Schließen')}</button></div></Modal>;
  const h = Math.floor(r.minutes / 60), m = r.minutes % 60;
  return (
    <Modal title="Ringaufnahme" width={620} onClose={close}>
      {s.mode === 'show' && <div className="note lockednote"><ILock size={12} /> {LOCK_MSG}: die Ringaufnahme lässt sich nur im Edit-Mode ändern.</div>}
      {recording && <div className="note lockednote" data-ring-recnote><ILock size={12} /> Während der Aufnahme nur Anzeige: Ringaufnahme und Limit lassen sich erst nach dem Stop ändern.</div>}
      <label className="switch bigsw"><input type="checkbox" data-ring-on checked={r.on} disabled={locked} onChange={(e) => put({ on: e.target.checked })} /><span className="sw-track"><span className="sw-knob" /></span> Ringaufnahme einschalten <span className="dim">(gilt für Takes, die danach starten)</span></label>
      <fieldset className="ringset" disabled={locked}><legend>Limit der Aufnahme</legend>
        <div className="ringrow" data-ring-row="time">
          <input type="radio" name="ringby" data-ring-by="time" id="rb-time" checked={r.by === 'time'} onChange={() => put({ by: 'time' })} />
          <label htmlFor="rb-time">Nach Zeit</label>
          <span className="nu"><NumField min={0} className="num" data-ring-h="" value={h} disabled={r.by !== 'time'} onCommit={(v) => put({ minutes: Math.max(1, Math.round(v * 60 + m)) })} /><span className="unit">h</span></span>
          <span className="nu"><NumField min={0} max={59} className="num" data-ring-m="" value={m} disabled={r.by !== 'time'} onCommit={(v) => put({ minutes: Math.max(1, Math.round(h * 60 + v)) })} /><span className="unit">min</span></span>
          <span className="equiv" data-ring-equiv="time">{r.by === 'time' && st?.limitBytes != null ? `≈ ${gbText(st.limitBytes)}` : ''}</span>
        </div>
        <div className="ringrow" data-ring-row="size">
          <input type="radio" name="ringby" data-ring-by="size" id="rb-size" checked={r.by === 'size'} onChange={() => put({ by: 'size' })} />
          <label htmlFor="rb-size">Nach Speicherplatz</label>
          <span className="nu"><NumField min={1} className="num wide" data-ring-gb="" value={r.gb} disabled={r.by !== 'size'} onCommit={(v) => put({ gb: Math.max(1, v) })} /><span className="unit">GB</span></span>
          <span className="equiv" data-ring-equiv="size">{r.by === 'size' && st?.limitFrames != null ? `≈ ${fmtDur(st.limitFrames / SR)}` : ''}</span>
        </div>
        <div className="ringcalc" data-ring-calc>
          {st?.rateBytesPerSecond == null ? 'Keine Spur scharf und verbunden: Umrechnung nicht möglich.' : <>Umrechnung aus der Datenrate der scharfen, verbundenen Kanäle (float32, 48 kHz): <b>{(st.rateBytesPerSecond / 1e6).toFixed(2)} MB/s</b></>}
        </div>
      </fieldset>
      <label className="switch bigsw"><input type="checkbox" data-ring-protect checked={r.protect} disabled={locked} onChange={(e) => put({ protect: e.target.checked })} /><span className="sw-track"><span className="sw-knob" /></span> Gute Takes schützen <span className="dim">(Segmente von Takes mit Status „gut“ werden nicht gelöscht)</span></label>
      {st && (
        <div className="ringstatus" data-ring-status>
          <div><b>{t('Fenster')}</b>: {fmtDur(st.windowFrames / SR)} · {gbText(st.windowBytes)} · {st.segments} {segWord(st.segments)}{st.active ? ` · ${t('läuft')}` : ''}</div>
          <div><b>{t('Limit')}</b>: {st.limitFrames != null ? fmtDur(st.limitFrames / SR) : '–'} = {st.limitBytes != null ? gbText(st.limitBytes) : '–'}</div>
          <div><b>{t('Platz auf dem freien Speicher')}</b>: {st.recordableFrames != null ? `${t('noch ca.')} ${fmtDur(st.recordableFrames / SR)}` : '–'}</div>
          {st.limitExceeded && <div className="note warnnote" data-ring-exceeded>{t('Das Limit ist überschritten: es gibt nichts Löschbares außer dem laufenden Take.')}</div>}
        </div>
      )}
      <div className="note">Das Limit gilt für die ganze Aufnahme. Geschrieben wird in Segmenten, gelöscht wird immer das älteste ganze Segment. Die Einstellung liegt im Backend und gilt für Takes, die danach starten.</div>
      <div className="modal-actions"><span className="grow" /><button className="btn primary" onClick={close}>Schließen</button></div>
    </Modal>
  );
}
