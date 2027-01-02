import { useState } from 'react';
import type { Marker } from './types';
import { useApp } from './ctx';
import { Btn } from './ui';
import { IChev, IFlag } from './Icons';
import { BAD_COLOR, clipBad } from './store';
import { t as tr } from './i18n';
import { clamp } from './util';
import { FORMAT_LABEL } from './types';
import { fmtHMS, fmtTb } from './util';
import { getLang } from './i18n';
import { isLive, useLive } from './backend/live';
import { LivePanel } from './LiveLibrary';

export function Library() {
  const { state: s, dispatch } = useApp();
  const live = isLive(); const lv = useLive();
  const [open, setOpen] = useState<Record<string, boolean>>({});
  const gById = new Map(s.groups.map((g) => [g.id, g]));
  const dir = s.libNewestFirst ? -1 : 1;
  // Clip-Status je Take: gut/schlecht pro Clip übersteuert den Take-Status
  const stat = (tk: typeof s.takes[number]) => {
    const cl = s.clips.filter((c) => c.takeId === tk.id);
    if (!cl.length) return { n: 0, good: tk.bad ? 0 : 0, bad: tk.bad, mixed: false, allBad: tk.bad };
    const good = cl.filter((c) => !clipBad(s, c)).length;
    return { n: cl.length, good, bad: good === 0, mixed: good > 0 && good < cl.length, allBad: good === 0 };
  };
  const takes = [...s.takes].sort((a, b) => dir * (a.seq - b.seq)).filter((t) => (!s.hideBad || !stat(t).allBad) && t.groupIds.some((g) => !s.libHiddenGroups.includes(g)));
  const st = s.settings; const open_ = st.panelOpen;
  const toggleGroup = (id: string) => dispatch({ type: 'set', patch: { libHiddenGroups: s.libHiddenGroups.includes(id) ? s.libHiddenGroups.filter((x) => x !== id) : [...s.libHiddenGroups, id] } });
  const grip = (e: React.PointerEvent) => {
    e.preventDefault(); const x0 = e.clientX, w0 = st.panelW;
    const mv = (m: PointerEvent) => dispatch({ type: 'set_settings', patch: { panelW: clamp(Math.round(w0 - (m.clientX - x0)), 240, Math.min(640, Math.round(window.innerWidth * 0.4))) } });
    const up = () => { window.removeEventListener('pointermove', mv); window.removeEventListener('pointerup', up); };
    window.addEventListener('pointermove', mv); window.addEventListener('pointerup', up);
  };
  if (!open_) {
    return (
      <aside className="library collapsed" data-panel="closed" style={{ width: 34 }}>
        <button className="panelbtn" data-panel-toggle title={tr('Seitenpanel öffnen')} onClick={() => dispatch({ type: 'set_settings', patch: { panelOpen: true } })}>&laquo;</button>
        <span className="vlabel" onClick={() => dispatch({ type: 'set_settings', patch: { panelOpen: true } })}>Library · Marker</span>
      </aside>
    );
  }
  return (
    <aside className={`library ${st.panelPinned ? '' : 'float'}`} data-panel="open" data-pinned={st.panelPinned ? '' : undefined} style={{ width: Math.min(st.panelW, Math.round(window.innerWidth * 0.4)) }}>
      <div className="panelgrip" data-panel-grip role="separator" aria-label="Breite des Seitenpanels" title="Ziehen: Breite ändern" onPointerDown={grip} />
      <div className="panelbar">
        <button className={`panelbtn pin ${st.panelPinned ? 'on' : ''}`} data-panel-pin aria-pressed={st.panelPinned} title={st.panelPinned ? 'Angepinnt: das Panel dockt an, die Timeline wird schmaler (Klick: als Overlay schweben lassen)' : 'Anpinnen: das Panel dockt an, statt die Timeline zu überdecken'} onClick={() => dispatch({ type: 'set_settings', patch: { panelPinned: !st.panelPinned } })}>{st.panelPinned ? tr('angepinnt') : tr('anpinnen')}</button>
        <span className="grow" />
        <button className="panelbtn" data-panel-toggle title={tr('Seitenpanel einklappen')} onClick={() => dispatch({ type: 'set_settings', patch: { panelOpen: false } })}>&raquo;</button>
      </div>
      <div className="tabs">
        <button className={s.panelTab === 'library' ? 'on' : ''} onClick={() => dispatch({ type: 'set', patch: { panelTab: 'library' } })}>{tr('Library')} <em>{live ? lv.takes.length : s.takes.length}</em></button>
        <button className={s.panelTab === 'marker' ? 'on' : ''} onClick={() => dispatch({ type: 'set', patch: { panelTab: 'marker' } })}>Marker <em>{s.markers.length}</em></button>
      </div>
      {live ? <LivePanel tab={s.panelTab} /> : s.panelTab === 'library' ? (
        <>
          <div className="lib-filter">
            <button className="btn sm sortbtn" data-sort={s.libNewestFirst ? 'newest' : 'oldest'} aria-label="Sortierung nach Aufnahmezeit" title="Sortierung nach Aufnahmezeit umschalten (verändert keine Aufnahme, auch im Show-Mode bedienbar)"
              onClick={() => dispatch({ type: 'set', patch: { libNewestFirst: !s.libNewestFirst } })}>
              <span className="arrow">{s.libNewestFirst ? '↑' : '↓'}</span> {tr('Sortierung')}: {s.libNewestFirst ? tr('Neueste oben') : tr('Älteste oben')}
            </button>
            <div className="chips">
              {s.groups.map((g) => {
                const off = s.libHiddenGroups.includes(g.id);
                return <button key={g.id} className={`chip ${off ? 'off' : ''}`} style={{ ['--c' as string]: g.color }} onClick={() => toggleGroup(g.id)} title={off ? 'Gruppe einblenden' : 'Gruppe ausblenden'}><i />{g.name}</button>;
              })}
            </div>
            <label className="switch"><input type="checkbox" checked={s.hideBad} onChange={(e) => dispatch({ type: 'set', patch: { hideBad: e.target.checked } })} /><span className="sw-track"><span className="sw-knob" /></span> {tr('Bad Takes ausblenden')}</label>
          </div>
          <div className="lib-list">
            {takes.length === 0 && <div className="empty">Keine Takes f&uuml;r diesen Filter.</div>}
            {takes.map((t) => {
              const groups = t.groupIds.map((id) => gById.get(id)!).filter(Boolean);
              const isOpen = !!open[t.id];
              const sx = stat(t);
              const onTl = s.clips.some((c) => c.takeId === t.id);
              return (
                <div key={t.id} className={`take ${sx.allBad ? 'bad' : ''} ${sx.mixed ? 'mixed' : ''}`} data-take={t.id}>
                  <div className="take-row" draggable={s.mode === 'edit'} onDragStart={(e) => { e.dataTransfer.setData('application/x-arec-take', t.id); e.dataTransfer.effectAllowed = 'copy'; }} onClick={() => dispatch({ type: 'goto', t: t.start, now: performance.now() })} title="Klick: Timeline zu diesem Take springen">
                    <div className="stripes">{groups.map((g) => <i key={g.id} style={{ background: sx.allBad ? BAD_COLOR : g.color }} />)}</div>
                    <div className="tmain">
                      <div className="tl1"><b>{t.name}</b>{sx.mixed ? <span className="badtag mixedtag" data-take-mixed>{tr('gemischt')} ({sx.good} {getLang() === 'en' ? 'of' : 'von'} {sx.n} {tr('gut')})</span> : sx.allBad && <span className="badtag">{tr('schlecht')}</span>}{!onTl && <span className="badtag offtl" data-take-off>{tr('nicht in der Timeline')}</span>}<span className="twall">{t.wall}</span></div>
                      <div className="tl2">{t.note || <span className="dim">ohne Notiz</span>}</div>
                      <div className="tl3">{fmtHMS(t.start, false)} &middot; {(t.dur - (t.trimmed ?? 0)).toFixed(1)} s &middot; {t.trackIds.length} {t.trackIds.length === 1 ? 'Spur' : 'Spuren'}{t.trimmed ? ' · Anfang überschrieben' : ''}</div>
                    </div>
                    <div className="tacts" onClick={(e) => e.stopPropagation()}>
                      <button className="mini" title="Nach Gruppen aufklappen" onClick={() => setOpen({ ...open, [t.id]: !isOpen })}><IChev open={isOpen} /></button>
                      <button className="mini txt" title={sx.allBad ? 'Alle Clips des Takes auf gut setzen' : 'Alle Clips des Takes auf schlecht setzen'} onClick={() => dispatch({ type: 'toggle_bad', takeId: t.id })}>{sx.allBad ? tr('gut') : tr('schlecht')}</button>
                      <Btn className="mini txt" data-take-insert locked={s.mode === 'show'} title="An der Cursorposition auf die Timeline einsetzen (oder die Karte auf die Timeline ziehen)" onClick={() => dispatch({ type: 'lib_insert', takeId: t.id, at: s.cursor })}>{tr('Einsetzen')}</Btn>
                      <Btn className="mini txt danger-t" title="Take löschen" locked={s.mode === 'show'} onClick={() => dispatch({ type: 'confirm_open', confirm: { kind: 'delete_take', takeId: t.id } })}>&times;</Btn>
                    </div>
                  </div>
                  {isOpen && (
                    <div className="take-groups">
                      {groups.map((g) => {
                        const trs = s.tracks.filter((x) => t.trackIds.includes(x.id) && x.groupId === g.id);
                        return (
                          <div key={g.id} className="tg">
                            <i style={{ background: t.bad ? BAD_COLOR : g.color }} />
                            <span className="tgname">{g.name}</span>
                            <span className="tgtr">{trs.map((x) => `${x.name}${x.format !== 'mono' ? ' (' + FORMAT_LABEL[x.format] + ')' : ''}`).join(', ')}</span>
                          </div>
                        );
                      })}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </>
      ) : (
        <div className="lib-list">
          {s.markers.length === 0 && <div className="empty">Keine Marker. Taste M setzt einen Marker am Cursor.</div>}
          {s.markers.map((m) => <MarkerRow key={m.id} m={m} />)}
        </div>
      )}
    </aside>
  );
}

export function MarkerRow({ m }: { m: Marker }) {
  const { state: s, dispatch } = useApp();
  const [edit, setEdit] = useState(false);
  const locked = s.mode === 'show';
  return (
    <div className={`mrow ${s.selMarker === m.id ? 'sel' : ''}`} data-marker-row={m.id} onClick={() => { dispatch({ type: 'select_marker', id: m.id }); dispatch({ type: 'goto', t: m.t, now: performance.now() }); }}>
      <IFlag size={13} /><span className="mt" data-marker-time title={fmtTb(m.t, s.timebase)}>{s.timebase === 'mxl' ? fmtTb(m.t, s.timebase) : fmtTb(m.t, s.timebase).replace(/\.\d+$/, '')}</span>
      {edit ? (
        <input className="mname" autoFocus defaultValue={m.name} onClick={(e) => e.stopPropagation()} onFocus={(e) => e.currentTarget.select()}
          onBlur={(e) => { dispatch({ type: 'rename_marker', id: m.id, name: e.target.value }); setEdit(false); }}
          onKeyDown={(e) => { e.stopPropagation(); if (e.key === 'Enter') (e.target as HTMLInputElement).blur(); else if (e.key === 'Escape') setEdit(false); }} />
      ) : <span className="mn" title="Doppelklick: umbenennen" onDoubleClick={(e) => { e.stopPropagation(); setEdit(true); }}>{m.name}</span>}
      <button className="mini txt" title="Marker umbenennen" data-marker-rename onClick={(e) => { e.stopPropagation(); setEdit(true); }}>&#9998;</button>
      <Btn className="mini txt danger-t" data-marker-delete locked={locked} title="Marker löschen (Entf)" onClick={(e) => { e.stopPropagation(); dispatch({ type: 'del_marker', id: m.id }); }}>&times;</Btn>
    </div>
  );
}
