import { useEffect, useRef, useState } from 'react';
import { useApp } from './ctx';
import { clock, useClockT } from './clock';
import { Btn } from './ui';
import { IHead, ICaret, ILoop, ILock, IPlay, IRec, IRew, IStop, IUndo, IRedo } from './Icons';
import { dataRate, ringLimitSec, LOCK_MSG } from './store';
import { ROW_LABEL } from './layout';
import type { RowSize } from './types';
import type { State, Timebase } from './types';
import { fmtHMS, fmtDur, fmtTb } from './util';
import { t } from './i18n';
import { openManual } from './manual';
import { startLearn, stopLearn, useLearn } from './learn';
import { isLive } from './backend/live';
import { LiveConnBadge } from './LiveBar';
import { SOON_MSG } from './backend/messages';

const clampMs = (v: number) => (Number.isFinite(v) ? Math.min(1000, Math.max(0, Math.round(v))) : 100);
const TB: { id: Timebase; label: string }[] = [
  { id: 'clock', label: 'Uhrzeit' }, { id: 'rec', label: 'Aufnahmezeit ab null' },
  { id: 'mxl', label: 'MXL-Flow-Zeit' }, { id: 'ltc', label: 'Ext. Timecode LTC' },
];
const TB_SHORT: Record<Timebase, string> = { clock: 'Uhrzeit', rec: 'Aufnahmezeit', mxl: 'MXL-Flow-Zeit', ltc: 'Ext. TC (LTC)' };

function TimeDisplay() {
  const { state: s, dispatch } = useApp();
  const t = useClockT();
  const [open, setOpen] = useState(false);
  return (
    <div className={`timebox ${s.recording ? 'rec' : ''}`}>
      <div className={`time tb-${s.timebase}`}>{fmtTb(t, s.timebase)}</div>
      <div className="tbsel">
        <button className="tbbtn" onClick={() => setOpen(!open)} title="Zeitbasis wechseln">{TB_SHORT[s.timebase]} <ICaret size={11} /></button>
        {open && (<>
          <div className="pop-back" onPointerDown={() => setOpen(false)} />
          <div className="dropdown" role="menu">
            {TB.map((o) => (
              <button key={o.id} role="menuitemradio" aria-checked={s.timebase === o.id} className={`${s.timebase === o.id ? 'on' : ''} ${isLive() && o.id !== 'rec' ? 'soon' : ''}`} title={isLive() && o.id !== 'rec' ? SOON_MSG : undefined} onClick={() => { if (isLive() && o.id !== 'rec') { dispatch({ type: 'toast', msg: 'Noch nicht am Backend: folgt in einer späteren Version' }); return; } dispatch({ type: 'set', patch: { timebase: o.id } }); setOpen(false); }}>
                <span className="dot" />{o.label}
              </button>
            ))}
          </div>
        </>)}
      </div>
    </div>
  );
}

function RecInfo() {
  const { state: s } = useApp();
  const t = useClockT();
  if (!s.recording) return null;
  const rec = s.recording;
  let ring = null;
  if (rec.ring) {
    const limit = ringLimitSec(s, dataRate(s, rec.trackIds));
    const used = s.takes.filter((x) => x.ring).reduce((a, x) => a + x.dur - (x.trimmed ?? 0), 0) + Math.max(0, t - rec.start);
    const full = used >= limit - 0.5;
    ring = (
      <div className={`ringinfo ${full ? 'full' : ''}`} data-ring-indicator title="Ringaufnahme: es bleibt nur das letzte Fenster erhalten, das Älteste wird segmentweise überschrieben">
        <b>RING</b> {fmtHMS(Math.min(used, limit), false)} / {fmtHMS(limit, false)}
        <em>{full ? 'überschreibt Ältestes' : `noch ${fmtDur(limit - used)}`}</em>
      </div>
    );
  }
  return (<>
    <div className="recinfo"><span className="blink" />AUFNAHME <b>{fmtHMS(Math.max(0, t - rec.origStart), false)}</b><em>{rec.trackIds.length} Spuren</em></div>
    {ring}
  </>);
}

export function TopBar() {
  const { state: s, dispatch, canUndo, canRedo } = useApp();
  const learnSt = useLearn();
  const [menu, setMenu] = useState(false);
  const rec = !!s.recording;
  const show = s.mode === 'show';
  const live = isLive();
  const allArmed = s.tracks.length > 0 && s.tracks.every((t) => t.armed);
  const ref = useRef<HTMLDivElement>(null);
  const open = (d: NonNullable<State['dialog']>) => { setMenu(false); dispatch({ type: 'set', patch: { dialog: d } }); };
  useEffect(() => { if (!menu) return; const f = (e: KeyboardEvent) => { if (e.key === 'Escape') setMenu(false); }; window.addEventListener('keydown', f); return () => window.removeEventListener('keydown', f); }, [menu]);
  return (
    <header className="topbar" ref={ref}>
      <div className="brand"><span className="logo"><i />aRec</span><span className="sub">Multitrack Recorder</span></div>
      <div className="transport">
        <button className="tbtn" data-learn="act:home" title={t('Zum Anfang (Pos1)')} disabled={rec} onClick={() => dispatch({ type: 'seek', t: 0, now: performance.now() })}><IRew size={17} /></button>
        <button className="tbtn" data-learn="stop" title={t('Stop (Leertaste)')} onClick={() => dispatch({ type: 'stop', t: clock.t })}><IStop size={17} /></button>
        <Btn soon={live} className={`tbtn play ${s.playing && !rec ? 'on' : ''}`} data-learn="act:play" title={t('Wiedergabe (Leertaste)')} disabled={rec} onClick={() => dispatch({ type: 'play', now: performance.now() })}><IPlay size={17} /></Btn>
        <button className={`tbtn recbtn ${rec ? 'on' : ''}`} data-learn="act:record" title={t('Aufnahme auf scharfen Spuren (R)')} onClick={() => (rec ? dispatch({ type: 'stop', t: clock.t }) : dispatch({ type: 'record', now: performance.now(), t: clock.t }))}><IRec size={17} /></button>
        <Btn soon={live} className={`tbtn ${s.loopOn ? 'on loopon' : ''}`} data-learn="toggle_loop" data-loop-btn title={t('Loop an/aus (Strg/⌘+L: Loop aus Zeitauswahl)')} onClick={() => dispatch({ type: 'toggle_loop', now: performance.now() })}><ILoop size={17} /></Btn>
      </div>
      <div className="transport undo">
        <button className="tbtn sm" data-undo data-learn="act:undo" title="Rückgängig (Strg/⌘+Z) – gilt für Bearbeitung, nicht für Aufnahmen" disabled={!canUndo} onClick={() => dispatch({ type: 'undo' })}><IUndo size={16} /></button>
        <button className="tbtn sm" data-redo data-learn="act:redo" title="Wiederherstellen (Strg/⌘+Umschalt+Z)" disabled={!canRedo} onClick={() => dispatch({ type: 'redo' })}><IRedo size={16} /></button>
      </div>
      <TimeDisplay />
      <RecInfo />
      <div className="seg modeseg" role="group" aria-label="Modus">
        <button className={!show ? 'on edit' : ''} onClick={() => show && dispatch({ type: 'confirm_open', confirm: { kind: 'edit_mode' } })} title="Edit-Mode: alles bearbeitbar">{t('Edit-Mode')}</button>
        <button className={show ? 'on show' : ''} onClick={() => !show && dispatch({ type: 'set_mode', mode: 'show' })} title="Show-Mode: Struktur und Takes gesperrt"><ILock size={12} /> {t('Show-Mode')}</button>
      </div>
      <button className={`btn armall ${allArmed ? 'on' : ''}`} data-learn="arm_all" onClick={() => dispatch({ type: 'arm_all' })} title="Alle Spuren scharf schalten (nochmal klicken: alle entschärfen)"><span className="rdot" />{t('Alle scharf')}</button>
      <span className="grow" />
      {live && <LiveConnBadge />}
      <button className={`btn ${learnSt.on ? 'on' : ''}`} data-learn-toggle aria-pressed={learnSt.on} title={show ? LOCK_MSG : t('Lernmodus: Bedienelement anklicken, Taste oder MIDI zuordnen')} onClick={() => { if (show) { dispatch({ type: 'toast', msg: LOCK_MSG }); return; } if (learnSt.on) stopLearn(); else startLearn(); }}>{t('Lernen')}</button>
      <button className="btn" data-manual title={t('Handbuch in neuem Fenster öffnen')} onClick={() => { if (!openManual(s.settings.lang)) dispatch({ type: 'toast', msg: 'Pop-up blockiert: Handbuch konnte nicht geöffnet werden' }); }}>{t('Handbuch')}</button>
      <Btn className="btn" soon={live} locked={show} data-export-btn title={t('Exportieren…')} onClick={() => dispatch({ type: 'set', patch: { dialog: 'export' } })}>{t('Export…')}</Btn>
      <div className="menuwrap">
        <button className="btn iconbtn" title={t('Menü')} aria-haspopup="menu" aria-expanded={menu} onClick={() => setMenu(!menu)}>&#9776;</button>
        {menu && (<>
          <div className="pop-back" onPointerDown={() => setMenu(false)} />
          <div className="dropdown right" role="menu">
            <div className="mi static"><b>{t('Aufnahme')}</b></div>
            <label className={`mi check ${show || live ? 'locked' : ''} ${live ? 'soon' : ''}`} role="menuitemcheckbox" aria-checked={s.settings.alwaysKeep} data-menu="alwayskeep" aria-disabled={show || live || undefined} title={live ? SOON_MSG : show ? LOCK_MSG : undefined}>
              <input type="checkbox" disabled={live} checked={s.settings.alwaysKeep} onChange={(e) => { if (show) { dispatch({ type: 'toast', msg: LOCK_MSG }); return; } dispatch({ type: 'set_settings', patch: { alwaysKeep: e.target.checked } }); }} />
              {t('Take-Dialog: immer behalten ohne Nachfrage')}
            </label>
            <label className={`mi check ${show || live ? 'locked' : ''} ${live ? 'soon' : ''}`} role="menuitemcheckbox" aria-checked={s.settings.autoTake} aria-disabled={show || live || undefined} data-menu="autotake" title={live ? SOON_MSG : show ? LOCK_MSG : 'Aus: neue Aufnahmen werden an den letzten Take angehängt (kein neuer Library-Eintrag, kein Take-Dialog)'}>
              <input type="checkbox" disabled={live} checked={s.settings.autoTake} onChange={(e) => { if (show) { dispatch({ type: 'toast', msg: LOCK_MSG }); return; } dispatch({ type: 'set_settings', patch: { autoTake: e.target.checked } }); }} />
              {t('Bei neuer Aufnahme automatisch Take anlegen')}
            </label>
            <Btn soon={live} className={`mi ${show ? 'locked' : ''}`} role="menuitem" data-menu="ring" title={show ? LOCK_MSG : undefined} onClick={() => open('ring')}>{t('Ringaufnahme…')} <span className="mval">{s.settings.ring.on ? t('ein') : t('aus')}</span></Btn>
            <div className="msep" />
            <div className="mi static"><b>{t('Ansicht')}</b></div>
            <label className="mi sel2">
              <span>{t('Sprache')}</span>
              <select data-menu="lang" value={s.settings.lang} onChange={(e) => dispatch({ type: 'set_settings', patch: { lang: e.target.value as 'de' | 'en' } })}><option value="de">Deutsch</option><option value="en">English</option></select>
            </label>
            <label className="mi sel2">
              <span>{t('Darstellung')}</span>
              <select data-menu="theme" value={s.settings.theme} onChange={(e) => dispatch({ type: 'set_settings', patch: { theme: e.target.value as 'dark' | 'light' | 'auto' } })}><option value="dark">{t('Dunkel')}</option><option value="light">{t('Hell')}</option><option value="auto">{t('Automatisch (System)')}</option></select>
            </label>
            <div className="mi rowsize" role="group" aria-label="Zeilenhöhe">
              <span>{t('Zeilenhöhe')}</span>
              <div className="seg small">
                {(Object.keys(ROW_LABEL) as RowSize[]).map((r) => <button key={r} className={s.settings.rowSize === r ? 'on' : ''} data-rowsize={r} onClick={() => dispatch({ type: 'set_settings', patch: { rowSize: r } })}>{t(ROW_LABEL[r])}</button>)}
              </div>
            </div>
            <label className={`mi sel2 ${show || live ? 'locked' : ''} ${live ? 'soon' : ''}`} title={live ? SOON_MSG : show ? LOCK_MSG : 'Kurzer Fade an Clip-Kanten gegen Knacken (Wiedergabe simuliert)'}>
              <span>{t('Fade an Schnitten')}</span>
              <select data-menu="fade" disabled={live} value={s.settings.fadeMs} onChange={(e) => { if (show) { dispatch({ type: 'toast', msg: LOCK_MSG }); return; } dispatch({ type: 'set_settings', patch: { fadeMs: Number(e.target.value) } }); }}>
                {[0, 2, 5, 10, 50].map((v) => <option key={v} value={v}>{v} ms</option>)}
              </select>
            </label>
            <label className="mi check" role="menuitemcheckbox" aria-checked={s.center} data-menu="center">
              <input type="checkbox" checked={s.center} onChange={(e) => dispatch({ type: 'set', patch: { center: e.target.checked } })} />
              {t('Cursor in der Mitte halten (Timeline zieht vorbei)')}
            </label>
            <div className="msep" />
            <div className="mi static"><b>{t('Projekt')}</b></div>
            <Btn className={`mi ${rec ? 'locked' : ''}`} soon={live} locked={show} data-menu="project" title={rec ? 'Erst nach dem Stop' : 'Projekt als JSON oder ZIP exportieren / importieren'} onClick={() => (rec ? dispatch({ type: 'toast', msg: 'Erst nach dem Stop' }) : open('project'))}>{t('Projekt exportieren / importieren…')}</Btn>
            <Btn className="mi" soon={live} locked={show} data-menu="csv" title="Spurnamen als CSV exportieren / importieren" onClick={() => open('csv')}>{t('Namen (CSV) exportieren / importieren…')}</Btn>
            <button className="mi" role="menuitem" data-menu="shortcuts" onClick={() => open('shortcuts')}>{t('Tastaturkürzel…')}</button>
            <div className="msep" />
            <div className="mi static"><b><IHead size={12} /> {t('Mithören')}</b></div>
            <label className={`mi sel2 ${live ? 'locked soon' : ''}`} title={live ? SOON_MSG : 'Simuliert die Antwort des WHEP-Endpunkts für das Mithören'}>
              <span>{t('Mithören (Test)')}</span>
              <select data-menu="whep" disabled={live} value={s.settings.whep} onChange={(e) => dispatch({ type: 'set_settings', patch: { whep: e.target.value as 'ok' | '404' | '503' | 'off' } })}>
                <option value="off">{t('noch nicht aktiv (Vorschau)')}</option><option value="ok">Test: {t('bereit')}</option><option value="404">Test: {t('Strom noch nicht da (WHEP 404)')}</option><option value="503">Test: {t('Server nicht erreichbar (WHEP 503)')}</option>
              </select>
            </label>
            <div className={`mi delayrow ${live ? 'locked soon' : ''}`} data-menu="delay" title={t('Cursor und Meter fallen um die Hörverzögerung zurück (nur Darstellung). Beim Hören über den MXL-Mixer aus.')}>
              <span>{t('Anzeige-Verzögerung (Mithören)')}</span>
              <select data-delay-mode disabled={live} value={s.settings.delayMode} onChange={(e) => dispatch({ type: 'set_settings', patch: { delayMode: e.target.value as 'auto' | 'on' | 'off' } })}>
                <option value="auto">{t('Automatisch')}</option><option value="on">{t('An')}</option><option value="off">{t('Aus')}</option>
              </select>
              <input type="number" disabled={live} min={0} max={1000} step={10} data-delay-ms value={s.settings.delayMs} aria-label="ms" onChange={(e) => dispatch({ type: 'set_settings', patch: { delayMs: clampMs(Number(e.target.value)) } })} /> ms
            </div>
            <div className="msep" />
            <button className="mi" role="menuitem" data-menu="learnlist" onClick={() => open('learn')}>{t('Lernen / Zuordnungen…')}</button>
            <button className="mi" role="menuitem" onClick={() => open('license')}>{t('Open-Source-Hinweise…')}</button>
          </div>
        </>)}
      </div>
    </header>
  );
}
