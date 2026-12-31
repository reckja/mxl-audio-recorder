import { useRef, useState } from 'react';
import { useApp } from './ctx';
import { Modal } from './ui';
import { LOCK_MSG } from './store';
import { allFns, assign, cancelPending, clearBindings, enableMidi, exportLearn, importLearn, midiSupported, pickFn, removeBinding, startLearn, stopLearn, useLearn } from './learn';
import { comboLabel } from './keymap';
import { t } from './i18n';
import { ILock } from './Icons';

/** Streifen unter der Kopfzeile, solange der Lernmodus läuft */
export function LearnBar() {
  const l = useLearn();
  const { state: s } = useApp();
  if (!l.on) return null;
  return (
    <div className="learnbar" data-learn-bar role="status">
      <b>{t('Lernmodus')}</b>
      {l.pending
        ? <span data-learn-pending>«{l.pending.label}»: {t('jetzt Taste oder MIDI-Taste drücken')} <button className="btn sm" onClick={() => cancelPending()}>Esc</button></span>
        : <span>{t('Bedienelement anklicken (hervorgehoben), dann Taste oder MIDI drücken')}</span>}
      {l.msg && <em className={l.msg.ok ? 'good' : 'bad'} data-learn-msg>{l.msg.t}</em>}
      <span className="grow" />
      {s.mode === 'edit' && <button className="btn sm" data-learn-list onClick={() => { /* Liste öffnen */ document.dispatchEvent(new CustomEvent('arec-open-learn')); }}>{t('Zuordnungen')}</button>}
      <button className="btn sm" data-learn-end onClick={() => stopLearn()}>{t('Lernmodus beenden')}</button>
    </div>
  );
}

export function LearnDialog() {
  const { state: s, dispatch } = useApp();
  const l = useLearn();
  const locked = s.mode === 'show';
  const [imp, setImp] = useState('');
  const [msg, setMsg] = useState<{ ok: boolean; t: string } | null>(null);
  const [pick, setPick] = useState('');
  const fns = allFns(s);
  const out = useRef<HTMLTextAreaElement>(null);
  const close = () => { cancelPending(); dispatch({ type: 'set', patch: { dialog: null } }); };
  const m = l.msg ?? msg;
  return (
    <Modal title={t('Lernen / Zuordnungen')} width={780} onClose={close}>
      {locked && <div className="note lockednote"><ILock size={12} /> {LOCK_MSG}: {t('Zuordnungen lassen sich nur im Edit-Mode ändern (ansehen und auslösen geht).')}</div>}
      <p className="mtext">{t('Lernen für beliebige Funktionen: Lernmodus einschalten, ein Bedienelement anklicken (zum Beispiel den Scharf-Knopf einer Gruppe), dann eine Taste oder MIDI-Taste drücken. Die Zuordnung wird in diesem Browser gespeichert.')}</p>
      <div className="row wrap">
        <button className="btn sm primary" data-learn-start disabled={locked || l.on} title={locked ? LOCK_MSG : ''} onClick={() => { startLearn(); close(); }}>{t('Lernmodus einschalten')}</button>
        <select className="sel" data-learn-fn value={pick} disabled={locked} onChange={(e) => setPick(e.target.value)} aria-label={t('Funktion')}>
          <option value="">{t('Funktion wählen …')}</option>
          {fns.map((f) => <option key={f.fn} value={f.fn}>{f.label}</option>)}
        </select>
        <button className="btn sm" data-learn-assign disabled={locked || !pick} onClick={() => { const f = fns.find((x) => x.fn === pick); if (f) pickFn(f.fn, f.label); }}>{t('Taste/MIDI zuordnen')}</button>
        {midiSupported
          ? <button className="btn sm" data-learn-midi disabled={l.midi === 'on'} onClick={() => enableMidi()}>{l.midi === 'on' ? `MIDI: ${l.midiInputs} ${t('Eingänge')}` : l.midi === 'denied' ? t('MIDI abgelehnt – erneut versuchen') : t('MIDI aktivieren')}</button>
          : <span className="dim small" data-learn-nomidi>{t('Dieser Browser unterstützt kein Web MIDI (nur Tasten).')}</span>}
      </div>
      {l.pending && <div className="note" data-learn-pending><b>«{l.pending.label}»</b>: {t('jetzt Taste oder MIDI-Taste drücken')} <button className="btn sm" onClick={() => cancelPending()}>{t('Abbrechen')}</button></div>}
      {m && <div className={`msg ${m.ok ? 'good' : 'bad'}`} role="status" data-learn-msg>{m.t}</div>}
      <table className="exp-table ktable" data-learn-table><tbody>
        {l.bindings.length === 0 && <tr><td className="dim">{t('Noch keine Zuordnungen.')}</td></tr>}
        {l.bindings.map((b) => (
          <tr key={b.fn} data-learn-row={b.fn}>
            <td>{b.label}</td>
            <td><kbd>{b.kind === 'key' ? comboLabel(b.combo) : b.combo}</kbd> <span className="dim small">{b.kind === 'midi' ? 'MIDI' : t('Taste')}</span></td>
            <td className="kact">
              <button className="btn sm" data-learn-change disabled={locked} onClick={() => pickFn(b.fn, b.label)}>{t('Ändern')}</button>
              <button className="btn sm danger-o" data-learn-del disabled={locked} onClick={() => removeBinding(b.fn)}>{t('Löschen')}</button>
            </td>
          </tr>
        ))}
      </tbody></table>
      <div className="exp-grid">
        <fieldset><legend>{t('Exportieren')} (JSON)</legend>
          <textarea ref={out} readOnly rows={4} value={exportLearn()} data-learn-export aria-label="JSON" />
          <button className="btn sm" onClick={async () => { try { await navigator.clipboard.writeText(exportLearn()); setMsg({ ok: true, t: t('Kopiert') }); } catch { out.current?.select(); document.execCommand('copy'); setMsg({ ok: true, t: t('Kopiert') }); } }}>{t('Kopieren')}</button>
        </fieldset>
        <fieldset><legend>{t('Importieren')} (JSON)</legend>
          <textarea rows={4} value={imp} data-learn-import placeholder="JSON …" aria-label="JSON" onChange={(e) => setImp(e.target.value)} />
          <button className="btn sm" data-learn-apply disabled={locked || !imp.trim()} onClick={() => setMsg(importLearn(imp))}>{t('Einfügen und anwenden')}</button>
        </fieldset>
      </div>
      <div className="modal-actions"><button className="btn" disabled={locked || !l.bindings.length} onClick={() => clearBindings()}>{t('Alle löschen')}</button><span className="grow" /><button className="btn primary" onClick={close}>{t('Schließen')}</button></div>
    </Modal>
  );
}
void assign;
