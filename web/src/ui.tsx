import type { ButtonHTMLAttributes, ReactNode } from 'react';
import { useApp } from './ctx';
import { LOCK_MSG } from './store';

interface BtnProps extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'title'> {
  locked?: boolean; active?: boolean; title?: string; kids?: ReactNode;
}
export function Btn({ locked, active, title, className = '', onClick, children, ...rest }: BtnProps) {
  const { dispatch } = useApp();
  return (
    <button
      {...rest} type="button"
      className={`${className} ${active ? 'on' : ''} ${locked ? 'locked' : ''}`.trim()}
      aria-disabled={locked || undefined}
      title={locked ? `${title ? title + ' – ' : ''}${LOCK_MSG}` : title}
      onClick={(e) => { if (locked) { e.preventDefault(); dispatch({ type: 'toast', msg: LOCK_MSG }); return; } onClick?.(e); }}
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
