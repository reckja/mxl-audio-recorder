import { useState } from 'react';
import { useApp } from './ctx';
import { Modal } from './ui';
import { submitToken, useAuth } from './backend/auth';
import { ListenStatus } from './Listen';
import { fmtDur } from './util';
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
      <ListenStatus />
      {l.ring?.config.on && <span className="ringtag" data-live-ring title={t('Ringaufnahme ist eingeschaltet')}>RING{l.ring.status.windowFrames > 0 ? ` ${fmtDur(l.ring.status.windowFrames / 48000)}` : ''}{l.ring.status.limitExceeded ? ' !' : ''}</span>}
      <span className="grow" />
      <span className="dim" data-live-tag>{t('Live-Modus')}{l.version ? ` · aRec ${l.version}` : ''}</span>
    </footer>
  );
}

/** Token der HTTP-Schnittstelle (API_TOKEN, SPECIFICATION.md 14.1): Passwortfeld, das Token bleibt nur in sessionStorage und wird nie angezeigt */
export function TokenDialog() {
  const a = useAuth();
  const [v, setV] = useState('');
  if (!a.asking) return null;
  const go = () => { if (v.trim()) { submitToken(v); setV(''); } };
  return (
    <Modal title={t('Token erforderlich')} width={440}>
      <div data-token-dialog>
        <p>{t('Das Backend ist mit einem Token geschützt (API_TOKEN). Bitte das Token eingeben; es wird nur für diese Browser-Sitzung gemerkt.')}</p>
        {a.rejected && <div className="note warnnote" data-token-error role="alert">{t('Token fehlt oder wurde abgelehnt. Bitte erneut eingeben.')}</div>}
        <label className="field">{t('Token')}
          <input type="password" data-token-input autoFocus autoComplete="off" spellCheck={false} value={v} onChange={(e) => setV(e.target.value)} onKeyDown={(e) => { e.stopPropagation(); if (e.key === 'Enter') go(); }} />
        </label>
        <div className="modal-actions"><span className="grow" /><button className="btn primary" data-token-ok onClick={go}>{t('Anmelden')}</button></div>
      </div>
    </Modal>
  );
}
