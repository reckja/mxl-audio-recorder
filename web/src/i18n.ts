import type { Lang } from './types';
/** Leichte Zweisprachigkeit: Schlüssel ist der deutsche Text; fehlt ein englischer Eintrag, bleibt Deutsch stehen. Wechsel der Sprache baut die Oberfläche neu auf (key am Wurzelelement). */
let lang: Lang = 'de';
export const setLang = (l: Lang) => { lang = l; document.documentElement.lang = l; };
export const getLang = () => lang;
import { EXACT, PATTERNS } from './i18n_en';
/** Übersetzt einen deutschen Text (exakt, sonst per Muster); unbekannte Texte bleiben stehen. Führende/folgende Leerzeichen bleiben erhalten. */
export function tx(de: string): string {
  if (lang !== 'en' || !de) return de;
  const hit = EN[de] ?? EXACT[de]; if (hit !== undefined) return hit;
  const m0 = /^(\s*)([\s\S]*?)(\s*)$/.exec(de)!; const core = m0[2]; if (!core) return de;
  const h2 = EN[core] ?? EXACT[core]; if (h2 !== undefined) return m0[1] + h2 + m0[3];
  for (const [re, f] of PATTERNS) { const m = re.exec(core); if (m) return m0[1] + (typeof f === 'string' ? f : f(m)) + m0[3]; }
  return de;
}
export const t = (de: string): string => (lang === 'en' ? tx(de) : de);
const EN: Record<string, string> = {
  // Kopfzeile / Transport
  'Multitrack Recorder': 'Multitrack Recorder', 'Zum Anfang (Pos1)': 'To start (Home)', 'Stop (Leertaste)': 'Stop (Space)', 'Wiedergabe (Leertaste)': 'Play (Space)',
  'Aufnahme auf scharfen Spuren (R)': 'Record on armed tracks (R)', 'Loop an/aus (Strg/⌘+L: Loop aus Zeitauswahl)': 'Loop on/off (Ctrl/Cmd+L: loop over selection)',
  'Rückgängig (Strg/⌘+Z) – gilt für Bearbeitung, nicht für Aufnahmen': 'Undo (Ctrl/Cmd+Z) - editing only, not recordings', 'Wiederherstellen (Strg/⌘+Umschalt+Z)': 'Redo (Ctrl/Cmd+Shift+Z)',
  'Edit-Mode': 'Edit mode', 'Show-Mode': 'Show mode', 'Alle scharf': 'Arm all', 'Export…': 'Export…', 'Menü': 'Menu', 'Handbuch': 'Manual', 'Handbuch in neuem Fenster öffnen': 'Open the manual in a new window', 'Lernen': 'Learn',
  'Take-Dialog: immer behalten ohne Nachfrage': 'Take dialog: always keep without asking', 'Bei neuer Aufnahme automatisch Take anlegen': 'Create a take automatically on each new recording',
  'Ringaufnahme…': 'Ring recording…', 'ein': 'on', 'aus': 'off', 'Ansicht': 'View', 'Zeilenhöhe': 'Row height', 'kompakt': 'compact', 'normal': 'normal', 'gross': 'large',
  'Fade an Schnitten': 'Fade at cuts', 'Cursor in der Mitte halten (Timeline zieht vorbei)': 'Keep cursor in the middle (timeline scrolls past)', 'Projekt': 'Project',
  'Projekt exportieren / importieren…': 'Export / import project…', 'Namen (CSV) exportieren / importieren…': 'Export / import names (CSV)…', 'Tastaturkürzel…': 'Keyboard shortcuts…',
  'Lernen / Zuordnungen…': 'Learn / assignments…', 'Open-Source-Hinweise…': 'Open-source notices…', 'Sprache': 'Language', 'Darstellung': 'Appearance', 'Dunkel': 'Dark', 'Hell': 'Light', 'Automatisch (System)': 'Automatic (system)',
  'Mithören (Test)': 'Monitoring (test)', 'noch nicht aktiv (Vorschau)': 'not active yet (preview)', 'bereit': 'ready', 'Strom noch nicht da (WHEP 404)': 'Stream not there yet (WHEP 404)', 'Server nicht erreichbar (WHEP 503)': 'Server unreachable (WHEP 503)',
  'Anzeige-Verzögerung (Mithören)': 'Display delay (monitoring)', 'Automatisch': 'Automatic', 'An': 'On', 'Aus': 'Off', 'ms': 'ms',
  // Werkzeugleiste
  '+ Gruppe erstellen': '+ Create group', '+ Spur erstellen': '+ Create track', 'Bearbeiten': 'Edit', 'Gruppe': 'Group', 'Block': 'Block', 'Kanal': 'Channel', 'Teilen': 'Split', 'Duplizieren': 'Duplicate', 'Löschen': 'Delete',
  'Kopieren': 'Copy', 'Ausschneiden': 'Cut', 'Einfügen': 'Paste', 'Marker': 'Marker', 'Loop aus Auswahl': 'Loop from selection', 'Raster / Snap': 'Grid / snap', 'Bereich': 'Range', 'Stumm': 'Mute', 'Normalisieren': 'Normalize',
  'Mitte halten': 'Keep centred', 'Mitte halten · pausiert': 'Keep centred · paused', 'Folgen': 'Follow', 'Alles': 'Fit all', 'Keine Auswahl': 'No selection',
  // Statuszeile
  'MXL-Flow verbunden': 'MXL flow connected', 'Scharf': 'Armed', 'Mithören': 'Monitoring', 'Mithören öffnen': 'Open monitoring', 'Mithören nicht bereit': 'Monitoring not ready',
  'UI-Prototyp – alle Daten und Pegel simuliert, kein Backend': 'UI prototype - all data and levels simulated, no backend', 'Downmix Stereo BS.775': 'Downmix stereo BS.775', 'Anzeige-Verzögerung': 'Display delay',
  // Library
  'Library': 'Library', 'Marker ': 'Marker ', 'Sortierung': 'Sort', 'Neueste oben': 'Newest first', 'Älteste oben': 'Oldest first', 'Bad Takes ausblenden': 'Hide bad takes', 'schlecht': 'bad', 'gut': 'good', 'gemischt': 'mixed',
  'Keine Takes für diesen Filter.': 'No takes for this filter.', 'Einsetzen': 'Insert', 'nicht in der Timeline': 'not on the timeline', 'Seitenpanel einklappen': 'Collapse side panel', 'Seitenpanel öffnen': 'Open side panel', 'anpinnen': 'pin', 'angepinnt': 'pinned',
  // Mithören
  'Schließen': 'Close', 'Live-Eingang': 'Live input', 'Aufnahme': 'Recording', 'Downmix': 'Downmix', 'Mitte (beide Ohren)': 'centre (both ears)', 'direkt': 'direct', 'Aus dem Mithören nehmen': 'Remove from monitoring',
  'Mithören ist noch nicht aktiv (Vorschau): die Auswahl lässt sich bedienen, es kommt kein Ton.': 'Monitoring is not active yet (preview): the selection can be operated, but there is no sound.',
  'Keine Kanäle gewählt. Der Kopfhörer-Knopf einer Spur, Gruppe oder eines Kanals legt sie hierher.': 'No channels selected. The headphone button of a track, group or channel adds it here.',
  'Kanäle ab 3.0 werden fürs Mithören auf Stereo gemischt (ITU-R BS.775): Center und Surrounds −3 dB, Höhenkanäle −6 dB, LFE weggelassen.': 'Channels from 3.0 up are mixed down to stereo for monitoring (ITU-R BS.775): centre and surrounds -3 dB, height channels -6 dB, LFE omitted.',
  'Keine Kanäle ab 3.0 gewählt: kein Downmix nötig.': 'No channel from 3.0 up selected: no downmix needed.',
  'Nur fürs Mithören. Die Aufnahme bleibt diskret, die Meter zeigen die einzelnen Kanäle. Pegel und Panorama stellt der Mixer ein, nicht der Recorder.': 'Monitoring only. The recording stays discrete and the meters show the individual channels. Level and pan are set by the mixer, not the recorder.',
  'Test aus dem Menü': 'test from the menu', 'Pegel laufen weiter über den simulierten WebSocket.': 'Levels keep running over the simulated WebSocket.',
  // Lernen
  'Lernmodus': 'Learn mode', 'Zuordnungen': 'Assignments', 'Ändern': 'Change', 'Exportieren': 'Export', 'Importieren': 'Import', 'Funktion': 'Function', 'Auslöser': 'Trigger',
  // Panel
  'CPU': 'CPU', 'RAM': 'RAM', 'Schreibpuffer': 'Write buffer', 'Prozess': 'process', 'System': 'system',
  'Spurliste': 'Track list', 'Pegel dBFS': 'Level dBFS', 'Spuren': 'Tracks',
  'Durchschleifen': 'Pass-through',
};
