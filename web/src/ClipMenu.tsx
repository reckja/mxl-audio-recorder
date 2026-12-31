import { useEffect } from 'react';
import { useApp } from './ctx';
import { LOCK_MSG, clipBad, linked } from './store';
import { effLevel } from './store';

export interface MenuAt { x: number; y: number; id: string }
/** Rechtsklick-Menü am Clip: gut/schlecht pro Clip, Teilen, Duplizieren, Löschen, Gain, Fade */
export function ClipMenu({ at, onClose }: { at: MenuAt; onClose: () => void }) {
  const { state: s, dispatch } = useApp();
  const c = s.clips.find((x) => x.id === at.id);
  useEffect(() => { const f = (e: KeyboardEvent) => { if (e.key === 'Escape') onClose(); }; window.addEventListener('keydown', f); return () => window.removeEventListener('keydown', f); }, [onClose]);
  if (!c) return null;
  const single = effLevel(s.level, false) !== 'group';
  const base = s.selClips.includes(c.id) ? s.selClips : [c.id];
  const ids = single ? base : linked(s, base);
  const bad = clipBad(s, c);
  const locked = s.mode === 'show';
  const run = (a: Parameters<typeof dispatch>[0]) => { dispatch(locked ? { type: 'toast', msg: LOCK_MSG } : a); onClose(); };
  const cnt = single ? (ids.length === 1 ? ' (1 Clip)' : ` (${ids.length} Clips)`) : ` (${ids.length} ${ids.length === 1 ? 'Clip' : 'Clips'}, Ebene Gruppe)`;
  const ensureSel = () => { if (!s.selClips.includes(c.id)) dispatch({ type: 'select_clips', ids: [c.id] }); };
  const left = Math.min(at.x, window.innerWidth - 230), top = Math.min(at.y, window.innerHeight - 340);
  return (
    <>
      <div className="pop-back" onPointerDown={onClose} onContextMenu={(e) => { e.preventDefault(); onClose(); }} />
      <div className="minipop ctxmenu" style={{ left, top }} role="menu" aria-label="Clip-Menü" data-clip-menu>
        <button role="menuitem" data-ctx="good" onClick={() => run({ type: 'set_clip_bad', ids, bad: false })} disabled={!bad}>Auf gut setzen{cnt}</button>
        <button role="menuitem" data-ctx="bad" onClick={() => run({ type: 'set_clip_bad', ids, bad: true })} disabled={bad}>Auf schlecht setzen{cnt}</button>
        {c.bad !== undefined && <button role="menuitem" data-ctx="reset" onClick={() => run({ type: 'set_clip_bad', ids, bad: undefined })}>Take-Status übernehmen{cnt}</button>}
        <div className="msep" />
        <button role="menuitem" data-ctx="split" onClick={() => { if (!locked) ensureSel(); run({ type: 'split', single }); }}>Teilen am Cursor</button>
        <button role="menuitem" data-ctx="dup" onClick={() => { if (!locked) ensureSel(); run({ type: 'duplicate', single }); }}>Duplizieren</button>
        <button role="menuitem" data-ctx="del" onClick={() => { if (!locked) ensureSel(); run({ type: 'delete_clips', single }); }}>Löschen</button>
        <div className="msep" />
        {[['Gain 0 dB', 0], ['Gain +3 dB', 3], ['Gain −3 dB', -3]].map(([l, v]) => (
          <button role="menuitem" key={l as string} data-ctx="gain" onClick={() => run({ type: 'patch_clips', patches: ids.map((id) => ({ id, patch: { gainDb: v as number } })) })}>{l}</button>
        ))}
        <button role="menuitem" data-ctx="fadein" onClick={() => run({ type: 'clip_fade', ids, side: 'in', len: c.fadeIn ? 0 : 0.5 })}>{c.fadeIn ? 'Fade in entfernen' : 'Fade in 0,5 s'}</button>
        <button role="menuitem" data-ctx="fadeout" onClick={() => run({ type: 'clip_fade', ids, side: 'out', len: c.fadeOut ? 0 : 0.5 })}>{c.fadeOut ? 'Fade out entfernen' : 'Fade out 0,5 s'}</button>
      </div>
    </>
  );
}
