import { useApp } from './ctx';
import { Btn } from './ui';
import { view } from './clock';
import { centerNow, usePaused, viewport, zoomBy, zoomTo } from './zoomstore';
import { describeSel, effLevel } from './store';
import { t } from './i18n';
import { isLive, liveCmd } from './backend/live';
import { comboLabel, useKeymap } from './keymap';
import type { Level } from './types';

const SNAPS: [number, string][] = [[0.1, '0,1 s'], [0.25, '0,25 s'], [0.5, '0,5 s'], [1, '1 s'], [2, '2 s'], [5, '5 s'], [10, '10 s']];
const LN_MIN = Math.log(0.4), LN_MAX = Math.log(300);

const tr = t;
export function Toolbar() {
  const { state: s, dispatch } = useApp();
  const paused = usePaused();
  const show = s.mode === 'show';
  const single = s.level !== 'group';
  const nsel = s.selClips.length;
  const km = useKeymap();
  const live = isLive();
  void effLevel;
  const LV: [Level, string, string][] = [['group', 'Gruppe', 'Aktionen wirken auf alle Clips der Gruppe, die zum selben Take gehören'], ['block', 'Block', 'Aktionen wirken auf alle Kanäle des Blocks (Stereo, 5.1, ...)'], ['channel', 'Kanal', 'Aktionen wirken nur auf einen einzelnen Kanal (Alt gedrückt = temporär umschalten)']];
  return (
    <div className="toolbar">
      <div className="tgroup">
        <Btn className="btn sm create" data-create="group" soon={live} locked={show} title="Neue Gruppe anlegen" onClick={() => dispatch({ type: 'set', patch: { dialog: 'create_group' } })}>+ Gruppe erstellen</Btn>
        <Btn className="btn sm create" data-create="track" locked={show && !live} title={live ? 'Neue Spur anlegen (neuer Eingang mit NMOS-Receiver)' : 'Neue Spur anlegen'} onClick={() => (live ? void liveCmd.createInput() : dispatch({ type: 'set', patch: { dialog: 'create_track' } }))}>+ Spur erstellen</Btn>
      </div>
      <div className="vsep" />
      <div className="tgroup">
        <span className="tlabel">{t('Bearbeiten')}</span>
        <div className="seg small" role="group" aria-label="Bearbeitungsstufe">
          {LV.map(([id, l, t]) => <button key={id} data-level={id} className={s.level === id ? `on ${id === 'group' ? '' : 'warn'}` : ''} onClick={() => dispatch({ type: 'set', patch: { level: id } })} title={t}>{tr(l)}</button>)}
        </div>
      </div>
      <div className="vsep" />
      <div className="tgroup">
        <Btn className="btn sm" data-learn="act:split" soon={live} locked={show} title={`Am Cursor teilen (${comboLabel(km.split)})`} onClick={() => dispatch({ type: 'split', single })}>{t('Teilen')} <kbd>{comboLabel(km.split)}</kbd></Btn>
        <Btn className="btn sm" data-learn="act:duplicate" soon={live} locked={show} title="Ausgewählte Clips duplizieren (Strg/⌘+D)" onClick={() => dispatch({ type: 'duplicate', single })} disabled={!nsel}>{t('Duplizieren')}</Btn>
        <Btn className="btn sm" data-learn="act:delete" soon={live} locked={show} title="Ausgewählte Clips löschen (Entf)" onClick={() => dispatch({ type: 'delete_clips', single })}>{t('Löschen')} <kbd>{comboLabel(km.delete)}</kbd></Btn>
        <Btn className="btn sm" data-learn="act:copy" soon={live} locked={show} title="Kopieren (Strg/⌘+C): gewählte Clips oder Zeitbereich" onClick={() => dispatch({ type: 'copy' })}>{t('Kopieren')}</Btn>
        <Btn className="btn sm" data-learn="act:cut" soon={live} locked={show} title="Ausschneiden (Strg/⌘+X)" onClick={() => dispatch({ type: 'cut', single })}>{t('Ausschneiden')}</Btn>
        <Btn className="btn sm" data-learn="act:paste" soon={live} locked={show} title="Einfügen am Cursor (Strg/⌘+V)" onClick={() => dispatch({ type: 'paste' })} disabled={!s.clipboard}>{t('Einfügen')}</Btn>
        <Btn soon={live} className="btn sm" data-learn="act:marker" title="Marker am Cursor (M)" onClick={() => dispatch({ type: 'add_marker', t: s.cursor })}>{t('Marker')} <kbd>M</kbd></Btn>
        <Btn soon={live} className={`btn sm ${s.loopOn ? 'on' : ''}`} data-learn="act:loop" data-loop-sel title="Loop über Bereich oder gewählte Clips, sonst Loop an/aus (Strg/⌘+L)" onClick={() => dispatch({ type: 'loop_from_selection', now: performance.now() })}>{t('Loop aus Auswahl')} <kbd>{comboLabel(km.loop)}</kbd></Btn>
      </div>
      <div className="vsep" />
      <div className="tgroup" data-range-cmds>
        <span className="tlabel">{t('Bereich')}</span>
        <Btn soon={live} className="btn sm" data-range-op="mute" locked={show} disabled={!s.selection} title="Bereich stummschalten (schneidet den Bereich frei)" onClick={() => dispatch({ type: 'range_op', op: 'mute' })}>{t('Stumm')}</Btn>
        <Btn soon={live} className="btn sm" data-range-op="cut" locked={show} disabled={!s.selection} title="Bereich ausschneiden (in die Zwischenablage)" onClick={() => dispatch({ type: 'range_op', op: 'cut' })}>{t('Ausschneiden')}</Btn>
        <Btn soon={live} className="btn sm" data-range-op="delete" locked={show} disabled={!s.selection} title="Bereich löschen" onClick={() => dispatch({ type: 'range_op', op: 'delete' })}>{t('Löschen')}</Btn>
        <Btn soon={live} className="btn sm" data-range-op="normalize" locked={show} disabled={!s.selection} title="Bereich normalisieren (Spitzenpegel simuliert)" onClick={() => dispatch({ type: 'range_op', op: 'normalize' })}>{t('Normalisieren')}</Btn>
      </div>
      <div className="vsep" />
      <div className="tgroup">
        <label className="check"><input type="checkbox" checked={s.snapOn} onChange={(e) => dispatch({ type: 'set', patch: { snapOn: e.target.checked } })} /> Raster / Snap</label>
        <select className="sel" value={s.snap} disabled={!s.snapOn} onChange={(e) => dispatch({ type: 'set', patch: { snap: Number(e.target.value) } })} title="Rasterweite">
          {SNAPS.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
        </select>
      </div>
      <div className="tgroup" style={{ marginLeft: 'auto' }}>
        <span className="selinfo" data-selinfo>{describeSel(s)}</span>
        <div className="cgroup" role="group" aria-label={t('Cursor')} data-cursor-group>
          <span className="cglabel">{t('Cursor')}</span>
          <label className={`check ${s.center && paused ? 'paused' : ''}`} data-center data-learn="center" data-paused={s.center && paused ? '' : undefined} aria-pressed={s.center}
            title={s.center && paused ? 'Mitte halten pausiert (manuell gescrollt) – Klick = wieder zentrieren' : 'Cursor bleibt in der Mitte, die Timeline zieht vorbei (auch im Show-Mode bedienbar)'}
            onClick={(e) => { if (s.center && paused) { e.preventDefault(); viewport.manual = false; centerNow(); } }}>
            <input type="checkbox" checked={s.center} onChange={(e) => { viewport.manual = false; dispatch({ type: 'set', patch: { center: e.target.checked } }); if (e.target.checked) requestAnimationFrame(() => centerNow()); }} /> {s.center && paused ? t('Mitte halten · pausiert') : t('Mitte halten')}
          </label>
          <label className="check" data-learn="follow" title={t('Folgen')}><input type="checkbox" checked={s.follow} onChange={(e) => dispatch({ type: 'set', patch: { follow: e.target.checked } })} /> {t('Folgen')}</label>
        </div>
        <button className="btn sm sq" data-learn="act:zoomOut" title={`Verkleinern (${comboLabel(km.zoomOut)})`} onClick={() => zoomBy(dispatch, 1 / 1.4)}>&minus;</button>
        <input className="zoom" type="range" min={LN_MIN} max={LN_MAX} step="0.01" value={Math.log(s.pps)} title="Zoom"
          onChange={(e) => zoomTo(dispatch, Math.exp(Number(e.target.value)))} />
        <button className="btn sm sq" data-learn="act:zoomIn" title={`Vergrößern (${comboLabel(km.zoomIn)})`} onClick={() => zoomBy(dispatch, 1.4)}>+</button>
        <button className="btn sm" title="Gesamte Session einpassen" onClick={() => {
          const end = Math.max(60, ...s.clips.map((c) => c.start + c.dur)) + 6;
          const el = viewport.el; const w = el ? el.clientWidth - s.settings.headerW : 900;
          if (el) el.scrollLeft = 0;
          zoomTo(dispatch, (w - 20) / end, 0, 0);
        }}>{t('Alles')}</button>
      </div>
    </div>
  );
}
