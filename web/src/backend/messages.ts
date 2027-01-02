import { ApiError } from './api';

/** Verständliche Meldungen zu den Fehlercodes des Backends (Lesen von `code`, nie von `message`, docs/api.md). Deutsch; die Übersetzung läuft über i18n_en. */
const BY_CODE: Record<string, string> = {
  show_mode: 'Im Show-Mode gesperrt',
  armed: 'Spur ist scharf: erst entschärfen',
  recording: 'Während der Aufnahme gesperrt',
  already_recording: 'Es läuft bereits eine Aufnahme',
  not_recording: 'Es läuft keine Aufnahme',
  nothing_armed: 'Nichts aufzunehmen: keine scharfe Spur ist verbunden',
  take_exists: 'Ein Take mit dieser Kennung gibt es schon',
  take_running: 'Der Take läuft noch und kann nicht gelöscht werden',
  engine_unavailable: 'Aufnahme-Engine nicht verfügbar (libmxl nicht geladen)',
  shutting_down: 'Das Backend wird gerade beendet',
  invalid_request: 'Ungültige Eingabe',
  not_found: 'Nicht gefunden (wurde es schon gelöscht?)',
  internal: 'Interner Fehler im Backend',
  network: 'Backend nicht erreichbar',
  nothing_to_export: 'Nichts zu exportieren: keine hörbare Spur oder kein Abschnitt',
  export_queue_full: 'Die Warteschlange des Exports ist voll: erst einen Job abwarten',
  export_finished: 'Der Export ist schon beendet',
  export_not_done: 'Der Export ist noch nicht fertig',
  unauthorized: 'Token fehlt oder wurde abgelehnt',
  unsupported_format: 'Dieses Format lässt sich nur kanalweise mithören: die Kanäle einzeln wählen',
  monitor_limit: 'Zu viele Hörsitzungen: erst eine andere beenden',
  target_busy: 'Ziel belegt: dort liegt bereits ein Clip (oder die Änderung würde Clips überlappen)',
  drop_refused: 'Ablegen nicht möglich: Format oder Zielzeile passt nicht, der Clip bleibt liegen',
  clip_recording: 'Der Clip wird gerade aufgenommen: bearbeitbar erst nach dem Stop',
  take_missing: 'Der Take fehlt in der Bibliothek',
  take_incomplete: 'Der Take ist noch nicht fertig: erst nach dem Stop',
  tracks_missing: 'Keine der Spuren des Takes gibt es noch',
  group_not_empty: 'Die Gruppe enthält noch Spuren: erst verschieben',
  audio_unavailable: 'Das Audio ist nicht lesbar (Normalisieren nicht möglich)',
};
export const SOON_MSG = 'folgt in einer späteren Version';
export const SOON_TOAST = 'Noch nicht am Backend: folgt in einer späteren Version';
export function errMsg(e: unknown): string {
  if (e instanceof ApiError) return BY_CODE[e.code] ?? `Backend-Fehler: ${e.code}`;
  return 'Backend nicht erreichbar';
}
