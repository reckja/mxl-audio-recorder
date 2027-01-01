import { useApp } from './ctx';
import { useLive } from './backend/live';
import { t } from './i18n';

const CONN_TXT = { connected: 'verbunden', connecting: 'verbindet …', disconnected: 'getrennt' } as const;
/** Verbindungsstatus zum Backend (Kopfzeile, Live-Modus) */
export function LiveConnBadge() {
  const l = useLive();
  return <span className={`liveconn ${l.conn}`} data-live-conn={l.conn} role="status" title={t(l.conn === 'connected' ? 'Backend verbunden (WebSocket): Zustand und Pegel kommen live vom Backend' : 'Keine Verbindung zum Backend: die Anzeige ist veraltet, die Verbindung wird wieder aufgebaut')}><i className="led" />{t(CONN_TXT[l.conn])}</span>;
}

const gb = (b: number | null) => (b === null ? '–' : b >= 1e12 ? `${(b / 1e12).toFixed(1)} TB` : `${(b / 1e9).toFixed(b >= 1e11 ? 0 : 1)} GB`);

/** Statusleiste im Live-Modus: alles aus dem Backend (Lücken, Schreibpuffer, freier Speicher), nichts simuliert */
export function LiveStatusBar() {
  const { state: s } = useApp();
  const l = useLive();
  const st = l.status;
  const armed = s.tracks.filter((x) => x.armed).length;
  const fill = st ? Math.round(Math.min(1, Math.max(0, st.writeBufferFill)) * 100) : null;
  return (
    <footer className="status" data-live-status>
      <span><i className={`led ${l.conn === 'connected' ? 'ok' : 'bad'}`} />48 kHz</span>
      <span>{t('Scharf')}: <b>{armed}</b> / {s.tracks.length}</span>
      <span data-live-gaps className={l.gapEvents > 0 ? 'warnbuf' : ''} title={t('Lücken (Stille) in den Aufnahmen, Summe aller Eingänge')}>{t('Lücken')}: <b>{l.gapEvents}</b> ({l.gapFrames} {t('Frames')})</span>
      <span data-live-buf className={fill !== null && fill > 70 ? 'warnbuf' : ''} title={t('Füllstand des Schreibpuffers')}>{t('Schreibpuffer')} <b>{fill === null ? '–' : `${fill} %`}</b><i className="bufbar"><i style={{ width: `${fill ?? 0}%` }} /></i></span>
      <span data-live-free title={t('Freier Speicher im Aufnahmeverzeichnis')}>{t('Frei')}: <b>{gb(st?.freeBytes ?? null)}</b></span>
      {l.engine && !l.engine.available && <span className="warnbuf" data-live-engine title={l.engine.error ?? ''}>{t('Aufnahme-Engine nicht verfügbar')}</span>}
      <span className="grow" />
      <span className="dim" data-live-tag>{t('Live-Modus')}{l.version ? ` · aRec ${l.version}` : ''}</span>
    </footer>
  );
}
