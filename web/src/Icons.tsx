import type { ReactNode } from 'react';
const S = ({ children, size = 16 }: { children: ReactNode; size?: number }) => (
  <svg width={size} height={size} viewBox="0 0 16 16" fill="currentColor" aria-hidden="true">{children}</svg>
);
export const IPlay = ({ size }: { size?: number }) => <S size={size}><path d="M4 2.5v11l9.5-5.5z" /></S>;
export const IStop = ({ size }: { size?: number }) => <S size={size}><rect x="3.5" y="3.5" width="9" height="9" rx="1" /></S>;
export const IRec = ({ size }: { size?: number }) => <S size={size}><circle cx="8" cy="8" r="5" /></S>;
export const IRew = ({ size }: { size?: number }) => <S size={size}><rect x="2.5" y="3" width="2" height="10" /><path d="M13.5 3v10L5.5 8z" /></S>;
export const ILoop = ({ size }: { size?: number }) => (
  <S size={size}><path d="M4 5h6.5V3.2L14 6l-3.5 2.8V7H5v2.2H3V6a1 1 0 0 1 1-1zM12 11H5.5v1.8L2 10l3.5-2.8V9H11V6.8h2V10a1 1 0 0 1-1 1z" /></S>
);
export const IHead = ({ size }: { size?: number }) => (
  <S size={size}><path d="M8 2.5a5.5 5.5 0 0 0-5.5 5.5v4a1.5 1.5 0 0 0 1.5 1.5h.5a1 1 0 0 0 1-1V9.5a1 1 0 0 0-1-1H3.5V8a4.5 4.5 0 0 1 9 0v.5H12a1 1 0 0 0-1 1V13a1 1 0 0 0 1 1h.5a1.5 1.5 0 0 0 1.5-1.5V8A5.5 5.5 0 0 0 8 2.5z" /></S>
);
export const IChev = ({ open, size }: { open: boolean; size?: number }) => (
  <S size={size}><path d={open ? 'M3.5 6l4.5 4.5L12.5 6z' : 'M6 3.5l4.5 4.5L6 12.5z'} /></S>
);
export const IGear = ({ size }: { size?: number }) => (
  <S size={size}><path d="M8 5.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5zm5.6 3.1-.1-.6 1.3-1-1.2-2-1.5.6a5 5 0 0 0-1-.6L10.8 3.5H8.4l-.3 1.5a5 5 0 0 0-1 .6l-1.5-.6-1.2 2 1.3 1-.1.6.1.6-1.3 1 1.2 2 1.5-.6c.3.3.6.5 1 .6l.3 1.5h2.4l.3-1.5c.4-.1.7-.3 1-.6l1.5.6 1.2-2-1.3-1z" opacity=".9" /></S>
);
export const ILock = ({ size }: { size?: number }) => (
  <S size={size}><path d="M5 7V5a3 3 0 0 1 6 0v2h.5A1.5 1.5 0 0 1 13 8.5v4a1.5 1.5 0 0 1-1.5 1.5h-7A1.5 1.5 0 0 1 3 12.5v-4A1.5 1.5 0 0 1 4.5 7zm1.5 0h3V5a1.5 1.5 0 0 0-3 0z" /></S>
);
export const ICaret = ({ size }: { size?: number }) => <S size={size}><path d="M4 6l4 4.5L12 6z" /></S>;
export const IFlag = ({ size }: { size?: number }) => <S size={size}><path d="M3.5 2h1.5v12H3.5zM5.5 2.5h7l-1.8 3 1.8 3h-7z" /></S>;
export const IGrip = ({ size }: { size?: number }) => <S size={size}><circle cx="5.5" cy="3.5" r="1.3" /><circle cx="10.5" cy="3.5" r="1.3" /><circle cx="5.5" cy="8" r="1.3" /><circle cx="10.5" cy="8" r="1.3" /><circle cx="5.5" cy="12.5" r="1.3" /><circle cx="10.5" cy="12.5" r="1.3" /></S>;

export const IUndo = ({ size }: { size?: number }) => <S size={size}><path d="M6 3 2 7l4 4V8h4a2.5 2.5 0 0 1 0 5H7v1.5h3a4 4 0 0 0 0-8H6z" /></S>;
export const IRedo = ({ size }: { size?: number }) => <S size={size}><path d="m10 3 4 4-4 4V8H6a2.5 2.5 0 0 0 0 5h3v1.5H6a4 4 0 0 1 0-8h4z" /></S>;
export const IThru = ({ size }: { size?: number }) => <S size={size}><path d="M1.5 7.2h8.2L7.6 5.1 8.7 4 12.7 8l-4 4-1.1-1.1 2.1-2.1H1.5z" /><rect x="13" y="3.5" width="1.6" height="9" rx=".6" /></S>;
