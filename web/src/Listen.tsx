import { useApp } from './ctx';
import { FORMAT_CH } from './types';
import { isClipped, resetClip, useClipVersion } from './Meter';
import { downmixGain, gainText, needsDownmix } from './downmix';
import { IHead } from './Icons';
import { getLang, t } from './i18n';
import { isLive } from './backend/live';
import { useMonitor, type MonSnap } from './backend/monitor';
import { SOON_MSG } from './backend/messages';

/** Zustand des Mithörens im Live-Modus als Text: kurz (Statuszeile) und ausführlich (Tooltip) */
export function monText(m: MonSnap): { short: string; long: string; bad: boolean } {
  if (m.state === 'waiting') return { short: 'Hören nicht bereit: Strom noch nicht da', long: 'Hören nicht bereit: der Strom ist noch nicht da (WHEP 404), die Oberfläche versucht es weiter', bad: true };
  if (m.state === 'error') {
    if (m.code === '503') return { short: 'Mithören nicht bereit', long: 'Mithören nicht bereit: MediaMTX ist nicht erreichbar oder nicht eingerichtet (WHEP 503), die Oberfläche versucht es weiter', bad: true };
    if (m.code === 'network') return { short: 'Backend nicht erreichbar', long: 'Backend nicht erreichbar', bad: true };
    if (m.code === 'connection') return { short: 'Mithören unterbrochen', long: m.detail ?? 'Die WebRTC-Verbindung ist ausgefallen, sie wird neu aufgebaut', bad: true };
    return { short: 'Mithören nicht bereit', long: 'Mithören nicht bereit: die Verbindung zum Hörstrom ist fehlgeschlagen', bad: true };
  }
  if (m.state === 'starting' || m.state === 'connecting') return { short: 'verbindet …', long: m.detail ? `Der Hörstrom startet: ${m.detail}` : 'Der Hörstrom wird aufgebaut', bad: false };
  return { short: '', long: '', bad: false };
}
const MODE_TXT = { mono: 'Mono, beide Ohren', stereo: 'Stereo, direkt', downmix: 'Downmix auf Stereo (BS.775)', channel: 'Einzelkanal, Mono-Summe auf beide Ohren' } as const;

const splitKey = (key: string) => { const [tid, ch] = key.split('~'); return { tid, ch: Number(ch) }; };
/** Wird für die gewählten Kanäle heruntergemischt (Format ab 3.0)? */
export function useDownmix() {
  const { state: s } = useApp();
  const keys = Object.keys(s.listen);
  return keys.some((k) => { const tr = s.tracks.find((x) => x.id === splitKey(k).tid); return tr && needsDownmix(tr.format); });
}

/** Statuszeile: "Mithören: n Kanäle" bzw. Hinweis auf Vorschau / nicht bereit (Test-Auswahl im Menü) */
export function ListenStatus() {
  const { state: s, dispatch } = useApp();
  const n = Object.keys(s.listen).length;
  const live = isLive(); const mon = useMonitor(); const mt = monText(mon);
  const w = live ? 'off' : s.settings.whep;
  const bad = live ? mt.bad : w === '404' || w === '503';
  const dmDemo = useDownmix(); const dm = live ? mon.downmix && n > 0 : dmDemo;
  return (
    <button className={`listenstat ${bad ? 'bad' : n ? 'on' : ''}`} data-listen-status data-listen-state={live ? (n ? mon.state : 'off') : undefined} title={live && mt.long ? mt.long : t('Mithören öffnen')} onClick={() => dispatch({ type: 'set', patch: { dialog: s.dialog === 'listen' ? null : 'listen' } })}>
      <i className="led" /><IHead size={12} />{live && bad ? t(mt.short) : bad ? `${t('Mithören nicht bereit')} (WHEP ${w}, Test)` : `${t('Mithören')}: ${n} ${getLang() === 'en' ? (n === 1 ? 'channel' : 'channels') : n === 1 ? 'Kanal' : 'Kanäle'}`}
      {live && n > 0 && !bad && mt.short && <em className="preview">{t(mt.short)}</em>}
      {!live && !bad && w === 'off' && <em className="preview">{t('noch nicht aktiv (Vorschau)')}</em>}
      {dm && <em className="dmtag" data-downmix-tag>{t('Downmix Stereo BS.775')}</em>}
    </button>
  );
}

const nameOf = (s: ReturnType<typeof useApp>['state'], key: string) => {
  const { tid, ch } = splitKey(key); const tr = s.tracks.find((x) => x.id === tid);
  if (!tr) return key;
  return FORMAT_CH[tr.format].length > 1 ? `${tr.name} · ${FORMAT_CH[tr.format][ch]}` : tr.name;
};

/** Mithören: Anzeige der gewählten Kanäle und des Downmix. Nur Kanalwahl (Kopfhörer-Knöpfe), kein Pegel und kein Panorama je Kanal: das macht der Mixer. */
export function ListenDialog() {
  const { state: s, dispatch } = useApp();
  useClipVersion();
  const keys = Object.keys(s.listen);
  const live = isLive(); const mon = useMonitor(); const mt = monText(mon);
  const w = live ? 'ok' : s.settings.whep;
  const close = () => dispatch({ type: 'set', patch: { dialog: null } });
  const dm0 = useDownmix(); const dm = live ? mon.downmix && keys.length > 0 : dm0;
  return (
    <>
      <div className="pop-back" onPointerDown={close} />
      <div className="listenpop" role="dialog" aria-label={t('Mithören')}>
        <div className="pop-title"><span><IHead size={14} /> {t('Mithören')}</span> <button className="mini txt" onClick={close}>{t('Schließen')}</button></div>
        <div className="seg small" role="group" aria-label="Quelle">
          <button className={s.listenSrc === 'live' ? 'on' : ''} onClick={() => dispatch({ type: 'set', patch: { listenSrc: 'live' } })}>{t('Live-Eingang')}</button>
          <button className={`${s.listenSrc === 'rec' && !live ? 'on' : ''} ${live ? 'soon' : ''}`} data-listen-src="rec" title={live ? SOON_MSG : undefined} onClick={() => (live ? dispatch({ type: 'toast', msg: t('Noch nicht am Backend: folgt in einer späteren Version') }) : dispatch({ type: 'set', patch: { listenSrc: 'rec' } }))}>{t('Aufnahme')}</button>
        </div>
        {live && mt.bad && <div className="note warnnote" data-listen-problem>{t(mt.long)}</div>}
        {w === 'off' && <div className="note" data-listen-preview>{t('Mithören ist noch nicht aktiv (Vorschau): die Auswahl lässt sich bedienen, es kommt kein Ton.')}</div>}
        {(w === '404' || w === '503') && <div className="note warnnote">{t('Mithören nicht bereit')}: {w === '404' ? t('Strom noch nicht da (WHEP 404)') : t('Server nicht erreichbar (WHEP 503)')} ({t('Test aus dem Menü')}). {t('Pegel laufen weiter über den simulierten WebSocket.')}</div>}
        <div className="dmbox" data-downmix-box>
          <b>{t('Downmix')}</b>: {dm ? t('Kanäle ab 3.0 werden fürs Mithören auf Stereo gemischt (ITU-R BS.775): Center und Surrounds −3 dB, Höhenkanäle −6 dB, LFE weggelassen.') : t('Keine Kanäle ab 3.0 gewählt: kein Downmix nötig.')}
          <div className="dim small">{t('Nur fürs Mithören. Die Aufnahme bleibt diskret, die Meter zeigen die einzelnen Kanäle. Pegel und Panorama stellt der Mixer ein, nicht der Recorder.')}</div>
        </div>
        <div className="lbody">
          {keys.length === 0 && <div className="empty">{t('Keine Kanäle gewählt. Der Kopfhörer-Knopf einer Spur, Gruppe oder eines Kanals legt sie hierher.')}</div>}
          {keys.map((k) => {
            const { tid, ch } = splitKey(k); const tr = s.tracks.find((x) => x.id === tid);
            const g = tr ? downmixGain(tr.format, FORMAT_CH[tr.format][ch]) : [0, 0] as [number, number];
            return (
              <div className="lrow" key={k} data-listen-row={k}>
                <span className="lname" title={nameOf(s, k)}>{nameOf(s, k)}</span>
                <span className="lmix dim" data-dm-coef>{tr && needsDownmix(tr.format) ? gainText(g) : tr?.format === 'mono' ? t('Mitte (beide Ohren)') : tr?.format === 'stereo' ? t('direkt') : ''}</span>
                <i className={`cliprow-led ${isClipped(k) ? 'on' : ''}`} title="Clip-Anzeige – Klick setzt zurück" onClick={() => resetClip(k)} />
                <button className="mini txt" title={t('Aus dem Mithören nehmen')} onClick={() => dispatch({ type: 'listen_toggle', keys: [k] })}>&times;</button>
              </div>
            );
          })}
        </div>
        {live && mon.selection.length > 0 && (
          <div className="lbody" data-monitor-sels>
            <div className="dim small">{t('Mischung im Backend')}</div>
            {mon.selection.map((x) => {
              const tr = s.tracks.find((y) => y.id === x.input);
              return (
                <div className="lrow" key={`${x.input}~${x.channel ?? ''}`} data-monitor-sel={x.channel ? `${x.input}~${x.channel}` : x.input}>
                  <span className="lname">{`${tr?.name ?? x.input}${x.channel ? ` · ${t('Kanal')} ${x.channel}` : ''}`}</span>
                  <span className="lmix dim">{t(MODE_TXT[x.mode])}{x.connected ? '' : ` · ${t('nicht verbunden (Stille)')}`}</span>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </>
  );
}
