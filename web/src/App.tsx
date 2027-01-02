import { useEffect, useMemo, useReducer, useRef } from 'react';
import { Ctx, useApp as useApp0 } from './ctx';
import { histReducer, initHist, initLiveHist, saveSettings, dataRate, effLevel, ringLimitSec } from './store';
import { clock, setClockT, useClockT } from './clock';
import { TopBar } from './TopBar';
import { Toolbar } from './Toolbar';
import { Timeline } from './Timeline';
import { Library } from './Library';
import { ConfirmDialog, CreateGroupDialog, CreateTrackDialog, CsvDialog, ExportDialog, LicenseDialog, ListenDialog, ProjectDialog, RingDialog, ShortcutDialog, TakeDialog } from './Dialogs';
import { zoomBy } from './zoomstore';
import { ILock } from './Icons';
import { learning, matchAction } from './keymap';
import { fmtDur } from './util';
import { ListenStatus } from './Listen';
import { LearnBar, LearnDialog } from './LearnUI';
import { SysStats } from './sysstats';
import { bindLearnCtx, getLearn, handleKey, installLearnClicks, runAction, stopLearn, useLearn } from './learn';
import { setLang, t } from './i18n';
import { isLive, makeLiveDispatch, startLive, useLive } from './backend/live';
import { LiveStatusBar, TokenDialog } from './LiveBar';
import { LiveRingDialog } from './LiveRing';
import { LiveExportDialog } from './LiveExport';

/** Anzeige-Verzögerung wirkt: Modus An, oder Automatisch und mindestens ein Kopfhörer (Mithören) aktiv */
export const delayActive = (s: { settings: { delayMode: string }; listen: Record<string, unknown> }) => s.settings.delayMode === 'on' || (s.settings.delayMode === 'auto' && Object.keys(s.listen).length > 0);

function Remaining() {
  const { state: s } = useApp0();
  const t = useClockT();
  const rate = dataRate(s);
  const free = s.settings.freeGB * 1e9 - (s.recording ? (t - s.recording.start) * dataRate(s, s.recording.trackIds) : 0);
  if (rate <= 0) return <span title="Keine Spur scharf">Aufnahmeplatz: keine Spur scharf</span>;
  if (s.recording?.ring) return <span title={`Ringaufnahme überschreibt die ältesten Segmente; freier Speicher (Mock): ${s.settings.freeGB} GB`}>Ring: letzte {fmtDur(ringLimitSec(s, dataRate(s, s.recording.trackIds)))} bleiben erhalten</span>;
  const secs = Math.max(0, free / rate);
  return <span data-remaining title={`Freier Speicher (Mock) ${s.settings.freeGB} GB bei ${(rate / 1e6).toFixed(2)} MB/s (${s.tracks.filter((x) => x.armed).length} scharfe Spuren, ${s.settings.bitDepth === 32 ? '32 bit float' : '24 bit'}, 48 kHz)`}>noch ca. <b>{fmtRemain(secs)}</b></span>;
}
function fmtRemain(secs: number) {
  const m = Math.round(secs / 60 / 5) * 5; // grob, auf 5 Minuten
  if (m < 5) return 'unter 5 min';
  const h = Math.floor(m / 60), mm = m % 60;
  return h ? `${h} h${mm ? ` ${mm} min` : ''}` : `${mm} min`;
}

export default function App() {
  const live = isLive();
  const [hist, rawDispatch] = useReducer(histReducer, undefined, live ? initLiveHist : initHist);
  const state = hist.s;
  const lv = useLive();
  const stateRef = useRef(state); stateRef.current = state;
  // Live-Modus: Aktionen der Oberfläche gehen über die Backend-Schicht (backend/live.ts); Demo-Modus: unverändert der Reducer
  const dispatch = useMemo(() => (live ? makeLiveDispatch(rawDispatch, () => stateRef.current) : rawDispatch), [live]);
  useEffect(() => (live ? startLive(rawDispatch) : undefined), [live]);

  // Transportuhr
  useEffect(() => {
    let id = 0;
    const loop = () => {
      const st = stateRef.current;
      let t = st.playing ? st.playFrom + (performance.now() - st.playStartedAt) / 1000 : st.cursor;
      if (st.playing && !st.recording && st.loopOn && st.loop && t >= st.loop.b) {
        dispatch({ type: 'jump_play', t: st.loop.a, now: performance.now() }); t = st.loop.a;
      }
      clock.playing = st.playing; clock.recording = !!st.recording;
      clock.d = st.playing && delayActive(st) ? st.settings.delayMs / 1000 : 0;
      setClockT(t);
      id = requestAnimationFrame(loop);
    };
    id = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(id);
  }, []);

  // Toast: nach Ablauf ausblenden (Zeitstempel statt eines Timers pro Zustand, damit nie ein alter Hinweis stehen bleibt)
  useEffect(() => {
    if (!state.toast) return;
    const id = setInterval(() => { const t = stateRef.current.toast; if (!t || Date.now() >= t.until) dispatch({ type: 'set', patch: { toast: null } }); }, 300);
    return () => clearInterval(id);
  }, [state.toast]);

  // Sprache und Darstellung
  setLang(state.settings.lang);
  useEffect(() => {
    const apply = () => {
      const m = state.settings.theme;
      const light = m === 'light' || (m === 'auto' && window.matchMedia('(prefers-color-scheme: light)').matches);
      document.documentElement.dataset.theme = light ? 'light' : 'dark';
    };
    apply();
    if (state.settings.theme !== 'auto') return;
    const mq = window.matchMedia('(prefers-color-scheme: light)');
    mq.addEventListener('change', apply); return () => mq.removeEventListener('change', apply);
  }, [state.settings.theme]);
  const learnSt = useLearn();
  useEffect(() => { if (state.mode === 'show' && learnSt.on) stopLearn(); }, [state.mode, learnSt.on]);

  // Einstellungen im Browser merken
  useEffect(() => { saveSettings(state.settings); }, [state.settings]);

  // Ringaufnahme: älteste Segmente fallen weg (simuliert)
  useEffect(() => {
    if (!state.recording?.ring) return;
    const id = setInterval(() => dispatch({ type: 'ring_tick', t: clock.t }), 400);
    return () => clearInterval(id);
  }, [state.recording?.ring, state.recording?.takeId]);

  // Tastatur (Belegung aus keymap.ts, im Menü änderbar)
  useEffect(() => {
    const isField = (el: EventTarget | null) => el instanceof HTMLElement && ((el.tagName === 'INPUT' && (el as HTMLInputElement).type !== 'range' && (el as HTMLInputElement).type !== 'checkbox' && (el as HTMLInputElement).type !== 'radio') || el.tagName === 'TEXTAREA' || el.tagName === 'SELECT' || el.isContentEditable);
    const down = (e: KeyboardEvent) => {
      const st = stateRef.current;
      if (getLearn().pending) { handleKey(e); return; }
      if (learning.on) return;
      if (e.key === 'Escape' && (st.confirm || st.dialog)) { if (st.confirm) dispatch({ type: 'confirm_close' }); else dispatch({ type: 'set', patch: { dialog: null } }); return; }
      if (isField(e.target)) return;
      if (st.takeDialog || st.confirm || st.dialog) return;
      if (handleKey(e)) return;
      const act = matchAction(e) ?? (e.altKey ? matchAction(e, true) : null);
      const lv = effLevel(st.level, e.altKey); const single = lv !== 'group';
      if (!act) { if (e.key === 'Escape') { dispatch({ type: 'select_clips', ids: [] }); dispatch({ type: 'select_marker', id: null }); dispatch({ type: 'set_selection', sel: null }); } return; }
      e.preventDefault(); e.stopPropagation(); // vor audio-ui, dessen Clip Entf selbst auswerten würde
      // Taste R: ein Stop in der ersten Sekunde nach dem Start wird ignoriert
      if (act === 'record' && st.recording && performance.now() - st.playStartedAt < 1000) return;
      runAction(act, st, dispatch, single);
    };
    const up = (e: KeyboardEvent) => { if (e.key === ' ' && !isField(e.target)) e.preventDefault(); };
    window.addEventListener('keydown', down, true); window.addEventListener('keyup', up);
    const off = installLearnClicks(() => stateRef.current);
    bindLearnCtx({ get: () => stateRef.current, dispatch });
    const openLearn = () => dispatch({ type: 'set', patch: { dialog: 'learn' } });
    document.addEventListener('arec-open-learn', openLearn);
    return () => { window.removeEventListener('keydown', down, true); window.removeEventListener('keyup', up); off?.(); document.removeEventListener('arec-open-learn', openLearn); };
  }, []);

  const armed = state.tracks.filter((t) => t.armed).length;
  const d = state.dialog;
  return (
    <Ctx.Provider value={{ state, dispatch, stateRef, canUndo: live ? lv.canUndo : hist.past.length > 0 && !state.recording, canRedo: live ? lv.canRedo : hist.future.length > 0 && !state.recording }}>
      <div className={`app ${state.mode} ${learnSt.on ? 'learning-on' : ''}`} key={state.settings.lang} style={{ ['--hw' as string]: `${state.settings.headerW}px` }}>
        <TopBar />
        <Toolbar />
        <LearnBar />
        {state.mode === 'show' && <div className="showbanner"><ILock size={12} /> SHOW-MODE &ndash; Format, Gruppen, Routing, Schneiden, Verschieben, L&ouml;schen von Takes und Markern, Ringaufnahme und Export sind gesperrt</div>}
        <div className="main">
          <Timeline />
          <Library />
        </div>
        {live ? <LiveStatusBar /> : <footer className="status">
          <span><i className="led ok" />{t('MXL-Flow verbunden')} &middot; 48 kHz / {state.settings.bitDepth === 32 ? '32 bit float' : '24 bit'}</span>
          <span>{t('Scharf')}: <b>{armed}</b> / {state.tracks.length}</span>
          <Remaining />
          <ListenStatus />
          {state.settings.ring.on && <span className="ringtag" title="Ringaufnahme ist eingeschaltet">RING</span>}
          {delayActive(state) && state.playing && <span className="delaytag" data-delay-active title={t('Cursor und Meter fallen um die Hörverzögerung zurück (nur Darstellung)')}>{t('Anzeige-Verzögerung')} {state.settings.delayMs} ms</span>}
          {state.dragNote && <span className="dragnote" data-dragnote title={state.dragNote}>{state.dragNote}</span>}
          <span className="grow" />
          <SysStats />
          <span className="dim">{t('UI-Prototyp – alle Daten und Pegel simuliert, kein Backend')}</span>
        </footer>}
        {state.takeDialog && <TakeDialog key={state.takeDialog.takeId} />}
        {state.confirm && <ConfirmDialog />}
        {d === 'export' && (live ? <LiveExportDialog /> : state.mode === 'edit' && <ExportDialog />)}
        {d === 'license' && <LicenseDialog />}
        {d === 'shortcuts' && <ShortcutDialog />}
        {d === 'project' && <ProjectDialog />}
        {d === 'csv' && <CsvDialog />}
        {d === 'ring' && (live ? <LiveRingDialog /> : <RingDialog />)}
        {live && <TokenDialog />}
        {d === 'create_group' && <CreateGroupDialog />}
        {d === 'create_track' && <CreateTrackDialog />}
        {d === 'listen' && <ListenDialog />}
        {d === 'learn' && <LearnDialog />}
        {state.toast && <div className="toast" key={state.toast.id}>{state.toast.msg}</div>}
      </div>
    </Ctx.Provider>
  );
}
