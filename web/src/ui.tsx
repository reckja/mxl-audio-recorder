import type { ButtonHTMLAttributes, ReactNode } from 'react';
import { useApp } from './ctx';
import { LOCK_MSG } from './store';
import { SOON_MSG, SOON_TOAST } from './backend/messages';

interface BtnProps extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'title'> {
  locked?: boolean; active?: boolean; title?: string; kids?: ReactNode;
  /** Live-Modus: Funktion ist noch nicht am Backend (ausgegraut, Hinweis statt Aktion) */ soon?: boolean;
}
export function Btn({ locked, active, soon, title, className = '', onClick, children, ...rest }: BtnProps) {
  const { dispatch } = useApp();
  return (
    <button
      {...rest} type="button"
      className={`${className} ${active ? 'on' : ''} ${locked ? 'locked' : ''} ${soon ? 'soon' : ''}`.trim()}
      aria-disabled={locked || soon || undefined}
      data-soon={soon ? '' : undefined}
      title={soon ? `${title ? title + ' – ' : ''}${SOON_MSG}` : locked ? `${title ? title + ' – ' : ''}${LOCK_MSG}` : title}
      onClick={(e) => { if (soon) { e.preventDefault(); e.stopPropagation(); dispatch({ type: 'toast', msg: SOON_TOAST }); return; } if (locked) { e.preventDefault(); dispatch({ type: 'toast', msg: LOCK_MSG }); return; } onClick?.(e); }}
    >{children}</button>
  );
}

export function Modal({ title, children, width = 480, onClose, tone }: { title: string; children: ReactNode; width?: number; onClose?: () => void; tone?: 'danger' }) {
  return (
    <div className="modal-back" onPointerDown={(e) => { if (e.target === e.currentTarget) onClose?.(); }}>
      <div className={`modal ${tone ?? ''}`} style={{ width }} role="dialog" aria-modal="true" aria-label={title}>
        <div className="modal-title">{title}</div>
        {children}
      </div>
    </div>
  );
}
