import type { Lang } from './types';
const DE = `# aRec Handbuch

Bedienung des Multitrack Recorders/Players. Dies ist der UI-Prototyp: Audio, Pegel, Mithören und Speicher sind simuliert.

## Inhalt
- [Überblick](#ueberblick)
- [Aufnehmen und Abspielen](#aufnehmen)
- [Spuren, Gruppen und Formate](#spuren)
- [Timeline und Bearbeiten](#bearbeiten)
- [Bereich, Loop, Gain und Fades](#bereich)
- [Library, Takes und Marker](#library)
- [Mithören](#mithoeren)
- [Export](#export)
- [Tastaturkürzel und Lernen](#lernen)
- [Edit-Mode und Show-Mode](#modes)
- [Einstellungen](#einstellungen)

## Überblick {#ueberblick}
Oben stehen Transport (Anfang, Stop, Play, Aufnahme, Loop), Rückgängig/Wiederherstellen, die Zeitanzeige und der Modus. Darunter die Werkzeugleiste, links die Spurliste, rechts die Timeline und das Seitenpanel mit Library und Markern. Unten die Statuszeile mit Scharf-Zähler, Platzanzeige, Mithören sowie CPU, RAM und Schreibpuffer.

## Aufnehmen und Abspielen {#aufnehmen}
- **R** an einer Spur (oder an einer Gruppe) schaltet scharf. **Alle scharf** schaltet alle um.
- **Aufnahme** (Taste R) startet auf allen scharfen Spuren. Ein Stop in der ersten Sekunde nach dem Start per Taste wird ignoriert.
- Nach dem Stop erscheint der Take-Dialog: Behalten, Schlechter Take oder Löschen.
- **Durchschleifen** (Pfeil-Schalter pro Spur): bei scharfer Spur geht der Eingang auf den Sender dieser Spur. Beim Abspielen kommt das Aufgenommene. Im Show-Mode bedienbar.

## Spuren, Gruppen und Formate {#spuren}
- **+ Gruppe erstellen**, **+ Spur erstellen**. Spuren per Griff ziehen und in Gruppen einordnen.
- Namen per Klick ändern. Das Format per Klick auf das Format-Feld (nur bei leeren Spuren, nur im Edit-Mode).
- Formate: Mono, Stereo, 3.0, 4.0 Quadro (L R Ls Rs), 4.0 Ambisonics (AmbiX W Y Z X), 5.1, 7.1 (L R C LFE Lss Rss Lrs Rrs), 5.1.4, 7.1.4.
- **Eingänge und Verbindung**: Jede neue Spur (**+ Spur erstellen**) legt einen neuen NMOS-Empfänger ohne feste Breite an (Anzahl nicht begrenzt; Löschen der Spur entfernt den Empfänger). Am Chip „Verbunden mit“ im Spurkopf wählst du den NMOS-Sender (simulierte IS-05-Verbindung). Die Spur übernimmt Format und Namen vom Sender, du musst keine Spurbreite vorab festlegen. Beispiel: 6 Kanäle ergeben 5.1, 2 ergeben Stereo, 5 Kanäle ergeben einen Block „5 ch“ ohne Surround-Bedeutung. Der Name wird nur gesetzt, solange du die Spur nicht selbst umbenannt hast. Insgesamt sind höchstens 64 verbundene Kanäle möglich (sonst wird die Verbindung abgelehnt). Bei „nichts verbunden“ bleibt das letzte Format und lässt sich bei leerer Spur von Hand ändern. Die Verbindung lässt sich nur im Edit-Mode ändern, nicht an einer scharfen oder aufnehmenden Spur. Clips behalten ihr eigenes Format; weicht es von der Spur ab, zeigt der Clip ein kleines Format-Badge.
- **Verbindungsstatus** (Punkt im Spurkopf, nur Anzeige, auch im Show-Mode): grau umrandet = nichts verbunden; grün = verbunden, Signal vorhanden; orange = verbunden, aber seit ca. 2 s kein Signal (simuliert); rotes Feld „scharf · nichts verbunden“ mit rotem Rahmen = Spur ist scharf, aber es ist kein Stream geroutet (es wird nichts aufgenommen). Der Gruppenkopf zeigt „x/y verbunden“. **Alle scharf** meldet, wie viele Spuren nicht verbunden sind; die Aufnahme startet trotzdem (nur Warnung, keine Sperre).
- Die Breite der Spurliste lässt sich am Griff im Kopf der Liste ziehen (Doppelklick: Standard).
- **Namen und Formate per CSV**: Menü, Spalten Nummer; NMOS-UUID; Name; Gruppe; Format. Das Format gilt nur bei nicht verbundenen Eingängen; bei verbundenen Spuren folgt es der Verbindung (Zeilenfehler). Fehlerhafte Zeilen werden gemeldet, der Rest wird angewendet.

## Timeline und Bearbeiten {#bearbeiten}
- Stufe **Gruppe**, **Block** oder **Kanal** bestimmt, worauf Teilen, Löschen, Verschieben und Gain wirken. **Alt** gedrückt schaltet vorübergehend auf Einzelkanal.
- Klick wählt einen Clip, Umschalt wählt einen Bereich, Strg/⌘ fügt hinzu, Ziehen im Leeren zieht ein Auswahlrechteck.
- **Teilen** (C) am Cursor, **Löschen** (Entf), Kopieren, Ausschneiden, Einfügen, Duplizieren.
- Clips lassen sich verschieben und auf andere Spuren ziehen. **Strg/⌘ beim Ziehen kopiert.** Mono-Clips und einzelne Kanäle gehen auf Monospuren oder in eine freie Kanalzeile eines aufgeklappten Blocks. Ein herausgelöster Kanal kann zurück in seine Kanalzeile. Ein abgelehntes Ablegen lässt den Clip liegen und meldet den Grund.
- Rechtsklick auf einen Clip: **Auf gut/schlecht setzen**, Teilen, Duplizieren, Löschen, Gain, Fade. Ein Take ist grau, wenn alle seine Clips schlecht sind.
- **Rückgängig** gilt nur für die Bearbeitung, nicht für Aufnahmen.
- Im Edit-Mode lässt sich auch **während der Aufnahme** bearbeiten: Klick im Lineal setzt den **Schnittcursor** (eigene Farbe), Teilen, Löschen, Verschieben wirken dort. Der Aufnahmekopf läuft weiter. Der laufende Take ist bis zum Stop ausgenommen.

## Bereich, Loop, Gain und Fades {#bereich}
- Im Lineal ziehen markiert einen **Bereich**. Oben in der Mitte der Gain-Griff (ziehen, Marke in dB), in den oberen Ecken die Fade-Griffe (ziehen = Länge, Klick = Kurvenform schnell, linear, langsam, glatt). Es wird nicht geschnitten.
- Bereichsbefehle: **Stumm**, **Ausschneiden**, **Löschen**, **Normalisieren**.
- **Loop** einschalten springt sofort an den Loop-Start und spielt. **Strg/⌘+L** legt den Loop über den Bereich oder die gewählten Clips, ohne Auswahl schaltet es den Loop an/aus.

## Library, Takes und Marker {#library}
- Das Seitenpanel lässt sich wegklappen, anpinnen und in der Breite ziehen. Der Zustand wird gemerkt.
- Ein aus der Timeline entfernter Take bleibt in der Library und lässt sich per Rückgängig zurückholen. **Einsetzen** legt einen Take an den Cursor, oder per Ziehen auf die Timeline. Löschen aus der Library ist endgültig und wird bestätigt.
- Marker: **M** setzt einen Marker, Doppelklick benennt um, Entf löscht (nur Edit-Mode).

## Mithören {#mithoeren}
- Der Kopfhörer-Knopf an Spur, Gruppe oder Kanal wählt, was mitgehört wird. Es gibt nur die Kanalwahl, keinen Pegel und kein Panorama je Kanal (das macht der Mixer).
- Ab 3.0 wird auf Stereo heruntergemischt (BS.775: Center und Surrounds −3 dB, Höhen −6 dB, LFE weggelassen), nur fürs Mithören. Die Aufnahme bleibt diskret.
- Im Prototyp steht Mithören auf "noch nicht aktiv (Vorschau)": kein Ton.
- **Anzeige-Verzögerung**: Cursor und Meter fallen um die Hörverzögerung zurück. Automatisch (Standard) schaltet sich zu, sobald ein Kopfhörer aktiv ist. Beim Hören über den MXL-Mixer aus lassen.

## Export {#export}
Bereich von Marker zu Marker, freier Zeitbereich oder markierter Bereich. Mehrere Abschnitte zwischen Markern auf einmal, Dateien nach den Markern benannt. Der Export ist eine Kopie. Im Edit-Mode auch während der Aufnahme (gedrosselt, nur das bereits Gespeicherte); im Show-Mode gesperrt.

## Tastaturkürzel und Lernen {#lernen}
- Menü, **Tastaturkürzel**: Ändern, dann Taste drücken. Export und Import als JSON.
- **Lernen** (Edit-Mode): Lernmodus einschalten, ein Bedienelement anklicken (zum Beispiel "Gruppe Drums scharf schalten"), Taste oder MIDI-Taste drücken. Doppelbelegungen werden gemeldet. Zuordnungen lassen sich ändern, löschen, als JSON exportieren und importieren. MIDI nur, wenn der Browser Web MIDI kann.

## Edit-Mode und Show-Mode {#modes}
Im **Show-Mode** ist gesperrt, was Aufnahmen gefährdet: Format, Gruppen, Routing, Take löschen, Schneiden, Verschieben, Export, Marker löschen, Ringaufnahme, Auto-Take. Frei bleiben Aufnahme, Stop, Play, Marker setzen, Scharfschalten, Mithören, Meter, Sortierung und Mitte halten.

## Einstellungen {#einstellungen}
Sprache (Deutsch, English), Darstellung (Dunkel, Hell, Automatisch), Zeilenhöhe, Ringaufnahme, Anzeige-Verzögerung.
`;
const EN = `# aRec manual

Operation of the multitrack recorder/player. This is the UI prototype: audio, levels, monitoring and storage are simulated.

## Contents
- [Overview](#overview)
- [Recording and playback](#recording)
- [Tracks, groups and formats](#tracks)
- [Timeline and editing](#editing)
- [Range, loop, gain and fades](#range)
- [Library, takes and markers](#library)
- [Monitoring](#monitoring)
- [Export](#export)
- [Keyboard shortcuts and learning](#learn)
- [Edit mode and show mode](#modes)
- [Settings](#settings)

## Overview {#overview}
The top bar holds the transport (start, stop, play, record, loop), undo/redo, the time display and the mode. Below are the toolbar, the track list on the left, the timeline and the side panel with library and markers. The status bar shows the armed counter, remaining space, monitoring, CPU, RAM and the write buffer.

## Recording and playback {#recording}
- **R** on a track (or group) arms it. **Arm all** toggles all tracks.
- **Record** (key R) starts on all armed tracks. A stop by key within the first second after the start is ignored.
- After the stop the take dialog appears: keep, bad take or delete.
- **Pass-through** (arrow switch per track): on an armed track the input goes to the sender of that track. On playback the recorded audio is heard. Usable in show mode.

## Tracks, groups and formats {#tracks}
- **+ Create group**, **+ Create track**. Drag tracks by the grip to order them into groups.
- Click a name to rename. Click the format field to change the format (empty tracks only, edit mode only).
- Formats: mono, stereo, 3.0, 4.0 quadro (L R Ls Rs), 4.0 ambisonics (AmbiX W Y Z X), 5.1, 7.1 (L R C LFE Lss Rss Lrs Rrs), 5.1.4, 7.1.4.
- **Inputs and connection**: every new track (**+ Create track**) creates a new NMOS receiver without a fixed width (number not limited; deleting the track removes the receiver). Use the "Connected to" chip in the track header to pick the NMOS sender (simulated IS-05 connection). The track takes its format and name from the sender, so no track width has to be set beforehand. Example: 6 channels give 5.1, 2 give stereo, 5 channels give a block "5 ch" without surround meaning. The name is only set while you have not renamed the track yourself. At most 64 connected channels in total are possible (otherwise the connection is rejected). With "not connected" the last format stays and can be changed by hand on an empty track. The connection can only be changed in edit mode, not on an armed or recording track. Clips keep their own format; if it differs from the track, the clip shows a small format badge.
- **Connection status** (dot in the track header, display only, also in show mode): grey outline = not connected; green = connected, signal present; orange = connected, but no signal for about 2 s (simulated); red field "armed · not connected" with red frame = track is armed but no stream is routed (nothing will be recorded). The group header shows "x/y connected". **Arm all** reports how many tracks are not connected; recording starts anyway (warning only, never blocks).
- Drag the grip in the header of the track list to change its width (double-click: default).
- **Names and formats via CSV**: menu; columns number; NMOS UUID; name; group; format. The format only applies to unconnected inputs; on connected tracks it follows the connection (row error). Faulty rows are reported, the rest is applied.

## Timeline and editing {#editing}
- The level **Group**, **Block** or **Channel** decides what split, delete, move and gain act on. Holding **Alt** switches to single channel temporarily.
- Click selects a clip, Shift selects a range, Ctrl/Cmd adds, dragging on empty space draws a selection rectangle.
- **Split** (C) at the cursor, **Delete** (Del), copy, cut, paste, duplicate.
- Clips can be moved and dragged to other tracks. **Ctrl/Cmd while dragging copies.** Mono clips and single channels go to mono tracks or into a free channel row of an expanded block. A channel that was pulled out can go back to its channel row. A refused drop leaves the clip where it was and says why.
- Right-click a clip: **set good/bad**, split, duplicate, delete, gain, fade. A take is grey when all its clips are bad.
- **Undo** covers editing only, not recordings.
- In edit mode you can also edit **while recording**: a click in the ruler sets the **cut cursor** (own colour); split, delete and move act there. The record head keeps running. The running take is excluded until stop.

## Range, loop, gain and fades {#range}
- Dragging in the ruler marks a **range**. The gain handle sits at the top centre (drag, the mark shows dB), the fade handles at the top corners (drag = length, click = curve: fast, linear, slow, smooth). Nothing is cut.
- Range commands: **Mute**, **Cut**, **Delete**, **Normalize**.
- Switching **Loop** on jumps to the loop start and plays. **Ctrl/Cmd+L** puts the loop over the range or the selected clips; with no selection it switches the loop on/off.

## Library, takes and markers {#library}
- The side panel can be collapsed, pinned and resized. Its state is remembered.
- A take removed from the timeline stays in the library and can be brought back with undo. **Insert** puts a take at the cursor, or drag it onto the timeline. Deleting from the library is final and asks for confirmation.
- Markers: **M** sets a marker, double-click renames, Del deletes (edit mode only).

## Monitoring {#monitoring}
- The headphone button on a track, group or channel chooses what you hear. There is only channel selection, no level and no pan per channel (the mixer does that).
- From 3.0 up the signal is mixed down to stereo (BS.775: centre and surrounds -3 dB, heights -6 dB, LFE omitted), for monitoring only. The recording stays discrete.
- In the prototype monitoring is "not active yet (preview)": no sound.
- **Display delay**: cursor and meters lag behind by the listening delay. Automatic (default) switches on as soon as a headphone is active. Leave it off when listening through the MXL mixer.

## Export {#export}
Range from marker to marker, free time range or the marked range. Several sections between markers at once, files named after the markers. The export is a copy. In edit mode also while recording (throttled, only what is already stored); locked in show mode.

## Keyboard shortcuts and learning {#learn}
- Menu, **Keyboard shortcuts**: Change, then press a key. Export and import as JSON.
- **Learn** (edit mode): switch learn mode on, click a control (for example "arm group Drums"), press a key or MIDI button. Double assignments are reported. Assignments can be changed, deleted, exported and imported as JSON. MIDI only if the browser supports Web MIDI.

## Edit mode and show mode {#modes}
In **show mode** everything that endangers recordings is locked: format, groups, routing, delete take, cut, move, export, delete marker, ring recording, auto take. Record, stop, play, set marker, arm, monitoring, meters, sorting and keep centred stay free.

## Settings {#settings}
Language (German, English), appearance (dark, light, automatic), row height, ring recording, display delay.
`;
const esc = (x: string) => x.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
const inline = (x: string) => esc(x).replace(/`([^`]+)`/g, '<code>$1</code>').replace(/\*\*([^*]+)\*\*/g, '<b>$1</b>').replace(/\[([^\]]+)\]\((#[^)]+)\)/g, '<a href="$2">$1</a>');
/** Sehr kleiner Markdown-Wandler (Überschriften mit {#id}, Listen, Absätze, fett, Code, Anker-Links) */
export function mdToHtml(md: string): string {
  const out: string[] = []; let list = false;
  for (const line of md.split('\n')) {
    const h = /^(#{1,3}) (.*?)(?: \{#([\w-]+)\})?$/.exec(line);
    if (list && !line.startsWith('- ')) { out.push('</ul>'); list = false; }
    if (h) out.push(`<h${h[1].length}${h[3] ? ` id="${h[3]}"` : ''}>${inline(h[2])}</h${h[1].length}>`);
    else if (line.startsWith('- ')) { if (!list) { out.push('<ul>'); list = true; } out.push(`<li>${inline(line.slice(2))}</li>`); }
    else if (line.trim()) out.push(`<p>${inline(line)}</p>`);
  }
  if (list) out.push('</ul>');
  return out.join('\n');
}
export const manualMd = (l: Lang) => (l === 'en' ? EN : DE);
/** Öffnet das Handbuch in einem neuen Fenster (kein Netzwerkzugriff, alles inline) */
export function openManual(l: Lang) {
  const w = window.open('', '_blank');
  if (!w) return false;
  const css = 'body{font:15px/1.55 system-ui,sans-serif;max-width:50rem;margin:2rem auto;padding:0 1rem;color:#1b1f24;background:#fff}h1{font-size:1.7rem}h2{font-size:1.2rem;margin-top:2rem;border-bottom:1px solid #d0d7de;padding-bottom:.2rem}code{background:#eef1f4;padding:0 .3em;border-radius:3px}a{color:#0b61c4}@media(prefers-color-scheme:dark){body{background:#14171b;color:#dfe4ea}h2{border-color:#3a414c}code{background:#262b33}a{color:#7ab4ff}}';
  w.document.open();
  w.document.write(`<!doctype html><html lang="${l}"><head><meta charset="utf-8"><title>aRec ${l === 'en' ? 'manual' : 'Handbuch'}</title><style>${css}</style></head><body>${mdToHtml(manualMd(l))}</body></html>`);
  w.document.close();
  return true;
}
