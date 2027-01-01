import { memo, useEffect, useRef, useState, type PointerEvent as RPE, type ReactNode } from 'react';
import { TimelineTrackHeader } from '@/components/audio-ui/timeline';
import { useApp } from './ctx';
import type { Group, Track } from './types';
import { SENDERS, MAX_CONN_CH, formatForCh } from './types';
import { FORMATS, FORMAT_CH, FORMAT_LABEL, type Format } from './types';
import { Btn } from './ui';
import { IChev, IGrip, IHead, IThru } from './Icons';
import { Meter } from './Meter';
import { GROUP_H, METER_W, ROW_SIZES, STRIP_H } from './layout';
import { LOCK_MSG, SWATCHES, sumConn } from './store';
import { isLive } from './backend/live';
import { useMonitor } from './backend/monitor';
import { liveConn, type LiveConn } from './backend/map';
import { SOON_MSG } from './backend/messages';
import { t } from './i18n';

type Grip = (e: RPE, kind: 'track' | 'group', id: string) => void;
interface TProps { tr: Track; group: Group; ranges: [number, number][]; selected: boolean; compact: boolean; height: number; hasClips: boolean; onGrip: Grip; chH: number }

/** Kleine Auswahl am Anker (feste Position), schliesst bei Klick daneben */
function Pop({ x, y, onClose, children, label, h = 260 }: { x: number; y: number; onClose: () => void; children: ReactNode; label: string; h?: number }) {
  const left = Math.min(x, window.innerWidth - 240), top = Math.max(8, Math.min(y, window.innerHeight - h));
  return (
    <>
      <div className="pop-back" onPointerDown={(e) => { e.stopPropagation(); onClose(); }} />
      <div className="minipop" style={{ left, top }} role="menu" aria-label={label} onPointerDown={(e) => e.stopPropagation()}>{children}</div>
    </>
  );
}

/** Farbstreifen: Klick öffnet die Farbauswahl */
function Stripe({ color, kind, name, reset, onPick, className = '' }: { color: string; kind: 'group' | 'track'; name: string; reset?: boolean; onPick: (c: string | undefined) => void; className?: string }) {
  const { state: s, dispatch } = useApp();
  const [at, setAt] = useState<null | { x: number; y: number }>(null);
  const locked = s.mode === 'show';
  return (
    <>
      <div className={`stripe ${kind}stripe ${className}`} data-stripe={kind} style={{ background: color }} role="button" aria-label={`${kind === 'group' ? 'Gruppenfarbe' : 'Spurfarbe'} ${name}`}
        title={locked ? LOCK_MSG : kind === 'group' ? `Gruppenfarbe von „${name}“ ändern` : `Spurfarbe von „${name}“ ändern`}
        onPointerDown={(e) => { e.stopPropagation(); }}
        onClick={(e) => { e.stopPropagation(); if (locked) { dispatch({ type: 'toast', msg: LOCK_MSG }); return; } const r = e.currentTarget.getBoundingClientRect(); setAt({ x: r.right + 4, y: r.top }); }} />
      {at && (
        <Pop x={at.x} y={at.y} onClose={() => setAt(null)} label={kind === 'group' ? 'Gruppenfarbe' : 'Spurfarbe'}>
          <div className="pop-sub">{kind === 'group' ? `Gruppenfarbe – ${name}` : `Spurfarbe – ${name}`}</div>
          <div className="swrow">
            {SWATCHES.map((c) => <button key={c} className={`sw ${color === c ? 'on' : ''}`} data-swatch={c} style={{ background: c }} title={c} onClick={() => { onPick(c); setAt(null); }} />)}
            {reset && <button className="sw none" title="Gruppenfarbe verwenden" onClick={() => { onPick(undefined); setAt(null); }}>&times;</button>}
          </div>
        </Pop>
      )}
    </>
  );
}

/** Name: Einzelklick bearbeitet ihn direkt */
function InlineName({ value, onCommit, className, style, title }: { value: string; onCommit: (v: string) => void; className: string; style?: React.CSSProperties; title: string }) {
  const { state: s, dispatch } = useApp();
  const [edit, setEdit] = useState(false);
  const done = useRef(false);
  if (edit) {
    return (
      <input className={`${className} nameedit`} autoFocus defaultValue={value} aria-label="Name bearbeiten"
        onFocus={(e) => { done.current = false; e.currentTarget.select(); }}
        onPointerDown={(e) => e.stopPropagation()}
        onBlur={(e) => { if (!done.current) { done.current = true; const v = e.target.value.trim(); if (v && v !== value) onCommit(v); } setEdit(false); }}
        onKeyDown={(e) => { e.stopPropagation(); if (e.key === 'Enter') (e.target as HTMLInputElement).blur(); else if (e.key === 'Escape') { done.current = true; setEdit(false); } }} />
    );
  }
  return (
    <span className={`${className} editable`} style={style} title={s.mode === 'show' ? `${value} – ${LOCK_MSG}` : `${value} – ${title}`}
      onPointerDown={(e) => e.stopPropagation()}
      onClick={(e) => { e.stopPropagation(); if (s.mode === 'show') { dispatch({ type: 'toast', msg: LOCK_MSG }); return; } setEdit(true); }}>{value}</span>
  );
}

function FormatBadge({ tr, hasClips }: { tr: Track; hasClips: boolean }) {
  const { state: s, dispatch } = useApp();
  const [at, setAt] = useState<null | { x: number; y: number }>(null);
  const click = (e: React.MouseEvent) => {
    e.stopPropagation();
    if (isLive()) { dispatch({ type: 'toast', msg: 'Das Format folgt der NMOS-Verbindung (IS-05) und wird beim Verbinden festgelegt' }); return; }
    if (s.mode === 'show') { dispatch({ type: 'toast', msg: LOCK_MSG }); return; }
    if (tr.conn) { dispatch({ type: 'toast', msg: 'Format folgt der Verbindung: erst die Verbindung lösen (nichts verbunden)' }); return; }
    if (hasClips) { dispatch({ type: 'toast', msg: 'Format nur bei leeren Spuren änderbar' }); return; }
    const r = e.currentTarget.getBoundingClientRect(); setAt({ x: r.left, y: r.bottom + 3 });
  };
  return (
    <>
      <span className={`fmt f${tr.format.replace(/\./g, '')} fmtbtn`} role="button" data-fmt-badge title={isLive() ? 'Das Format folgt der NMOS-Verbindung (IS-05); ohne Verbindung noch offen' : tr.conn ? 'Format folgt der Verbindung (Eingang verbunden)' : hasClips ? 'Format nur bei leeren Spuren änderbar' : 'Format ändern'} onPointerDown={(e) => e.stopPropagation()} onClick={click}>{isLive() && !tr.be?.format ? '–' : FORMAT_LABEL[tr.format]}</span>
      {at && (
        <Pop x={at.x} y={at.y} onClose={() => setAt(null)} label="Format">
          <div className="pop-sub">Format von „{tr.name}“</div>
          {FORMATS.map((f) => (
            <button key={f} role="menuitemradio" aria-checked={f === tr.format} className={`fmtitem ${f === tr.format ? 'on' : ''}`} onClick={() => { if (f !== tr.format) dispatch({ type: 'update_track', id: tr.id, patch: { format: f as Format } }); setAt(null); }}>
              <b>{FORMAT_LABEL[f]}</b><span>{FORMAT_CH[f].join(' ')}</span>
            </button>
          ))}
        </Pop>
      )}
    </>
  );
}


/** Verbindungsstatus im Spurkopf: grau = nichts verbunden, grün = verbunden (Signal), orange = verbunden, aber kein Signal (simuliert, nach ca. 2 s), rot = scharf, aber nichts verbunden */
export function connState(tr: Track, late: boolean): 'none' | 'armnone' | 'nosig' | 'sig' {
  if (tr.conn === null) return tr.armed ? 'armnone' : 'none';
  return tr.conn?.silent && late ? 'nosig' : 'sig';
}
function useNoSignal(tr: Track) {
  const silent = !tr.be && !!tr.conn?.silent; const [late, setLate] = useState(false);
  useEffect(() => { setLate(false); if (!silent) return; const id = setTimeout(() => setLate(true), 2000); return () => clearTimeout(id); }, [silent, tr.conn?.id]);
  return late;
}
const CSTAT_TXT = { none: 'Nichts verbunden', armnone: 'Scharf, aber nichts verbunden: es wird nichts aufgenommen', nosig: 'Verbunden, aber kein Signal', sig: 'Verbunden, Signal vorhanden' } as const;
const LIVE_TXT: Record<LiveConn, string> = { none: 'Nichts verbunden', armnone: 'Scharf, aber nichts verbunden: es wird nichts aufgenommen', err: 'Fehler an diesem Eingang', pending: 'Verbunden, der Flow ist noch nicht da (wartet)', nosig: 'Verbunden, aber kein Signal', sig: 'Verbunden, Signal vorhanden' };
function ConnStat({ tr, late }: { tr: Track; late: boolean }) {
  if (tr.be) {
    const ls = liveConn(tr.be);
    const txt = ls === 'err' ? `${t(LIVE_TXT.err)}: ${tr.be.live?.lastError}` : LIVE_TXT[ls];
    return <span className={`cstat ${ls}`} data-cstat={ls} data-cstat-for={tr.id} title={txt} role="img" aria-label={txt}>{ls === 'armnone' ? 'scharf · nichts verbunden' : ''}</span>;
  }
  const st = connState(tr, late);
  return <span className={`cstat ${st}`} data-cstat={st} data-cstat-for={tr.id} title={st === 'sig' || st === 'nosig' ? `${CSTAT_TXT[st]} (${tr.conn?.name})` : CSTAT_TXT[st]} role="img" aria-label={CSTAT_TXT[st]}>{st === 'armnone' ? 'scharf · nichts verbunden' : ''}</span>;
}

/** Verbindung des Eingangs: "Verbunden mit" (simulierte IS-05-Verbindung), Spurformat und -name folgen dem Sender */
function ConnChip({ tr }: { tr: Track }) {
  const { state: s, dispatch } = useApp();
  const [at, setAt] = useState<null | { x: number; y: number }>(null);
  const none = tr.conn === null;
  if (tr.be) {
    // Live: verbunden wird per NMOS (IS-05) von aussen; die Spur zeigt das Label des Receivers
    const b = tr.be; const lbl = b.label;
    return <button className={`connchip ${none ? 'none' : ''}`} data-conn={tr.id} data-conn-state={none ? 'none' : 'on'} data-receiver={lbl}
      title={none ? `Nichts verbunden. Per NMOS (IS-05) mit dem Receiver „${lbl}“ verbinden` : `Verbunden (${b.channels} ch), Receiver „${lbl}“. Die Verbindung wird per NMOS (IS-05) geändert`}
      onPointerDown={(e) => e.stopPropagation()} onClick={(e) => { e.stopPropagation(); dispatch({ type: 'toast', msg: `Verbinden per NMOS (IS-05): Receiver „${lbl}“`, ms: 5000 }); }}>{none ? `NMOS: ${lbl}` : `⇢ ${b.channels} ch · ${lbl}`}</button>;
  }
  const click = (e: React.MouseEvent) => {
    e.stopPropagation();
    if (s.mode === 'show') { dispatch({ type: 'toast', msg: LOCK_MSG }); return; }
    if (s.recording?.trackIds.includes(tr.id)) { dispatch({ type: 'toast', msg: 'Spur nimmt auf: Verbindung kann jetzt nicht geändert werden' }); return; }
    if (tr.armed) { dispatch({ type: 'toast', msg: 'Spur ist scharf: Verbindung erst nach dem Entschärfen ändern' }); return; }
    const r = e.currentTarget.getBoundingClientRect(); setAt({ x: Math.min(r.left, window.innerWidth - 340), y: r.bottom + 3 });
  };
  const others = sumConn(s, tr.id);
  return (
    <>
      <button className={`connchip ${none ? 'none' : ''}`} data-conn={tr.id} data-conn-state={none ? 'none' : 'on'} title={none ? 'Nichts verbunden: Klick wählt einen Sender (Edit-Mode, Spur nicht scharf)' : `Verbunden mit ${tr.conn?.name} (${tr.conn?.ch} ch). Klick: Verbindung ändern`}
        onPointerDown={(e) => e.stopPropagation()} onClick={click}>{none ? 'nichts verbunden' : `⇢ ${tr.conn?.name} · ${tr.conn?.ch} ch`}</button>
      {at && (
        <Pop x={at.x} y={at.y} h={440} onClose={() => setAt(null)} label="Verbunden mit">
          <div className="pop-sub" data-conn-pop>{`Verbunden mit (Eingang ${tr.input}) · Summe verbundener Kanäle max. ${MAX_CONN_CH}`}</div>
          <button role="menuitemradio" aria-checked={none} className={`fmtitem ${none ? 'on' : ''}`} data-conn-opt="none" onClick={() => { dispatch({ type: 'connect_input', trackId: tr.id, sender: null }); setAt(null); }}><b>nichts verbunden</b><span>Format bleibt, manuell änderbar</span></button>
          {SENDERS.map((sd) => (
            <button key={sd.id} role="menuitemradio" aria-checked={tr.conn?.id === sd.id} className={`fmtitem ${tr.conn?.id === sd.id ? 'on' : ''} ${others + sd.ch > MAX_CONN_CH ? 'toomany' : ''}`} data-conn-opt={sd.id} onClick={() => { dispatch({ type: 'connect_input', trackId: tr.id, sender: sd }); setAt(null); }}>
              <b>{`${sd.name} · ${sd.ch} ch`}</b><span>{`${FORMAT_LABEL[formatForCh(sd.ch)]}${others + sd.ch > MAX_CONN_CH ? ' · zu viele Kanäle' : ''}`}</span>
            </button>
          ))}
        </Pop>
      )}
    </>
  );
}

const keysOf = (tr: Track) => FORMAT_CH[tr.format].map((_, i) => `${tr.id}~${i}`);

/** Kopf einer Spur: audio-ui TimelineTrackHeader (klebt links beim Scrollen) mit unseren Schaltern und dem audio-ui-Meter */
export const TrackHeader = memo(function TrackHeader({ tr, group, ranges, selected, compact, height, hasClips, onGrip }: TProps) {
  const { state: s, dispatch } = useApp();
  const color = tr.color ?? group.color;
  const late = useNoSignal(tr);
  const n = FORMAT_CH[tr.format].length;
  const multi = n > 1;
  const listening = keysOf(tr).every((k) => k in s.listen);
  const mon = useMonitor();
  const live = !!tr.be;
  const bad = live ? mon.state === 'error' || mon.state === 'waiting' : s.settings.whep === '404' || s.settings.whep === '503';
  const tl = tr.be?.thruLive;
  const thruState = !live ? undefined : tl?.lastError ? 'err' : tl?.active ? 'active' : tr.thru ? 'on' : 'off';
  const armNone = live ? liveConn(tr.be!) === 'armnone' : tr.armed && tr.conn === null;
  const buttons = (
    <div className="hbtns">
      <Btn className={`tb arm ${tr.armed ? 'on' : ''}`} data-learn={`arm_track:${tr.id}`} title="Aufnahme scharf schalten" onClick={() => dispatch({ type: 'track_flag', id: tr.id, flag: 'armed' })}>R</Btn>
      <Btn soon={live} className={`tb mute ${tr.mute ? 'on' : ''}`} data-learn={`mute_track:${tr.id}`} title="Stumm (Mute)" onClick={() => dispatch({ type: 'track_flag', id: tr.id, flag: 'mute' })}>M</Btn>
      <Btn soon={live} className={`tb solo ${tr.solo ? 'on' : ''}`} data-learn={`solo_track:${tr.id}`} title="Solo" onClick={() => dispatch({ type: 'track_flag', id: tr.id, flag: 'solo' })}>S</Btn>
      <button className={`tb thru ${tr.thru ? 'on' : ''} ${thruState === 'err' ? 'thruerr' : ''}`} data-thru={tr.id} data-thru-state={thruState} data-learn={`thru_track:${tr.id}`} aria-pressed={tr.thru} title={live ? (tl?.lastError ? `Durchschleifen: Fehler am Ausgang: ${tl.lastError}` : tr.thru ? (tl?.active ? 'Durchschleifen an: der Ausgang wird geschrieben (scharf und verbunden). Immer bedienbar.' : 'Durchschleifen an: wirkt, sobald die Spur scharf und verbunden ist. Immer bedienbar.') : 'Durchschleifen aus: der Ausgang dieser Spur bleibt still. Immer bedienbar.') : tr.thru ? 'Durchschleifen an: bei scharfer Spur geht der Eingang auf den Sender dieser Spur (beim Abspielen kommt das Aufgenommene). Immer bedienbar.' : 'Durchschleifen aus: der Sender dieser Spur bleibt still, bis abgespielt wird'} onPointerDown={(e) => e.stopPropagation()} onClick={(e) => { e.stopPropagation(); dispatch({ type: 'track_flag', id: tr.id, flag: 'thru' }); }}><IThru size={13} /></button>
      <button className={`tb mon ${listening ? 'on' : ''} ${bad ? 'notready' : ''}`} data-listen={tr.id} data-learn={`listen_track:${tr.id}`} title={live ? (bad ? `${t('Mithören nicht bereit')}` : 'Mithören: Spur zur Kanalwahl hinzufügen') : bad ? 'Mithören nicht bereit (Test: WHEP ' + s.settings.whep + ')' : 'Mithören: Spur zur Kanalwahl hinzufügen'} onClick={(e) => { e.stopPropagation(); dispatch({ type: 'listen_toggle', keys: keysOf(tr) }); }}><IHead size={13} /></button>
      {live && <button className="tb del" data-live-delete={tr.id} title="Spur löschen (entfernt den Eingang und seinen NMOS-Receiver)" onPointerDown={(e) => e.stopPropagation()} onClick={(e) => { e.stopPropagation(); dispatch({ type: 'confirm_open', confirm: { kind: 'delete_input', id: tr.id } }); }}>&times;</button>}
      {!compact && <ConnChip tr={tr} />}
    </div>
  );
  const strip = compact;
  const barW = Math.max(5, Math.min(14, Math.floor((METER_W - 12 - (n - 1)) / n)));
  return (
    <TimelineTrackHeader
      className={`rh track ${height <= 44 ? 'tight' : ''} ${strip ? 'compactrow' : ''} ${selected ? 'sel' : ''} ${tr.armed ? 'armed' : ''}`}
      style={{ height }} data-track-id={tr.id}
      onPointerDown={(e) => dispatch({ type: 'select_track', id: tr.id, shift: e.shiftKey, additive: e.metaKey || e.ctrlKey })}>
      <Stripe kind="group" color={group.color} name={group.name} className="gs" onPick={(c) => c && dispatch({ type: 'update_group', id: group.id, patch: { color: c } })} />
      <Stripe kind="track" color={color} name={tr.name} reset={!!tr.color} onPick={(c) => dispatch({ type: 'update_track', id: tr.id, patch: { color: c } })} />
      <div className={`hmain ${strip ? 'compact' : ''} ${armNone ? 'armnone' : ''}`} data-armnone={armNone ? '' : undefined}>
        <div className="hl1">
          <span className="grip" title="Spur verschieben oder in eine Gruppe ziehen" onPointerDown={(e) => { e.stopPropagation(); onGrip(e, 'track', tr.id); }}><IGrip size={12} /></span>
          {multi ? (
            <button className="chev" title={tr.expanded ? 'Kanäle einklappen' : 'Kanäle ausklappen'} onClick={(e) => { e.stopPropagation(); dispatch({ type: 'track_flag', id: tr.id, flag: 'expanded' }); }} onPointerDown={(e) => e.stopPropagation()}><IChev open={tr.expanded} /></button>
          ) : <span className="chev-sp" />}
          <InlineName value={tr.name} className="tname" title="Klicken, um den Namen zu ändern" onCommit={(v) => dispatch({ type: 'update_track', id: tr.id, patch: { name: v } })} />
          <FormatBadge tr={tr} hasClips={hasClips} />
          <ConnStat tr={tr} late={late} />
          {strip && buttons}
        </div>
        {!strip && buttons}
      </div>
      {!strip && (
        <div className="hmeter">
          <Meter n={n} kind={tr.kind} seedKey={tr.id} armed={tr.armed} live={live} dead={tr.conn === null || !!tr.conn?.silent} ranges={ranges} height={height - 6} barW={barW} />
        </div>
      )}
    </TimelineTrackHeader>
  );
});

export const ChanHeader = memo(function ChanHeader({ tr, group, ch, ranges, chH }: { tr: Track; group: Group; ch: number; ranges: [number, number][]; chH: number }) {
  const { state: s, dispatch } = useApp();
  const color = tr.color ?? group.color;
  const key = `${tr.id}~${ch}`;
  const mon = useMonitor();
  const bad = tr.be ? mon.state === 'error' || mon.state === 'waiting' : s.settings.whep === '404' || s.settings.whep === '503';
  return (
    <TimelineTrackHeader className="rh chan" style={{ height: chH }}>
      <div className="stripe gs" style={{ background: group.color, opacity: 0.55 }} />
      <div className="stripe" style={{ background: color, opacity: 0.55 }} />
      <div className="hmain chanmain">
        <span className="chname">{FORMAT_CH[tr.format][ch]}</span>
        <span className="chinfo">{tr.name}</span>
        <button className={`tb mon sm ${key in s.listen ? 'on' : ''} ${bad ? 'notready' : ''}`} data-listen={key} title={tr.be ? (bad ? t('Mithören nicht bereit') : `Kanal ${FORMAT_CH[tr.format][ch]} mithören`) : s.settings.whep === '404' || s.settings.whep === '503' ? 'Mithören nicht bereit (Test: WHEP ' + s.settings.whep + ')' : `Kanal ${FORMAT_CH[tr.format][ch]} mithören`} onPointerDown={(e) => e.stopPropagation()} onClick={() => dispatch({ type: 'listen_toggle', keys: [key] })}><IHead size={11} /></button>
      </div>
      <div className="hmeter"><Meter n={1} chIdx={[ch]} kind={tr.kind} seedKey={tr.id} armed={tr.armed} live={!!tr.be} dead={tr.conn === null || !!tr.conn?.silent} ranges={ranges} height={chH - 4} barW={12} /></div>
    </TimelineTrackHeader>
  );
});

export const GroupHeader = memo(function GroupHeader({ g, members, onGrip }: { g: Group; members: Track[]; onGrip: Grip }) {
  const { state: s, dispatch } = useApp();
  const allArmed = members.length > 0 && members.every((t) => t.armed);
  const some = members.some((t) => t.armed);
  const nConn = members.filter((t) => t.conn !== null).length; const nSil = members.filter((t) => t.conn?.silent).length; const nArmNone = members.filter((t) => (t.be ? liveConn(t.be) === 'armnone' : t.armed && t.conn === null)).length;
  const live = members.some((t) => !!t.be);
  const keys = members.flatMap(keysOf);
  const mon = useMonitor();
  const listening = keys.length > 0 && keys.every((k) => k in s.listen);
  return (
    <TimelineTrackHeader className="rh group" style={{ height: GROUP_H }}>
      <Stripe kind="group" color={g.color} name={g.name} onPick={(c) => c && dispatch({ type: 'update_group', id: g.id, patch: { color: c } })} />
      <span className="grip" title="Gruppe verschieben (ziehen)" onPointerDown={(e) => { e.stopPropagation(); onGrip(e, 'group', g.id); }}><IGrip size={12} /></span>
      <button className="chev" title={g.collapsed ? 'Gruppe aufklappen' : 'Gruppe einklappen'} onClick={() => dispatch({ type: 'group_flag', id: g.id, flag: 'collapsed' })}><IChev open={!g.collapsed} /></button>
      <InlineName value={g.name} className="gname" style={{ color: `color-mix(in srgb, ${g.color} 62%, #fff)` }} title="Klicken, um den Gruppennamen zu ändern" onCommit={(v) => dispatch({ type: 'update_group', id: g.id, patch: { name: v } })} />
      <span className="gcount">{members.length} Spuren</span>
      <span className={`gconn ${nArmNone > 0 ? 'warn' : ''}`} data-gconn title={`${nConn} von ${members.length} Spuren verbunden${nSil ? `, ${nSil} ohne Signal` : ''}${nArmNone ? `, ${nArmNone} scharf ohne Verbindung` : ''}`}>{`${nConn}/${members.length} verbunden${nSil ? ` · ${nSil} ohne Signal` : ''}`}</span>
      <div className="hbtns right">
        <Btn className={`tb arm ${allArmed ? 'on' : some ? 'part' : ''}`} data-learn={`arm_group:${g.id}`} title="Alle Spuren der Gruppe scharf schalten" onClick={() => dispatch({ type: 'group_flag', id: g.id, flag: 'armed' })}>R</Btn>
        <Btn soon={live} className={`tb mute ${members.length && members.every((t) => t.mute) ? 'on' : ''}`} data-learn={`mute_group:${g.id}`} title="Gruppe stumm" onClick={() => dispatch({ type: 'group_flag', id: g.id, flag: 'mute' })}>M</Btn>
        <Btn soon={live} className={`tb solo ${members.length && members.every((t) => t.solo) ? 'on' : ''}`} data-learn={`solo_group:${g.id}`} title="Gruppe solo" onClick={() => dispatch({ type: 'group_flag', id: g.id, flag: 'solo' })}>S</Btn>
        <button className={`tb mon ${listening ? 'on' : ''} ${(live ? mon.state === 'error' || mon.state === 'waiting' : s.settings.whep === '404' || s.settings.whep === '503') ? 'notready' : ''}`} data-listen={g.id} data-learn={`listen_group:${g.id}`} title={live ? 'Mithören: Gruppe zur Kanalwahl hinzufügen' : s.settings.whep === '404' || s.settings.whep === '503' ? 'Mithören nicht bereit (Test: WHEP ' + s.settings.whep + ')' : 'Mithören: Gruppe zur Kanalwahl hinzufügen'} onClick={() => dispatch({ type: 'listen_toggle', keys })}><IHead size={13} /></button>
      </div>
    </TimelineTrackHeader>
  );
});
export { STRIP_H, ROW_SIZES };
