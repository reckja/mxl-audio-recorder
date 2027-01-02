import { useApp } from './ctx';
import { liveCmd, useLive } from './backend/live';
import type { BeTake } from './backend/api';
import { Btn } from './ui';
import { getLang, t } from './i18n';
import { MarkerRow } from './Library';
import { takeRemove } from './backend/edit';
import type { State } from './types';

const wall = (unix: number) => new Date(unix * 1000).toLocaleTimeString('de-CH', { hour: '2-digit', minute: '2-digit', second: '2-digit' });
const dur = (tk: BeTake) => (tk.durationFrames === null ? null : tk.durationFrames / (tk.sampleRate || 48000));
const chans = (tk: BeTake) => new Set(tk.files.map((f) => `${f.slot}~${f.channel}`)).size;
const slots = (tk: BeTake) => new Set(tk.files.map((f) => f.slot)).size;

const infoLine = (tk: BeTake, d: number | null) => {
  const en = getLang() === 'en'; const c = chans(tk), n = slots(tk);
  return `${d === null ? '–' : `${d.toFixed(1)} s`} · ${c} ${en ? (c === 1 ? 'channel' : 'channels') : (c === 1 ? 'Kanal' : 'Kanäle')} · ${n} ${en ? (n === 1 ? 'track' : 'tracks') : (n === 1 ? 'Spur' : 'Spuren')}`;
};
/** Takes des Backends (GET /takes) im Seitenpanel, Live-Modus (SPECIFICATION.md 13.2) */
function LiveTakes({ s, dispatch }: { s: State; dispatch: ReturnType<typeof useApp>['dispatch'] }) {
  const l = useLive();
  const dir = s.libNewestFirst ? -1 : 1;
  const takes = [...l.takes].sort((a, b) => dir * (a.createdUnix - b.createdUnix || a.id.localeCompare(b.id)));
  return (
    <>
      <div className="lib-filter">
        <button className="btn sm sortbtn" data-sort={s.libNewestFirst ? 'newest' : 'oldest'} aria-label="Sortierung nach Aufnahmezeit" title="Sortierung nach Aufnahmezeit umschalten (verändert keine Aufnahme, auch im Show-Mode bedienbar)"
          onClick={() => dispatch({ type: 'set', patch: { libNewestFirst: !s.libNewestFirst } })}>
          <span className="arrow">{s.libNewestFirst ? '↑' : '↓'}</span> {t('Sortierung')}: {s.libNewestFirst ? t('Neueste oben') : t('Älteste oben')}
        </button>
      </div>
      <div className="lib-list" data-live-takes>
        {takes.length === 0 && <div className="empty" data-live-empty>{l.takesLoaded ? 'Noch keine Takes. Aufnahme mit R starten.' : 'Takes werden geladen …'}</div>}
        {takes.map((tk) => {
          const d = dur(tk); const running = s.recording?.takeId === tk.id;
          const mine = s.takes.find((x) => x.id === tk.id); const onTl = s.clips.some((c) => c.takeId === tk.id);
          return (
            <div key={tk.id} className="take livetake" data-take={tk.id} data-live-take>
              <div className="take-row" draggable={s.mode === 'edit' && !running && tk.complete} onDragStart={(e) => { e.dataTransfer.setData('application/x-arec-take', tk.id); e.dataTransfer.effectAllowed = 'copy'; }}>
                <div className="stripes"><i style={{ background: '#4f8fd6' }} /></div>
                <div className="tmain">
                  <div className="tl1"><b>{tk.name}</b>{mine?.bad && <span className="badtag" data-live-take-badtag>{t('schlecht')}</span>}{!onTl && tk.complete && <span className="badtag offtl" data-take-off>{t('nicht in der Timeline')}</span>}{running ? <span className="badtag offtl">{t('läuft')}</span> : !tk.complete && <span className="badtag">{t('nicht abgeschlossen')}</span>}{tk.ring && <span className="badtag ringbadge" data-live-take-ring title={t('Ring-Take: wird in Segmenten geschrieben, die ältesten werden gelöscht')}>Ring</span>}<span className="twall">{wall(tk.createdUnix)}</span></div>
                  <div className="tl3" data-live-take-info>{infoLine(tk, d)}</div>
                </div>
                <div className="tacts" onClick={(e) => e.stopPropagation()}>
                  <button className={`mini txt goodbtn ${tk.good ? 'on' : ''}`} data-live-take-good aria-pressed={!!tk.good} disabled={running} title={tk.good ? t('Status „gut“ (schützt Ring-Segmente); Klick nimmt ihn zurück') : t('Als „gut“ markieren (schützt Ring-Segmente)')} onClick={() => void liveCmd.setGood(tk.id, !tk.good)}>{t('gut')}</button>
                  <button className={`mini txt ${mine?.bad ? 'on' : ''}`} data-live-take-bad aria-pressed={!!mine?.bad} disabled={running || !tk.complete} title={mine?.bad ? t('Alle Clips des Takes auf gut setzen') : t('Alle Clips des Takes auf schlecht setzen')} onClick={() => dispatch({ type: 'toggle_bad', takeId: tk.id })}>{t('schlecht')}</button>
                  {onTl && <Btn className="mini txt" data-take-remove locked={s.mode === 'show'} title="Take wieder von der Timeline nehmen (die Aufnahme bleibt in der Bibliothek)" onClick={() => takeRemove(tk.id)}>{t('Entfernen')}</Btn>}
                  <Btn className="mini txt" data-take-insert disabled={running || !tk.complete} locked={s.mode === 'show'} title="An der Cursorposition auf die Timeline einsetzen (oder die Karte auf die Timeline ziehen)" onClick={() => dispatch({ type: 'lib_insert', takeId: tk.id, at: s.recording ? s.cutCursor ?? s.cursor : s.cursor })}>{t('Einsetzen')}</Btn>
                  <Btn className="mini txt danger-t" data-live-take-delete locked={s.mode === 'show'} title="Take endgültig löschen" onClick={() => dispatch({ type: 'confirm_open', confirm: { kind: 'delete_live_take', takeId: tk.id } })}>&times;</Btn>
                </div>
              </div>
            </div>
          );
        })}
      </div>
    </>
  );
}

export function LivePanel({ tab }: { tab: 'library' | 'marker' }) {
  const { state: s, dispatch } = useApp();
  if (tab === 'library') return <LiveTakes s={s} dispatch={dispatch} />;
  return (
    <div className="lib-list" data-live-markers>
      {s.markers.length === 0 && <div className="empty">Keine Marker. Taste M setzt einen Marker am Cursor.</div>}
      {s.markers.map((m) => <MarkerRow key={m.id} m={m} />)}
    </div>
  );
}
