# Implementierungsplan aRec

Status ehrlich geführt: Milestone 0 ist der Stand dieses Scaffolds, alles andere offen.
Die Milestone-Nummern werden in SPECIFICATION.md referenziert.

Der Prototyp in `web/` (React, auf Basis von audio-ui, MIT) simuliert die Bedienung
vollständig im Browser ohne Backend: Auswahlmodell, Undo/Redo, Tastaturkürzel, Projekt-
JSON/ZIP, Formate (Stand Runde 2: 3.0 und 7.1.4; Runde 3 ergänzt 7.1, 4.0 Quadro, Ambisonics), Ringaufnahme und CSV-Namen. Diese Funktionen sind damit
nur als Oberfläche gezeigt, nicht umgesetzt. Die Milestones 4 bis 13 und 14 bis 16 verbinden sie
mit dem Backend.

Runde 3 (31.12.2026): neue Punkte sind in bestehende Milestones eingeordnet oder haben die
neuen Milestones 14 bis 16. Die Abnahme ist jetzt Milestone 17 (bisher 14); die übrigen
Nummern bleiben. Das Kanal-Delay-Konzept (SPECIFICATION.md 3.5) ist nur Vorschlag und hat
keinen Milestone.

## Milestones

| # | Milestone | Inhalt | Status |
|---|---|---|---|
| 0 | Scaffold | Workspace, Config, /livez /readyz /metrics, SIGTERM, Docker, CI | in Arbeit (dieser Stand) |
| 1 | Engine-Kern | MXL lesen, Record-Writer-Thread, Mono-Datei pro Kanal, Takt als Sample-Index | offen |
| 2 | NMOS | Receiver (Eingangs-Slot ohne feste Kanalzahl, Format aus der Verbindung, SPECIFICATION 3.6) und Sender je Spur, Health/Metrics/Shutdown vollständig | offen |
| 3 | API + WebSocket | Transport, Meter, Live-Peaks | offen |
| 4 | Web-UI | Anbindung des Prototyps in `web/` (Prototyp simuliert alles) | offen |
| 5 | Takes | Take-Dialog mit Namensvorschlag, Take-Automatik, Bibliothek, Marker; Clip-Status gut/schlecht pro Clip (5.1), Take aus der Library zurück auf die Timeline (5.2), Seitenpanel | offen |
| 6 | Spuren und Formate | Gruppe/Spur erstellen, Farben, Formate inkl. 3.0, 4.0 Quadro, 4.0 Ambisonics, 7.1, 7.1.4 (2.1), CSV-Namen mit Spalte Format (Export/Import), Spurliste breiter und per Ziehen einstellbar, Gruppenbalken | offen |
| 7 | Schnitt und Auswahl | Cut/Edit nicht-destruktiv, Auswahlmodell (Klick, Shift, Strg, Rechteck), Stufen Gruppe/Block/Kanal, Verschieben auch auf andere Spuren (Kanalzeilen als Ziel, Strg-Ziehen kopiert, verweigerter Drop); Schnittcursor getrennt vom Aufnahmekopf im Edit-Mode (6.5); Bereich mit Gain-/Fade-Griffen und Loop (4.1) | offen |
| 8 | Undo und Kürzel | Undo/Redo (nur Bearbeitung), frei belegbare Tastaturkürzel mit Lernmodus | offen |
| 9 | Timeline/Timecode | LTC-Receiver | offen |
| 10 | WebRTC | Mithören (Opus, MediaMTX, WHEP), Abhörmischung pro Sitzung (nur Kanalwahl), Downmix ab 3.0 nach BS.775 mit Preset-Format und `/downmix`-API, weicher Limiter nur im Hörzweig (8.1); Anzeige-Verzögerung Automatisch/An/Aus (8.1.1) | offen |
| 11 | Export und Projekt | BWF/RF64 Mehrkanal; Projekt als JSON plus Audio-ZIP, Import; Export-Dialog (Marker bis Marker, mehrere Abschnitte, Kopie, 9.1); Export während der Aufnahme im Edit-Mode, gedrosselt (9.2); Ambisonics-Name im iXML | offen |
| 12 | Ringaufnahme | Segmente, Zeit-/Speicherlimit, Schutz guter Takes, Anzeige | offen |
| 13 | Modi | Edit-Modus / Show-Modus (Sperren für Ringaufnahme, Marker löschen, Format, Bearbeiten während der Aufnahme, Export, Lernen); Durchschleifen pro Spur bedienbar im Show-Modus (3.4) | offen |
| 14 | Lernen | Lernen für beliebige Funktionen, Liste, Doppelbelegung, JSON Export/Import, Web MIDI (6.7) | offen |
| 15 | Oberfläche und Handbuch | Sprache Deutsch/Englisch, Hell/Dunkel/System, Handbuch (Markdown, zweisprachig, neues Fenster), Tastaturdialog ohne Überlagerung, Ringaufnahme-Dialog (13.1) | offen |
| 16 | Anzeigen | CPU/RAM (Prozess, System) und Füllstand des Schreibpuffers (8.3), Durchschleifen (3.4), Anzeige-Verzögerung beim Mithören (8.1.1) | offen |
| 17 | Abnahme | V1-V14 prüfen, dann v1.0.0 | offen |

Reihenfolge: Lernen, Oberfläche und Anzeigen (14 bis 16) setzen auf Web-Oberfläche und API (3, 4) auf. Takes und Spurverwaltung (5, 6) brauchen nur Engine und API; Schnitt (7)
braucht die Spur- und Clipmodelle aus 5 und 6; Undo (8) setzt auf den Bearbeitungsbefehlen
aus 7 auf; Export/Projekt (11) braucht die fertigen Modelle; die Ringaufnahme (12) braucht
Takes, Writer und Freispeicher-Metriken; die Modi (13) sperren zuletzt die Funktionen aus
5 bis 12.

## Plattform-Vertrag V1-V14

Regeltexte gekürzt aus dem aPlay-Plattformvertrag (Projektdokument `claude/SPECIFICATION.md`
von aPlay), angepasst auf aRec: Präfix `mxl_recorder_`, `RECORDER_RT_PRIORITY`, Sender und
Receiver pro Spur (Eingangs-Slot ohne feste Kanalzahl, SPECIFICATION 3.6), dazu ein Receiver für Timecode.

Statuslogik: "erfüllt" nur, wenn Code UND ein Test existieren und die ganze Regel abdeckt.
Teilweise Abdeckung ist "Lücke" mit Vermerk, was existiert. Stand: Milestone 0, keine Regel
ist vollständig erfüllt. N/A gibt es derzeit nicht.

| ID | Regel | Status | Evidenz |
|---|---|---|---|
| V1 | Konfiguration: alles aus env, optional JSON-Datei; Vorrang env > Datei > Default; unbekannte Variablen ignorieren, ungültige Werte Exit 78; Einstellungstabelle mit Default und Wirkung (sofort/Neustart); Zustand unter `STATE_DIR`, Aufnahmen unter `LIBRARY_DIR`; Geheimnisse nie in Log oder Export | Lücke | Vorhanden und getestet: Vorrang `config.rs:139-145` (Test `config.rs:335`), leere Werte `config.rs:344`, unbekannte Dateischlüssel abgelehnt `config.rs:128-138` (Test `config.rs:408`), Exit 78 `lib.rs:13`, `main.rs:11-19` (Test `cli.rs:65`), `API_TOKEN` redigiert `config.rs:64-84` (Test `config.rs:415`). Lücke: Spalte "Wirkung" fehlt in SPECIFICATION.md Abschnitt 11 und README; `STATE_DIR` und `LIBRARY_DIR` werden nur gelesen, nicht verwendet; Export ohne Geheimnisse nicht prüfbar (kein Export) |
| V2 | MXL-Domains und Flows: `MXL_DOMAIN_SCAN_PATH`, eigene Ausgangs-Domain (anlegen, nie fremde beschreiben), `MXL_HISTORY_DURATION_NS`, float32 48 kHz, `maxCommitBatchSizeHint`, Prüfung CLOCK_TAI minus CLOCK_REALTIME = 37 s | Lücke | Nur Einstellungen geparst: `config.rs:166-172` (Defaults getestet `config.rs:325-327`). Kein MXL-Code, keine Domain, keine Uhrprüfung |
| V3 | NMOS-Identität: `NMOS_SEED` leitet alle IDs deterministisch ab (UUIDv5), stabile Spurschlüssel, `NMOS_LABEL`, `NMOS_TAGS`, stabile Sender-Labels, Label-Änderung sofort an Registry | Lücke | Nur Einstellungen geparst: `NMOS_SEED/LABEL/TAGS` `config.rs:157-159`, Tags-Validierung `config.rs:281-295` (Test `config.rs:391-392`). Keine ID-Ableitung, kein NMOS |
| V4 | Registry ohne DNS-SD: `NMOS_REGISTRY_ADDRESS/_PORT`, `NMOS_QUERY_ADDRESS` (Default Registry-Adresse), `NMOS_QUERY_PORT` (Default Registrierungsport + 1), `NMOS_DNS_SD` Default false | Lücke | Nur Einstellungen geparst: `config.rs:161-165`, Default `NMOS_DNS_SD=false` getestet `config.rs:324`. Query-Defaults (Adresse, Port + 1) nicht umgesetzt; keine Registrierung |
| V5 | Nur IP-Adressen: angekündigt wird nur ein IP-Literal aus `NMOS_HOST_ADDRESS` (Default erste IPv4 ausser Loopback), nie Hostname, `0.0.0.0`, `127.0.0.1` | Lücke | `NMOS_HOST_ADDRESS` wird als Text gelesen `config.rs:160`, ohne IP-Prüfung. Keine Ankündigung |
| V6 | Ports: jeder Port per env einstellbar (`WEB_PORT`, `NMOS_PORT` mit NMOS-WebSocket auf `NMOS_PORT`+1, Ports fürs Vorhören), keine festen Ports; Bind-Fehler Exit 75 | Lücke | Vorhanden und getestet: `WEB_PORT` `config.rs:155` (Test `config.rs:335`), Portprüfung `config.rs:228-239` (Test `config.rs:382`), Bind-Fehler Exit 75 `main.rs:54-59`, `lib.rs:15` (Test `cli.rs:73`). Lücke: `NMOS_PORT` nur geparst, kein NMOS-Server; Vorhör-Ports (`MEDIAMTX_*_PORT`, `PREVIEW_PATH_PREFIX`) nur geparst, kein MediaMTX. Defaults 8210, 3362, 8974/8619/8219 (Entscheidung von Jan, 31.12.2026, gegen die Port-Übersicht des Stacks prüfen) |
| V7 | Health und Metriken: `/livez`; `/readyz` 200 erst wenn Flows angelegt und Node registriert; `/metrics` auf dem Web-Port, Präfix `mxl_recorder_`, mindestens Zustand, Unterläufe des Schreib-Threads, Puffer-Füllstand, Edit-/Show-Mode, freier Speicher, Fehler pro Ursache | Lücke | Vorhanden und getestet: Routen `http.rs:64-70`, Tests `http.rs:167-207`, Metriken `build_info` und `mode` `http.rs:85-104` (Test `http.rs:185`, Präfix aller Zeilen geprüft). Lücke: `/readyz` wird in `main.rs:61` sofort auf bereit gesetzt, ohne Flows/Registry; Metriken zu Schreib-Thread, Puffer, Speicher, Fehlern fehlen |
| V8 | Sauberes Beenden: SIGTERM innerhalb `SHUTDOWN_TIMEOUT_S`, Aufnahme sauber schliessen (Dateiköpfe), MXL-Writer freigeben, Node abmelden, `MXL_CLEANUP_ON_EXIT`, Exit 143, MediaMTX-Kindprozess beenden | Lücke | Vorhanden und getestet: SIGTERM-Handler `main.rs:93-101`, Drain mit Timeout `http.rs:125-146`, Exit 143 `lib.rs:17` (Tests `cli.rs:81-108`, `http.rs:209-216`). `/readyz` wird beim Beenden auf nicht bereit gesetzt `main.rs:86`. Lücke: Aufnahme, MXL, Registry, Cleanup, MediaMTX existieren noch nicht; `SHUTDOWN_TIMEOUT_S`-Ablauf nicht getestet |
| V9 | IS-05 (BCP-007-03): Sender melden `mxl_domain_id`, `mxl_flow_id`, respektieren `master_enable`; Receiver nehmen gestageten PATCH an; Routing-Anzeige liest die Query API | Lücke | Nichts vorhanden |
| V10 | Export/Import: `GET /api/v1/config/export` (JSON mit Einstellungen, Spuren, Gruppen, Clips, Takes, Marker, Formatversion), `POST /api/v1/config/import` nur im Edit-Mode ohne Geheimnisse, zusätzlich ZIP-Paket (Endpunkte TODO_) | Lücke | Nichts im Backend. Der Prototyp in `web/` simuliert Projekt-JSON und ZIP nur im Browser (kein Beleg für den Vertrag) |
| V11 | Zustand und Medien getrennt: `STATE_DIR` (SQLite, Online-Backup-API) und `LIBRARY_DIR` auf eigenen Volumes; stabile IDs, relative Pfade; Uploads temporär, in Stücken | Lücke | Getrennte Verzeichnisse als Einstellungen und Volumes: `config.rs:153-154`, `docker/Dockerfile:22`, `deploy/k8s/deployment.yaml:45-46` (Beispiel). Keine Speicherung, kein SQLite, keine Uploads |
| V12 | Echtzeit und Ressourcen: Nicht-Root uid/gid 1000, Root-Dateisystem nur lesbar; Echtzeit opt-in per `RECORDER_RT_PRIORITY` (SCHED_FIFO bis 49, `cap_sys_nice+p`, sonst SCHED_OTHER, Warnung, Metrik `mxl_recorder_realtime` = 0); CPU-Pinning; Guaranteed QoS; Speichercheck gegen cgroup; Audio-Thread schreibt nie selbst auf Platte | Lücke | Vorhanden: Nicht-Root im Image `docker/Dockerfile:20-25` und im Beispiel-Manifest `deploy/k8s/deployment.yaml:20,41` (kein automatischer Test, CI startet das Image nur mit `--version`, `ci.yaml:33`); `RECORDER_RT_PRIORITY` geparst, Grenzen getestet `config.rs:265-278`, `config.rs:372`. Lücke: kein Anwenden der Priorität, keine Capability, kein Pinning, keine Metrik `mxl_recorder_realtime`, kein Speichercheck, kein Audio-Thread |
| V13 | Widgets: `GET /widgets`, `GET /widget/<id>` mit theme, Einbetten nur für `WIDGET_FRAME_ANCESTORS` (CSP `frame-ancestors`, ungültiger Wert Exit 78), CORS mit `Vary: Origin`, 400/404/405, postMessage, WebSocket, Doppeltipp bei Panic/Stop; Vorschlag `transport`, `meters`, `tracks` | Lücke | Nur Einstellung `WIDGET_FRAME_ANCESTORS` mit Default `'self'` gelesen `config.rs:182` (Test `config.rs:331`). Keine Validierung, keine Routen, kein CSP-Header |
| V14 | Abnahme und v1.0.0: diese Tabelle mit Regel, Status, Beleg; v1.0.0 erst, wenn jede Regel erfüllt oder begründet N/A ist; ab 1.0.0 stabile Einstellungen, API, Labels, Verhalten | Lücke | Tabelle vorhanden (dieser Abschnitt). Abnahme ist Milestone 17 (bisher 14), offen. CI: `.github/workflows/ci.yaml:17-19`; Release-Workflow prüft Tag gegen `Cargo.toml` und CHANGELOG `.github/workflows/container.yaml:20-28` |

Zusammenfassung: 0 erfüllt, 14 Lücke (teilweise berührt: V1, V6, V7, V8, V12), 0 N/A.
Zeilenangaben beziehen sich auf den Stand von Milestone 0 und müssen bei Änderungen am
Code nachgeführt werden.
