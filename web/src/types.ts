export type Format = 'mono' | 'stereo' | '3.0' | '4.0' | 'amb1' | '5.1' | '7.1' | '5.1.4' | '7.1.4';
export const FORMATS: Format[] = ['mono', 'stereo', '3.0', '4.0', 'amb1', '5.1', '7.1', '5.1.4', '7.1.4'];
export const FORMAT_CH: Record<Format, string[]> = {
  mono: ['M'],
  stereo: ['L', 'R'],
  '3.0': ['L', 'R', 'C'],
  '4.0': ['L', 'R', 'Ls', 'Rs'],
  /** Ambisonics 1. Ordnung, AmbiX (ACN-Reihenfolge W Y Z X, SN3D); Name im iXML */
  amb1: ['W', 'Y', 'Z', 'X'],
  '5.1': ['L', 'R', 'C', 'LFE', 'Ls', 'Rs'],
  /** WAV-Norm: L R C LFE Lss Rss Lrs Rrs */
  '7.1': ['L', 'R', 'C', 'LFE', 'Lss', 'Rss', 'Lrs', 'Rrs'],
  '5.1.4': ['L', 'R', 'C', 'LFE', 'Ls', 'Rs', 'Ltf', 'Rtf', 'Ltr', 'Rtr'],
  '7.1.4': ['L', 'R', 'C', 'LFE', 'Lss', 'Rss', 'Lrs', 'Rrs', 'Ltf', 'Rtf', 'Ltr', 'Rtr'],
};
export const FORMAT_LABEL: Record<Format, string> = { mono: 'Mono', stereo: 'Stereo', '3.0': '3.0', '4.0': '4.0 Quadro', amb1: '4.0 Ambisonics', '5.1': '5.1', '7.1': '7.1', '5.1.4': '5.1.4', '7.1.4': '7.1.4' };
export type Level = 'group' | 'block' | 'channel';
export type SigKind = 'speech' | 'kick' | 'snare' | 'hat' | 'tom' | 'oh' | 'music' | 'amb' | 'play';

export interface Group { id: string; name: string; color: string; collapsed: boolean }
export interface Track {
  id: string; name: string; format: Format; groupId: string; kind: SigKind; color?: string;
  armed: boolean; /** Durchschleifen: bei scharfer Spur geht der Eingang auf den Sender */ thru: boolean; mute: boolean; solo: boolean; monitor: boolean; expanded: boolean; input: string;
  /** Mock-NMOS-UUID des Receivers (Zuordnung im Namen-CSV) */ nmos: string;
  /** eingeklappt zum schmalen Streifen (nur Clip-Titel) */ folded: boolean;
  /** eigene Zeilenhöhe in px (Ziehen am unteren Rand); sonst Standard */ height?: number;
}
export type FadeShape = 'fast' | 'linear' | 'slow' | 'smooth';
export const FADE_SHAPES: { id: FadeShape; label: string }[] = [{ id: 'fast', label: 'schnell' }, { id: 'linear', label: 'linear' }, { id: 'slow', label: 'langsam' }, { id: 'smooth', label: 'glatt' }];
export interface Clip {
  id: string; trackId: string; takeId: string;
  start: number; dur: number; srcOffset: number; gainDb: number;
  /** Sollposition der Quelle (start - srcOffset) im synchronen Zustand */
  refAlign: number;
  /** Zeitversatz je Kanal in Sekunden (Einzelkanal-Verschiebung) */
  chOffset: number[];
  color?: string;
  /** Stumm (Bereich stummgeschaltet) */ muted?: boolean;
  /** Gut/schlecht pro Clip; fehlt = Take-Status gilt */ bad?: boolean;
  /** Fades am Clip in s (Bereichs-Fades) und Kurvenform */ fadeIn?: number; fadeOut?: number; fadeInShape?: FadeShape; fadeOutShape?: FadeShape;
  /** Kanäle, die einzeln auf eine Monospur gezogen wurden (hier stumm/leer) */ chTaken?: number[];
  /** Quelle eines einzeln herausgezogenen Kanals (Wellenform) */ src?: { trackId: string; ch: number };
}
export interface Take {
  id: string; n: number; name: string; note: string; start: number; dur: number; bad: boolean;
  groupIds: string[]; trackIds: string[]; seq: number; wall: string;
  /** laufende Nummer der Aufnahme (Undo darf Aufnahmen nicht zurückrollen) */ rec: number;
  /** mit aktiver Ringaufnahme entstanden */ ring?: boolean; /** bereits überschriebene Zeit am Anfang (s) */ trimmed?: number;
}
export interface Marker { id: string; t: number; name: string; rec?: number; at?: number }
/** Zwischenablage: Clip-Stücke relativ zum frühesten Anfang */
export interface ClipCopy { trackId: string; takeId: string; rel: number; dur: number; srcOffset: number; gainDb: number; color?: string; chOffset: number[]; relRef: number }
export interface Clipboard { clips: ClipCopy[]; span: number }
/** Bereichs-Hüllkurve (nicht-destruktiv): Gain und Fades auf einem Zeitbereich, ohne zu schneiden */
export interface Env { id: string; a: number; b: number; gainDb: number; fadeIn: number; fadeOut: number; inShape: FadeShape; outShape: FadeShape }
export type Timebase = 'clock' | 'rec' | 'mxl' | 'ltc';
export interface Range { a: number; b: number }

export type RowSize = 'compact' | 'normal' | 'large';
export interface RingCfg { on: boolean; by: 'time' | 'size'; minutes: number; gb: number; protect: boolean }
export type Lang = 'de' | 'en'; export type Theme = 'dark' | 'light' | 'auto'; export type DelayMode = 'auto' | 'on' | 'off';
export interface Settings { headerW: number; lang: Lang; theme: Theme; delayMode: DelayMode; delayMs: number; panelOpen: boolean; panelPinned: boolean; panelW: number; rowSize: RowSize; autoTake: boolean; bitDepth: 24 | 32; freeGB: number; ring: RingCfg; alwaysKeep: boolean; whep: 'ok' | '404' | '503' | 'off'; fadeMs: number }
export interface ListenItem { lvl: number; pan: number }
export interface LearnBinding { id: string; kind: 'key' | 'midi'; combo: string; fn: string; label: string }

export interface State {
  mode: 'edit' | 'show';
  groups: Group[]; tracks: Track[]; clips: Clip[]; takes: Take[]; markers: Marker[]; envs: Env[];
  /** Hinweis während eines Clip-Drags (Statuszeile) */ dragNote: string | null;
  cursor: number; /** Schnittcursor (Edit-Mode, auch während der Aufnahme), getrennt vom Aufnahmekopf */ cutCursor: number | null; playing: boolean; playFrom: number; playStartedAt: number;
  recording: null | { takeId: string; start: number; origStart: number; trackIds: string[]; ring: boolean };
  recN: number;
  pps: number; snapOn: boolean; snap: number; level: Level; follow: boolean; center: boolean;
  selection: Range | null; loop: Range | null; loopOn: boolean;
  selClips: string[]; selTracks: string[]; clipboard: Clipboard | null;
  /** Stufe, auf der ausgewählt wurde; selCh = einzelner Kanal (nur Stufe Kanal); selMulti = Mehrfachauswahl */
  selLevel: Level; selCh: number | null; selMulti: boolean; selAnchor: string | null; selMarker: string | null;
  timebase: Timebase;
  settings: Settings;
  takeDialog: null | { takeId: string };
  confirm: null | { kind: 'edit_mode' } | { kind: 'delete_take'; takeId: string } | { kind: 'delete_lib_take'; takeId: string };
  dialog: null | 'export' | 'license' | 'shortcuts' | 'project' | 'csv' | 'ring' | 'create_group' | 'create_track' | 'listen' | 'learn';
  toast: null | { msg: string; id: number; until: number };
  libHiddenGroups: string[]; hideBad: boolean; panelTab: 'library' | 'marker'; libNewestFirst: boolean;
  scrollReq: null | { t: number; id: number };
  listen: Record<string, ListenItem>; listenSrc: 'live' | 'rec';
  /** Lern-Modus (Edit-Mode): Zuordnungen von Taste/MIDI zu Funktionen */ learnOn: boolean;
}
