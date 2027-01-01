# Implementierungsplan aRec

Status ehrlich geführt: Milestone 0 ist das Scaffold, Milestone 1 der Engine-Kern, Milestone 2 zur Hälfte
umgesetzt (Receiver-Teil), Milestone 3 (Backend: Verdrahtung, REST-API, WebSocket; Branch `m3-api-wiring`)
ist umgesetzt und im Review; alles andere offen.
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
| 0 | Scaffold | Workspace, Config, /livez /readyz /metrics, SIGTERM, Docker, CI | umgesetzt |
| 1 | Engine-Kern | MXL lesen, Record-Writer-Thread, Mono-Datei pro Kanal, Takt als Sample-Index | umgesetzt im Modul `engine` (`crates/arec-core/src/engine/`), getestet mit Attrappe und mit echtem libmxl (nur lokal, `MXL_LIB_PATH`). In Milestone 3 verdrahtet (`control.rs`, `main.rs`), Metriken und API dort. Annahmen: A1 bis A8 unten |
| 2 | NMOS | Receiver (Eingangs-Slot ohne feste Kanalzahl, Format aus der Verbindung, SPECIFICATION 3.6) und Sender je Spur, Health/Metrics/Shutdown vollständig | in Arbeit: **Receiver-Teil umgesetzt** (Slot-Registry, IS-04/IS-05, Registrierung, Persistenz, `/readyz`, Shutdown; Abschnitt "Milestone 2, Stand"). Engine angebunden in Milestone 3. Offen: Sender je Spur |
| 3 | API + WebSocket | Transport, Meter, Live-Peaks | Backend umgesetzt (Abschnitt "Milestone 3, Stand"): Verdrahtung, REST-API (Entwurf, SPECIFICATION 12.2), WebSocket, Persistenz, `/readyz`, `/metrics`. Offen: Authentisierung (`TODO_`), Bestätigung der Namen |
| 4 | Web-UI | Anbindung des Prototyps in `web/` (Prototyp simuliert alles) | offen |
| 5 | Takes | Take-Dialog mit Namensvorschlag, Take-Automatik, Bibliothek, Marker; Clip-Status gut/schlecht pro Clip (5.1), Take aus der Library zurück auf die Timeline (5.2), Seitenpanel | Backend teilweise umgesetzt (Abschnitt "Milestones 5 bis 8, Stand"): Take-Eigenschaften, Marker, Clip-Status, Timeline. Offen: Take-Automatik aus, Oberfläche |
| 6 | Spuren und Formate | Gruppe/Spur erstellen, Farben, Formate inkl. 3.0, 4.0 Quadro, 4.0 Ambisonics, 7.1, 7.1.4 (2.1), CSV-Namen mit Spalte Format (Export/Import), Spurliste breiter und per Ziehen einstellbar, Gruppenbalken | Backend teilweise (Gruppen, Spurfarbe, Reihenfolge); offen: CSV, Formatwahl für nicht verbundene Slots, Oberfläche |
| 7 | Schnitt und Auswahl | Cut/Edit nicht-destruktiv, Auswahlmodell (Klick, Shift, Strg, Rechteck), Stufen Gruppe/Block/Kanal, Verschieben auch auf andere Spuren (Kanalzeilen als Ziel, Strg-Ziehen kopiert, verweigerter Drop); Schnittcursor getrennt vom Aufnahmekopf im Edit-Mode (6.5); Bereich mit Gain-/Fade-Griffen und Loop (4.1) | Backend umgesetzt (Abschnitt "Milestones 5 bis 8, Stand"): Kommandos mit Stufen, Verschieben auf andere Spuren und Kanalzeilen, Bereichsbefehle, Hüllkurven. Offen: Oberfläche, Schnittcursor (nur Oberfläche) |
| 8 | Undo und Kürzel | Undo/Redo (nur Bearbeitung), frei belegbare Tastaturkürzel mit Lernmodus | Undo/Redo im Backend umgesetzt (12.7); Tastaturkürzel und Lernen offen |
| 9 | Timeline/Timecode | LTC-Receiver | offen |
| 10 | WebRTC | Mithören (Opus, MediaMTX, WHEP), Abhörmischung pro Sitzung (nur Kanalwahl), Downmix ab 3.0 nach BS.775 mit Preset-Format und `/downmix`-API, weicher Limiter nur im Hörzweig (8.1); Anzeige-Verzögerung Automatisch/An/Aus (8.1.1) | Backend umgesetzt (Abschnitt "Milestone 10, Stand"): Hörsitzungen, Downmix-Preset und `/downmix`-API, RTSP-Publish, WHEP-Proxy, eingebauter MediaMTX, Metriken. Offen: Oberfläche, Anzeige-Verzögerung (8.1.1), Hören aufgenommener Dateien, Ambisonics-Downmix |
| 11 | Export und Projekt | BWF/RF64 Mehrkanal; Projekt als JSON plus Audio-ZIP, Import; Export-Dialog (Marker bis Marker, mehrere Abschnitte, Kopie, 9.1); Export während der Aufnahme im Edit-Mode, gedrosselt (9.2); Ambisonics-Name im iXML | Export-Renderer und Job-API im Backend umgesetzt (Abschnitt "Milestone 11, Stand (Export)"). Offen: Projekt als JSON plus Audio-ZIP, Import, Oberfläche |
| 12 | Ringaufnahme | Segmente, Zeit-/Speicherlimit, Schutz guter Takes, Anzeige | Backend umgesetzt (Abschnitt "Milestone 12 und 13, Stand"): Engine, API, WebSocket, Persistenz, Metriken-Vorschlag. Offen: Web-UI-Anbindung, Schutz durch Marker/Auswahl (`TODO_`, Marker ab Milestone 5) |
| 13 | Modi | Edit-Modus / Show-Modus (Sperren für Ringaufnahme, Marker löschen, Format, Bearbeiten während der Aufnahme, Export, Lernen); Durchschleifen pro Spur bedienbar im Show-Modus (3.4) | teilweise: Sperre der Ringaufnahme-Einstellung und bedienbares Durchschleifen umgesetzt (Abschnitt "Milestone 12 und 13, Stand"); die übrigen Sperren offen |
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
Teilweise Abdeckung ist "Lücke" mit Vermerk, was existiert. Stand: Milestone 3 (Backend), ergänzt um Milestone 10 in V6 bis V8. N/A gibt es derzeit nicht.

| ID | Regel | Status | Evidenz |
|---|---|---|---|
| V1 | Konfiguration: alles aus env, optional JSON-Datei; Vorrang env > Datei > Default; unbekannte Variablen ignorieren, ungültige Werte Exit 78; Einstellungstabelle mit Default und Wirkung (sofort/Neustart); Zustand unter `STATE_DIR`, Aufnahmen unter `LIBRARY_DIR`; Geheimnisse nie in Log oder Export | Lücke | Vorhanden und getestet: Vorrang `config.rs` (Test `config.rs` "precedence"), leere Werte, unbekannte Dateischlüssel abgelehnt, Exit 78 `lib.rs:13`, `main.rs:11-19` (Test `cli.rs:129`), `API_TOKEN` redigiert (Test in `config.rs`). M3: `STATE_DIR` enthält `inputs.json` (mit `armed`), `connections.json`, `node-id` (Tests `api_tests.rs:722`, `cli.rs:232`), `LIBRARY_DIR` enthält die Takes und wird von `/readyz` geprüft (`control.rs:582`, Test `api_tests.rs:624`); neue Einstellung `MXL_LIB_PATH` (Vorschlag, Test `config.rs` "mxl_lib_path_is_a_directory_or_off"). Lücke: Spalte "Wirkung" (sofort/Neustart) fehlt in SPECIFICATION.md Abschnitt 11 (in `docs/configuration.md` steht "Effect today", nicht dieselbe Angabe); Export ohne Geheimnisse nicht prüfbar (kein Export) |
| V2 | MXL-Domains und Flows: `MXL_DOMAIN_SCAN_PATH`, eigene Ausgangs-Domain (anlegen, nie fremde beschreiben), `MXL_HISTORY_DURATION_NS`, float32 48 kHz, `maxCommitBatchSizeHint`, Prüfung CLOCK_TAI minus CLOCK_REALTIME = 37 s | Lücke | Vorhanden: libmxl wird zur Laufzeit geladen `engine/libmxl.rs:21`, Flow-Leser mit Kanalzahl, 48-kHz-Prüfung und Label `engine/libmxl.rs:69-133`, Lesen als float32 auf dem Index der Plattform-Uhr (CLOCK_TAI x 48000) `engine/source.rs:20-58`, `engine/reader.rs:146`; Uhrprüfung gegen 37 s `engine/source.rs:82` (Test `engine/source.rs:211`: nur Konsistenz, die Entwicklungsumgebung hat Offset 0). M3: `MXL_DOMAIN_SCAN_PATH` und `MXL_LIB_PATH` kommen aus den Einstellungen in die Engine (`control.rs:240`), Ende-zu-Ende mit echtem libmxl: Flow lesen, aufnehmen, Dateien sample-genau (`crates/arec/tests/e2e_mxl.rs:268`, lokal ausgeführt, in der CI übersprungen). Lücke: Uhrprüfung wird beim Start nicht aufgerufen, ihre Folge ist nicht festgelegt (`TODO_`, A6); keine eigene Ausgangs-Domain (kein Sender), `MXL_HISTORY_DURATION_NS` und `maxCommitBatchSizeHint` ungenutzt |
| V3 | NMOS-Identität: `NMOS_SEED` leitet alle IDs deterministisch ab (UUIDv5), stabile Spurschlüssel, `NMOS_LABEL`, `NMOS_TAGS`, stabile Sender-Labels, Label-Änderung sofort an Registry | Lücke | Receiver-Teil: Ids aus `NMOS_SEED` (UUIDv5 in `mxl-nmos`, Node-Id aus dem Seed, Receiver-Id aus Node-Id und Schlüssel), stabile Schlüssel `in-<n>`, nie wiederverwendet (`inputs.rs:32`, `inputs.rs:373`, `state.rs:76`), Node-Id ohne Seed in `STATE_DIR/node-id` (`nmos.rs:92`), `NMOS_LABEL`, `NMOS_TAGS` (`nmos.rs:53`), Receiver-Label `<NMOS_LABEL> Eingang N` (`nmos.rs:110`). Tests: `nmos.rs:602` (gleiche Ids und Labels nach Neustart mit gleichem Seed, andere Ids bei anderem Seed), `inputs.rs:882`, `inputs.rs:902` (Schlüssel nie wiederverwendet, auch nach Neustart), `nmos.rs:467`. Neue Receiver und Löschungen gehen sofort an die Registry (Test `nmos_node.rs:568`). Lücke: Sender je Spur (stabile Sender-Labels) fehlen; Änderung von `NMOS_LABEL` im Betrieb nicht getestet (Label wirkt beim Start)
| V4 | Registry ohne DNS-SD: `NMOS_REGISTRY_ADDRESS/_PORT`, `NMOS_QUERY_ADDRESS` (Default Registry-Adresse), `NMOS_QUERY_PORT` (Default Registrierungsport + 1), `NMOS_DNS_SD` Default false | erfüllt | Einstellungen `NMOS_REGISTRY_ADDRESS/_PORT`, `NMOS_QUERY_ADDRESS/_PORT`, `NMOS_DNS_SD` werden an `mxl_nmos::Settings` übergeben (`nmos.rs:53`); Query-Adresse Standard = Registry-Adresse, Query-Port Standard = Registry-Port + 1 (Logik in `mxl-nmos`), Test `nmos.rs:467` (Standard), `nmos.rs:498` (Überschreiben, Fehlerfälle, Exit 78 mit Schlüssel); `NMOS_DNS_SD` Standard false (`config.rs`, Test `config.rs:354`), `true` wird abgelehnt, solange der Build das Feature `dns-sd` nicht hat (Abweichung D3). Registrierung gegen Mini-Registry: POST `/resource` (Node zuerst), Heartbeat, Query-Bereitschaft, DELETE beim Beenden: `nmos_node.rs:568`
| V5 | Nur IP-Adressen: angekündigt wird nur ein IP-Literal aus `NMOS_HOST_ADDRESS` (Default erste IPv4 ausser Loopback), nie Hostname, `0.0.0.0`, `127.0.0.1` | Lücke | `NMOS_HOST_ADDRESS` wird von `mxl-nmos` als IPv4-Literal geprüft (kein Name, nicht `0.0.0.0`, nicht Loopback), Fehler = Exit 78 mit Schlüssel: `nmos.rs:53`, Tests `nmos.rs:498`, `cli.rs:175`. Angekündigt wird nur diese Adresse (`href`, `api.endpoints`): Test `nmos_node.rs:328` (erster Test, Abschnitt "V5"). Lücke: der Standard "erste IPv4 ausser Loopback" liegt in `mxl-nmos` und wird hier nicht getestet (hängt von der Maschine ab); Adressen ausserhalb des Nodes (Vorhören, SDP) gibt es noch nicht
| V6 | Ports: jeder Port per env einstellbar (`WEB_PORT`, `NMOS_PORT` mit NMOS-WebSocket auf `NMOS_PORT`+1, Ports fürs Vorhören), keine festen Ports; Bind-Fehler Exit 75 | Lücke | `WEB_PORT` und `NMOS_PORT` einstellbar; Portprüfung `config.rs:254-266`; Bind-Fehler des Web-Ports `main.rs:66-71` und des NMOS-Ports `main.rs:83` (`nmos.rs:402`) enden mit Exit 75 (Tests `cli.rs:137`, `cli.rs:185`). Lücke: der NMOS-WebSocket auf `NMOS_PORT`+1 fehlt (`mxl-nmos` hat keinen, Annahme A2); Vorhör-Ports: M10 startet den eingebauten MediaMTX (RTSP und WHEP nur auf Loopback, ICE-UDP), Bind-Fehler eines dieser Ports endet mit Exit 75 (Test `cli.rs` `a_taken_port_of_the_built_in_mediamtx_exits_75`), sofern das Programm vorhanden ist; `PREVIEW_PATH_PREFIX` wird geprüft (Exit 78, Test `config.rs` `the_path_prefix_is_checked_and_trimmed`). Defaults 8210, 3362, 8974/8619/8219 (Entscheidung von Jan, 31.12.2026, gegen die Port-Übersicht des Stacks prüfen). M3: auf dem Web-Port liegen zusätzlich die REST-API und der WebSocket (`/api/v1`), keine neuen Ports
| V7 | Health und Metriken: `/livez`; `/readyz` 200 erst wenn Flows angelegt und Node registriert; `/metrics` auf dem Web-Port, Präfix `mxl_recorder_`, mindestens Zustand, Unterläufe des Schreib-Threads, Puffer-Füllstand, Edit-/Show-Mode, freier Speicher, Fehler pro Ursache | Lücke | `/livez` und `/metrics` `http.rs`; M3: `/readyz` ist 503, bis die Registry den Node angenommen hat (mit Registry), `STATE_DIR` und `LIBRARY_DIR` beschreibbar sind und libmxl geladen ist, mit Grund im Text (`control.rs:549`, `control.rs:582`; Tests `api_tests.rs:586` (ohne libmxl), `api_tests.rs:624` (Bibliothek nicht beschreibbar), `cli.rs:280`, `cli.rs:198` (Registry), `nmos_node.rs:649`). `/metrics` liefert Zustand (`_recording`, `_engine_available`, `_nmos_registered`, `_inputs`, `_connected_channels`), Unterläufe des Schreib-Threads (`_overrun_frames_total`), Quellenlücken, Puffer-Füllstand, Modus, freien Speicher, Fehler pro Ursache (`_errors_total{cause}`), `_realtime`, M10 dazu `_monitor_sessions`, `_monitor_dropped_frames_total` und mit eingebautem MediaMTX `_mediamtx_running`, `_mediamtx_restarts_total` (Test `api_tests.rs` `metrics_name_the_monitor_...`) (`control.rs:1081`, Test `api_tests.rs:680`, Präfix aller Zeilen geprüft). Lücke: "Flows angelegt" fehlt, solange es keine Sender-Flows gibt (Milestone 2, Sender); die Metriknamen sind Vorschlag (SPECIFICATION 12.1), nicht bestätigt; Ringaufnahme-, CPU/RAM-Metriken fehlen (`TODO_`) |
| V8 | Sauberes Beenden: SIGTERM innerhalb `SHUTDOWN_TIMEOUT_S`, Aufnahme sauber schliessen (Dateiköpfe), MXL-Writer freigeben, Node abmelden, `MXL_CLEANUP_ON_EXIT`, Exit 143, MediaMTX-Kindprozess beenden | Lücke | Vorhanden und getestet: SIGTERM/SIGINT-Handler `main.rs`, Drain mit Timeout `http.rs`, Exit 143 (Test `cli.rs:145`, `http.rs`), `/readyz` wird beim Beenden auf nicht bereit gesetzt. M3: beim Signal schliessen `Recorder::begin_shutdown` (WebSockets zu, Änderungen 503) und `Recorder::shutdown` den laufenden Take (Restdaten, Dateiköpfe final, `take.json` vollständig, `Engine::shutdown` in `spawn_blocking` mit der Zeitgrenze `SHUTDOWN_TIMEOUT_S`, `control.rs:1057-1080`, `main.rs:108`), danach meldet `InputNode::shutdown` den Node ab (Node zuletzt); Tests `api_tests.rs:990` (Take wird geschlossen, Manifest `complete`), `api_tests.rs:953` (Sockets 1001, Änderungen 503), `engine/tests.rs:393`, Ende-zu-Ende mit echtem libmxl: SIGTERM während des Takes, Dateien vollständig, Exit 143 (`e2e_mxl.rs:268`, lokal), `nmos_node.rs:568` (DELETE-Reihenfolge), `nmos_node.rs:501`, `cli.rs:198` (143 mit nicht erreichbarer Registry). M10: Hörsitzungen werden beim Beenden gestoppt, der MediaMTX-Kindprozess mit dem Schliessignal beendet (Tests `cli.rs` `the_built_in_mediamtx_runs_as_a_child_and_ends_with_sigterm`, `monitor/mediamtx.rs` `the_child_is_started_restarted_and_stopped`). Lücke: MXL-Writer (kein Sender) und `MXL_CLEANUP_ON_EXIT` existieren nicht; das Überschreiten von `SHUTDOWN_TIMEOUT_S` (hängende Registry, langsamer Writer) ist nicht getestet: die Engine wird dann nur mit einer Warnung weiterlaufen gelassen und der Prozess endet nach `rt.shutdown_timeout(1 s)` |
| V9 | IS-05 (BCP-007-03): Sender melden `mxl_domain_id`, `mxl_flow_id`, respektieren `master_enable`; Receiver nehmen gestageten PATCH an; Routing-Anzeige liest die Query API | Lücke | Receiver-Teil: gestagter PATCH, `activate_immediate`, `master_enable` `false` löst den Flow, Ablehnungen (500 mit Begründung, `active` unverändert), Domain muss sichtbar sein (400), `constraints` nennen die sichtbare Domain: `nmos_node.rs:393`, `nmos_node.rs:443`, `nmos_node.rs:485`; Aktivierungsregeln `inputs.rs:444`, Tests `inputs.rs:966` (64 Kanäle), `inputs.rs:1049` (Sperre), `inputs.rs:1098`. Routing-Anzeige liest die Query API nur für den Sender-Namen (`nmos.rs:179-208`, Test `nmos_node.rs:568`). M3: die Engine hängt hinter `FlowAttach` (`control.rs:165`), IS-05 gegen den echten Prozess mit echtem Flow: PATCH verbindet, 7.1 mit 8 Kanälen, Sperre bei scharfem Eingang (500 mit "armed"), Verbindung nach Neustart zurück (`e2e_mxl.rs:268`, lokal). Lücke: Sender (`mxl_domain_id`, `mxl_flow_id`, `master_enable`) gibt es noch nicht |
| V10 | Export/Import: `GET /api/v1/config/export` (JSON mit Einstellungen, Spuren, Gruppen, Clips, Takes, Marker, Formatversion), `POST /api/v1/config/import` nur im Edit-Mode ohne Geheimnisse, zusätzlich ZIP-Paket (Endpunkte TODO_) | Lücke | Nichts im Backend. Der Prototyp in `web/` simuliert Projekt-JSON und ZIP nur im Browser (kein Beleg für den Vertrag) |
| V11 | Zustand und Medien getrennt: `STATE_DIR` (SQLite, Online-Backup-API) und `LIBRARY_DIR` auf eigenen Volumes; stabile IDs, relative Pfade; Uploads temporär, in Stücken | Lücke | Getrennte Verzeichnisse als Einstellungen und Volumes: `config.rs`, `docker/Dockerfile:22`, `deploy/k8s/deployment.yaml:45-46` (Beispiel). M3: Zustand der Eingänge als atomar geschriebene JSON-Dateien in `STATE_DIR` (`state.rs`), Takes als Verzeichnisse mit relativen Dateinamen in `LIBRARY_DIR` (`takes.rs`). Lücke: kein SQLite und keine Online-Backup-API (Entscheidung offen), keine Uploads |
| V12 | Echtzeit und Ressourcen: Nicht-Root uid/gid 1000, Root-Dateisystem nur lesbar; Echtzeit opt-in per `RECORDER_RT_PRIORITY` (SCHED_FIFO bis 49, `cap_sys_nice+p`, sonst SCHED_OTHER, Warnung, Metrik `mxl_recorder_realtime` = 0); CPU-Pinning; Guaranteed QoS; Speichercheck gegen cgroup; Audio-Thread schreibt nie selbst auf Platte | Lücke | Vorhanden: Nicht-Root im Image `docker/Dockerfile:20-25` und im Beispiel-Manifest `deploy/k8s/deployment.yaml:20,41` (kein automatischer Test, CI startet das Image nur mit `--version`, `ci.yaml:33`); `RECORDER_RT_PRIORITY` geparst, Grenzen getestet. M1: SCHED_FIFO wird im Lese-Thread angewendet, sonst Warnung auf stderr und Zähler `threads_failed` `engine/reader.rs:257-296`; `RealtimeStatus::is_realtime` `engine/mod.rs:220`, Test `engine/tests.rs:425` (beide Fälle, je nach Rechten); Lese-Thread ohne Allokation nachgewiesen mit zählendem Allocator `engine/reader.rs:433`, `engine/reader.rs:444` (Attrappe) und `tests/engine_mxl.rs:241` (echtes libmxl, lokal); keine Sperren und kein Logging im Schritt (Code-Durchsicht `engine/reader.rs:146-190`); Schreiben nur im Writer-Thread `engine/writer.rs`. M3: die Metrik `mxl_recorder_realtime` wird exportiert (`control.rs:1081`, Test `api_tests.rs:680`: Wert 0 ohne Rechte). Der Abtast-Thread für Pegel und Status ist ein eigener Thread und berührt den Lese-Thread nur über Atomics. Lücke: `cap_sys_nice+p` nicht im Image, kein CPU-Pinning, kein Speichercheck gegen cgroup; das Anwenden von SCHED_FIFO ist nur ohne Rechte geprüft (Fehlerpfad), nicht mit Rechten |
| V13 | Widgets: `GET /widgets`, `GET /widget/<id>` mit theme, Einbetten nur für `WIDGET_FRAME_ANCESTORS` (CSP `frame-ancestors`, ungültiger Wert Exit 78), CORS mit `Vary: Origin`, 400/404/405, postMessage, WebSocket, Doppeltipp bei Panic/Stop; Vorschlag `transport`, `meters`, `tracks` | Lücke | Nur Einstellung `WIDGET_FRAME_ANCESTORS` mit Default `'self'` gelesen `config.rs:182` (Test `config.rs:331`). Keine Validierung, keine Routen, kein CSP-Header |
| V14 | Abnahme und v1.0.0: diese Tabelle mit Regel, Status, Beleg; v1.0.0 erst, wenn jede Regel erfüllt oder begründet N/A ist; ab 1.0.0 stabile Einstellungen, API, Labels, Verhalten | Lücke | Tabelle vorhanden (dieser Abschnitt). Abnahme ist Milestone 17 (bisher 14), offen. CI: `.github/workflows/ci.yaml:17-19`; Release-Workflow prüft Tag gegen `Cargo.toml` und CHANGELOG `.github/workflows/container.yaml:20-28` |

Zusammenfassung: 1 erfüllt (V4), 13 Lücke (teilweise berührt: V1, V2, V3, V5, V6, V7, V8, V9, V11, V12), 0 N/A.
Zeilenangaben beziehen sich auf den Stand des Branches `m3-api-wiring` (`control.rs`, `api.rs`,
`api_tests.rs`, `main.rs`, `tests/e2e_mxl.rs`, `tests/cli.rs`) bzw. auf den Stand von Milestone 1
(`engine/`, `tests/engine_mxl.rs`) und Milestone 2 (`nmos.rs`, `inputs.rs`, `state.rs`, `tests/nmos_node.rs`);
sie müssen bei Änderungen am Code nachgeführt werden. Die `config.rs`-Zeilen aus früheren Ständen sind
nicht nachgeprüft und deshalb hier durch Testnamen ersetzt, wo möglich.

## Annahmen und Abweichungen (Milestone 1)

Die Spezifikation lässt diese Punkte offen. Die jeweils einfachste sichere Lösung ist
umgesetzt; ändert Jan die Vorgabe, ändert sich nur das genannte Modul.

| Nr. | Thema | Annahme | Ort |
|---|---|---|---|
| A1 | Rohformat (SPECIFICATION 2: "Containerformat der Rohdaten: TODO_") | Pro Kanal eine Mono-WAV, 32 Bit IEEE-Float, 48 kHz (verlustfrei aus float32), mit `bext` (BWF) und `iXML`. Kein RF64 für die Rohdateien: Eine Datei wird vor 4 GiB (Grenze `0xFFFF0000` Byte, einstellbar) beendet, der Kanal geht in `<slot>_<NN>_p<N>.wav` weiter (Teil 2 und folgende). RF64 gibt es nur beim Export (SPECIFICATION 9, Milestone 11) | `engine/wav.rs` |
| A2 | Lesen mit Sicherheitsabstand (SPECIFICATION 3) | Blöcke zu 480 Samples (10 ms), gelesen 2400 Samples (50 ms) hinter der Uhr; fehlt ein Block 100 ms nach seiner Fälligkeit, ist er eine Lücke (Stille, gezählt). Ring 131072 Samples je Kanal (2,7 s). Alle Werte einstellbar in `EngineConfig`; keine Vorgabe in der Spezifikation (`TODO_` Bestätigung, nach Messung auf der Plattform) | `engine/reader.rs`, `engine/mod.rs` |
| A3 | Zeitreferenz | `bext` `TimeReference` = absoluter Sample-Index auf der Plattform-Uhr (TAI x 48000) des ersten Samples der Datei (nicht "Samples seit Mitternacht" der BWF-Norm). Origination-Datum und -Zeit: Wanduhr (UTC) beim Take-Start. iXML: `TAPE` = Take-Name, `TRACK_LIST` mit Kanalname, `NOTE` = Teil. Feldnamen für Ambisonics bleiben `TODO_` (Export) | `engine/wav.rs` |
| A4 | Dateinamen | `LIBRARY_DIR/<take-id>/<slot>_<NN>.wav`, `NN` = Kanal 1-basiert, zweistellig. Slot-Schlüssel und Take-Id nur `[A-Za-z0-9_-]`, 1-64 Zeichen (sie werden Dateinamen). Ein vorhandenes Take-Verzeichnis wird nie überschrieben (Fehler). Zusätzlich `take.json` (Take, Startindex, Dateiliste, `complete`) | `engine/mod.rs` |
| A5 | Kanalnamen (SPECIFICATION 3.6: "Kanalnamen aus der Flow-Beschreibung: TODO_") | iXML-Kanalname = Slot-Name (Label des Flows, sonst Slot-Schlüssel, überschreibbar mit `set_slot_name`) plus Kanalnummer; bei Mono nur der Name | `engine/writer.rs` |
| A6 | Uhrprüfung (V2) | Das Ergebnis (`TaiCheck`) wird bereitgestellt; ob ein falscher Offset den Start verhindert oder nur warnt, ist nicht festgelegt (`TODO_`). Die Engine lehnt deswegen nichts ab | `engine/source.rs` |
| A7 | Scharfschalten und Verbindung (SPECIFICATION 3.6, 6.5) | Ein Slot kann vor der Verbindung scharf geschaltet werden und wird beim Verbinden wirksam. Scharfschalten und Entschärfen gehen während des Takes (neuer Slot beginnt am eigenen Startindex, weitere Teile bei erneutem Scharfschalten). Die Engine sperrt nur `attach`/`detach` eines Slots, der scharf ist und aufnimmt (`Error::Busy`); die übrigen Sperren (Edit-/Show-Modus) sind Sache der Schicht darüber | `engine/mod.rs` |
| A8 | Unterläufe des Writers (V7) | Ist der Writer zu langsam und überschreibt der Lese-Thread Samples im Ring, wird die Lücke in der Datei mit Nullen gefüllt (Zeitachse bleibt stimmig) und in `overrun_frames` gezählt, getrennt von den Quellenlücken (`gap_frames`). Metriknamen: `TODO_` ausser `mxl_recorder_realtime` | `engine/writer.rs` |

Nicht umgesetzt in Milestone 1: Ringaufnahme (12), Anzeige-Schwelle für "kein Signal" (nur
der Zustand `signal` des letzten Blocks, Schwelle `TODO_`), Durchschleifen (3.4), Kanal-Delay (3.5).
Zusammenfassung: 1 erfüllt (V4), 13 Lücke (teilweise berührt: V1, V3, V5, V6, V7, V8, V9, V12), 0 N/A.
Zeilenangaben beziehen sich auf den Stand von Milestone 0 (V1, V2, V10-V14) bzw. des Branches
`m2-nmos-inputs` (V3-V9; `main.rs` ist dort ebenfalls neu) und müssen bei Änderungen am Code
nachgeführt werden. Die `config.rs`-Zeilen in V1, V2 und V12 stammen aus einem früheren Stand
und sind in diesem Branch nicht nachgeprüft (mindestens `config.rs:228-239` für die Portprüfung
ist jetzt `config.rs:254-266`).

## Milestone 2, Stand (Receiver-Teil)

Umgesetzt im Branch `m2-nmos-inputs` (Backend, ohne `web/`):

- `crates/arec-core/src/inputs.rs`: Registry der Eingangs-Slots (Schlüssel `in-<n>`, nie
  wiederverwendet, Zähler in `STATE_DIR/inputs.json`), Aktivierungsregeln aus SPECIFICATION
  3.6 (Summe höchstens 64 Kanäle, Sperre über `ConnectionPolicy`, Format aus dem Flow, Namensübernahme nur
  ohne Benutzername), Schnittstellen `FlowAttach` (Engine), `ConnectionPolicy`,
  `SenderLabelResolver`, Ereignisse für die API (Milestone 3).
- `crates/arec-core/src/nmos.rs`: Node mit einem Receiver je Slot (Caps 1-64 Kanäle, float32,
  48 kHz), Anlegen/Entfernen zur Laufzeit, Abbildung der Einstellungen auf `mxl_nmos::Settings`,
  Domain-Scan, Sender-Label über die Query API, Persistenz und `restore`, Bereitschaft, Beenden.
- `crates/arec-core/src/state.rs`: atomare Zustandsdateien (`inputs.json`, `connections.json`).
- `crates/arec/src/main.rs`: Verdrahtung (additiv). Die Engine wird in Milestone 3 an die Stelle
  von `NoEngine` und `AllowAll` gesetzt (`control.rs`), dort liegt auch die `ConnectionPolicy`.

Annahmen (nicht in der Spezifikation entschieden, im Code so umgesetzt):

- A1: Eine abgelehnte Aktivierung ist `Err(Rejected)` des Callbacks; `mxl-nmos` antwortet
  HTTP 500 mit der Begründung in `debug`, `active` bleibt.
- A2: Ein NMOS-WebSocket auf `NMOS_PORT`+1 wird nicht bereitgestellt (`mxl-nmos` v0.1.2
  hat keinen; IS-04 Node- und IS-05-API brauchen ihn nicht).
- A3: Der Sender-Name kommt von `GET <Query>/x-nmos/query/v1.3/senders/<sender_id>` innerhalb
  der Aktivierung mit 0,7 s Zeitgrenze (die Aktivierung selbst hat in `mxl-nmos` 2 s); ohne
  Treffer gilt das Flow-Label der Engine.
- A4: Beim Start wiederhergestellte Verbindungen fragen die Sperre (`ConnectionPolicy`) nicht ab.
- A5: Ein Flow, der erst nach einer Wartezeit erscheint und nicht passt (Kanalsumme, Format), wird
  freigegeben; IS-05 zeigt die Aktivierung weiter als aktiv. Eine Anzeige dafür fehlt (`TODO_`).

Abweichungen vom Auftragstext und von früheren Ständen:

- D1: `FlowAttach` liefert `BoxFuture` statt `async fn` im Trait, damit `Arc<dyn FlowAttach>`
  möglich ist. Sonst wie in der Aufgabenstellung (`attach(slot_key, domain_id, flow_id)`,
  `detach(slot_key)`, `FlowInfo {channels, sample_rate, label}`).
- D2: Mindestversion von Rust 1.80 auf 1.97 (verlangt `mxl-nmos`); `docs/development.md` angepasst.
- D3: `NMOS_DNS_SD=true` wird mit Exit 78 abgelehnt, weil der Build `mxl-nmos` ohne Feature
  `dns-sd` einbindet (sonst würde der Node still nie registriert).
- D4: `STATE_DIR` muss beim Start beschreibbar sein (sonst Exit 78, Schlüssel `STATE_DIR`).
  Die CLI-Tests setzen deshalb `STATE_DIR` und einen freien `NMOS_PORT`.
- D5: Sender je Spur gehören noch zu Milestone 2 und fehlen; der Milestone bleibt "in Arbeit".
- D6: Die Binärdatei initialisiert `tracing-subscriber` (Ausgabe nach stderr, Stufe INFO), damit
  die Meldungen von `mxl-nmos` sichtbar sind.

Nicht getestet: gegen nmos-cpp als Registry (nur Mini-Registry aus `axum`), AMWA nmos-testing,
Verhalten mit echtem MXL und echter Engine, Leistung bei vielen Slots (`TODO_`: Obergrenze).

## Milestone 3, Stand (Backend)

Umgesetzt im Branch `m3-api-wiring` (ohne `web/`). Die Spezifikation (12.1 bis 12.5) wurde vor dem
Code geändert; die API ist dort als **Entwurf** festgelegt.

- `crates/arec-core/src/control.rs`: `EngineAttach` (Engine hinter `FlowAttach`, Öffnen und Schliessen
  in `spawn_blocking`), `RecorderPolicy` (Show-Modus, scharf, Aufnahme), `engine_from_settings`
  (libmxl laden; ohne libmxl eine Engine, die beim Öffnen mit dem Grund scheitert), `Recorder` (Befehle,
  Bereitschaft, Metriken, Abtast-Thread mit 50-ms-Takt für Pegel und 250-ms-Takt für den Status,
  beschränkter Broadcast-Puffer mit 256 Nachrichten, Beenden).
- `crates/arec-core/src/api.rs` (Routen `/api/v1`, Fehler als JSON, WebSocket), `takes.rs` (Bibliothek),
  `state.rs`/`inputs.rs` (`armed` je Eingang, Ereignis `ArmedChanged`), `engine/` (`slot_armed`,
  `is_recording`, `forget_slot`, `UnavailableFactory`), `http.rs` (Grund im `/readyz`-Text,
  Metrik-Anbieter, `serve_router`), `config.rs` (`MXL_LIB_PATH`).
- `crates/arec/src/main.rs`: Verdrahtung; beim Signal zuerst `begin_shutdown`, dann `Recorder::shutdown`
  (Take schliessen, Engine stoppen), dann Node abmelden; `rt.shutdown_timeout(1 s)`.
- Tests: `api_tests.rs` (17 Tests, HTTP und WebSocket gegen Port 0, Attrappen-Engine), `control.rs`,
  `takes.rs`, `cli.rs` (Neustart, ohne libmxl), `tests/e2e_mxl.rs` (echtes libmxl, nur mit `MXL_LIB_PATH`).

Annahmen und Abweichungen (nicht in der Spezifikation entschieden, so umgesetzt):

| Nr. | Thema | Annahme |
|---|---|---|
| B1 | Authentisierung | Vorschlag umgesetzt (Spec 14.1): gesetzter `API_TOKEN` (16 bis 128 Zeichen, sonst Exit 78) schützt `/api/v1/*` (Bearer-Header; Browser-WebSocket über Unterprotokoll `arec.token.<token>`, nie per URL), Vergleich in konstanter Zeit, 401 `unauthorized`; offen bleiben `/livez`, `/readyz`, `/metrics`, `GET /` und UI-Dateien. Ohne Token: offen mit Warnung beim Start. Tests: `api_tests.rs` (Modul `auth`), `auth.rs`, `config.rs`, `cli.rs`. Offen: Bestätigung durch Jan, Token-Abfrage in der UI (eigener PR), TLS nur über Reverse-Proxy, Ratenbegrenzung, Token für `/metrics` |
| B2 | Begriffe des Prototyps | Die Spur der Oberfläche ist der Eingangs-Slot: `id` = `in-<n>`. Übernommen: `name`, `nameUser` (`nameUser`), `armed`, Format-Kennungen (`mono`, `stereo`, `3.0`, `4.0`, `5.1`, `7.1`, `5.1.4`, `7.1.4`, `n<N>`), `nmos` als `nmosId`, `conn` als `connection`. Abweichung: die Liste heisst `inputs`, nicht `tracks`; Gruppen, Farben, `thru`, `mute`, `solo`, `monitor`, `expanded`, `folded`, Clips, Takes-Clips und Marker gibt es im Backend noch nicht (Milestones 5 bis 13). `amb1` und die manuelle Formatwahl (nur nicht verbundene Slots) fehlen |
| B3 | `MXL_LIB_PATH` | Neue Einstellung (Vorschlag): Verzeichnis mit `libmxl.so.1`; ohne Wert der Linker-Pfad; `off` lädt nicht. Gleicher Name wie der Schalter der lokalen libmxl-Tests |
| B4 | `/readyz` | Braucht libmxl (ausser bei `off`), beschreibbare Verzeichnisse und, mit Registry, die Annahme des Nodes. Ohne libmxl startet der Dienst trotzdem (kein Exit 78). Das Schreiben der Probedatei in `LIBRARY_DIR` wird alle 5 s geprüft |
| B5 | Modus | `PUT /api/v1/mode`; nur im Speicher, Start im Edit-Modus. Im Backend sperrt der Show-Modus nur Verbindungsänderung und Entfernen (3.6); die übrigen Sperren von Abschnitt 10 sind Milestone 13 |
| B6 | Scharf und Verbindung | SPECIFICATION 3.6 sperrt die Verbindung eines scharfen Eingangs auch ausserhalb der Aufnahme (`armed`); zuerst verbinden, dann scharf schalten. Die Engine kennt `Error::Busy` nur während des Takes |
| B7 | Take-Vorgaben | Ohne `id`: UUID (32 Hex-Zeichen); ohne `name`: `Take <erste 8 Zeichen>`. Ein Take braucht einen scharfen **und verbundenen** Eingang (Engine `NothingArmed`) |
| B8 | Pegel | Der Abtast-Thread ist der einzige Leser von `Engine::meters()` (setzt die Spitzen zurück); `peakDb` ist die Spitze seit der vorigen Nachricht (50 ms), `rmsDb` der RMS der letzten 100 ms; Untergrenze -120 dBFS; 20 Hz statt der 10 Hz von 8.1 (Auftrag), `TODO_` bestätigen. Keine Nachricht ohne verbundenen Eingang und ohne Client |
| B9 | Langsame Clients | Broadcast-Puffer 256 Nachrichten; wer zurückfällt, wird mit Code 1013 geschlossen, wer 5 s nicht annimmt, ebenfalls; kein erneutes Senden verpasster Nachrichten, der Client holt den Zustand beim Verbinden |
| B10 | Verbindungszustand | `no_signal` heisst "der letzte Block war nicht lesbar" (Engine-Zustand `signal`), nicht "Pegel unter Schwelle" (3.6, Schwelle `TODO_`). Zähler je Eingang beginnen bei einer neuen Verbindung bei 0 (Prometheus-Reset) |
| B11 | Doppeltipp-Schutz (3.2) | Bleibt bei der Oberfläche; die API stoppt auch innerhalb der ersten Sekunde |
| B12 | Takes | Nur Verzeichnisse mit gültiger `take.json`, deren `id` dem Verzeichnisnamen entspricht. Abgestürzte Takes (`complete` false) haben keine Dauer (`TODO_`). Löschen ist endgültig, der laufende Take ist gesperrt |
| B13 | Beenden | Überschreitet das Schliessen des Takes `SHUTDOWN_TIMEOUT_S`, wird das nur gewarnt und der Node trotzdem abgemeldet; Restarbeit der Engine wird nach 1 s abgebrochen (Köpfe sind wegen der 1-s-Aktualisierung höchstens so weit zurück) |

Nicht getestet: Authentisierung (fehlt), viele gleichzeitige WebSocket-Clients und Last bei 64 Kanälen,
CORS und Origin-Prüfung des WebSockets, das Verhalten bei wegfallendem Flow mit echtem libmxl (nur mit
Attrappe getestet), NMOS gegen nmos-cpp, Uhrprüfung beim Start, `SHUTDOWN_TIMEOUT_S` beim Überschreiten.
Bekannter Fehler im Plan-Bestand: die Dateien enthielten vor diesem Stand doppelte Zeilen aus Merges der
Milestones 1 und 2 (Kopf, Milestone-Tabelle, V-Tabelle); sie sind hier bereinigt, Aussagen zu V3 bis V6 stammen
unverändert aus Milestone 2.


## Milestone 12 und 13, Stand (Ringaufnahme, Durchschleifen; Backend)

Branch `feat-ring`, ohne `web/`. Die Spezifikation (3.1, 3.4, 11, 12.1 bis 12.5) wurde vor dem Code
geändert; alles Neue dort ist Vorschlag.

- `engine/window.rs`: reine Entscheidung (`select_prune`) über Segmente nach Zeit oder Bytes, Lesen der
  Ring-Takes aus den Manifesten, Löschen eines Segments, Wiederherstellung nach Absturz
  (`recover_ring_takes`), gemeinsame Sperre für `take.json`. `engine/writer.rs`: Segmentgrenzen auf dem
  Sample-Raster `Startindex + k * Segmentlänge` (nahtlos, gleiche Fortsetzung wie bei 4 GiB), Bewertung
  und Löschen beim Öffnen eines Segments im Writer-Thread. `ring.rs`: Einstellung, `ring.json`, Sichten.
  `control.rs`/`api.rs`: `GET/PUT /ring`, `PATCH /takes/{id}`, `ring` in `state`, `status` und als
  eigene WebSocket-Nachricht, Metriken.
- `engine/thru.rs`: Durchschleifen in einem eigenen Thread je verbundenem Eingang (liest den Ring wie der
  Writer, Lese-Thread unberührt). `engine/libmxl.rs`: Ausgangs-Domain (`ensure_output_domain`) und
  `MxlSinkFactory`. `thru` je Eingang in API, Persistenz, WebSocket und Metriken.
- Tests: `engine/window.rs`, `engine/tests.rs` (Ring, Durchschleifen mit Attrappen), `api_tests.rs`,
  `tests/engine_mxl.rs` (echtes libmxl: Durchschleifen, Index-Konvention; nur mit `MXL_LIB_PATH`).

Annahmen und Abweichungen:

| Nr. | Thema | Annahme |
|---|---|---|
| R1 | Schutz | Spec 3.1 sagt "als gut markierte Takes". Den Take-Status gibt es erst in Milestone 5; bis dahin `good` je Take (`PATCH /takes/{id}`, Vorschlag). Schutz durch Marker oder Auswahl: `TODO_`. Gemischte Takes (5.1): `TODO_` |
| R2 | Fenster | Das Fenster zählt alle Ring-Takes der Bibliothek, wie im Prototyp (`ring_tick`); das Limit gilt so über Takes hinweg. Nicht-Ring-Takes zählen nie |
| R3 | Segmentlänge | wie der Prototyp: `min(600 s, max(5 s, Limit/3))`, nie über dem Limit; Speicherlimit: aus den beim Start scharfen Kanälen |
| R4 | Einstellung gilt beim Start | Änderungen während eines Takes sind gesperrt (409), wie im Prototyp |
| R5 | Löschen im Writer-Thread | Löschen grosser Dateien läuft im Writer-Thread (nicht im Audio-Thread); ein langsames Dateisystem kostet Ringpuffer-Reserve (2,7 s). Messung auf der Plattform: `TODO_` |
| R6 | Absturz | Nur Ring-Takes werden beim Start wiederhergestellt; andere unvollständige Takes bleiben wie bisher (`TODO_`) |
| R7 | Sender | **Umgesetzt (Branch `feat-sender`, Vorschlag)**: je verbundenem Eingang IS-04 Source/Flow/Sender in der Ausgangs-Domain (`src/senders.rs`, `InputNode::sync_senders`), Label `<NMOS_LABEL> Ausgang N`, IS-05 `master_enable` spiegelt `thru` in beiden Richtungen, Abmeldung beim Trennen und Löschen, bei Kanalzahl-Änderung bleiben Schlüssel und Ids, nur `mxl_flow_id` und Kanäle ändern sich (Vorlage: `outputs.rs` des Mixers). Annahmen: Sender existiert auch bei `thru` aus (sonst nicht wieder einschaltbar), `master_enable` ist der Schalter, nicht das Scharfsein; Sender-Zustände nicht in `connections.json`. Offen: `TODO_` Label bestätigen, Kanalnamen, Verhalten der Plattform bei verschwindendem Sender, Lasttest gegen nmos-cpp |
| R8 | Abspielen | "Beim Abspielen kommt das Aufgenommene" braucht den Player (Milestones 7 bis 9), nicht umgesetzt |
| R9 | Index-Konvention | libmxl benennt einen Bereich mit dem Index seines letzten Samples. Der bisherige Lese-Pfad (`MxlSource::read`) übergab `start`; aufgenommene Samples lagen damit 479 Samples vor ihrem Index. Korrigiert, mit Rampen-Test gesichert; die Test-Erzeuger (`engine_mxl.rs`, `e2e_mxl.rs`) schrieben mit derselben Verschiebung (periodisches Signal, von 479 mod 48 unbemerkt bei ganzen Blöcken) und sind angepasst. Der Mixer nutzt dieselbe Konvention im Quelltext (`[head - count, head)`): prüfen |
## Milestone 10, Stand (Backend, Mithören)

Umgesetzt im Branch `feat-webrtc` (ohne `web/`). Die Spezifikation (8.1.2, 11, 12.1, 12.2, 12.5) wurde
vor dem Code geändert. Die Projektdokumente der Plattform (`claude/webrtc-fuer-recorder.md`,
`claude/downmix-fuer-recorder.md`, `claude/ports-backend-mxl-nmos-webrtc.md`,
`claude/delay-kompensation-fuer-recorder.md`) waren für diesen Stand nicht lesbar: gearbeitet wurde nach
SPECIFICATION.md 8.1 und nach aPlay (`reckja/mxl-audio-player`, Version 0.9.4); Abweichungen davon sind
als `TODO_` geführt.

- `crates/arec-core/src/monitor/`: `downmix.rs` (Preset-Format, BS.775, Tests gegen die Koeffizienten),
  `mix.rs` (Mischung, weicher Limiter, ohne Allokation getestet), `session.rs` (Thread je Sitzung),
  `rtsp.rs` (Publisher), `mediamtx.rs` (eingebauter MediaMTX), `mod.rs` (Sitzungen, Preset, WHEP-Proxy),
  `tests.rs` (RTSP-Attrappe: Publish-Ablauf, RTP, Opus dekodiert und mit Goertzel geprüft).
- `engine/mod.rs`: `Engine::tap` (lesender Zugriff auf den Ring eines Slots; der Lese-Thread bleibt
  unverändert). `control/monitoring.rs`, `api.rs`: Befehle und Routen. `config.rs`: vier neue Einstellungen.
- Tests: Unit-Tests je Modul, `api_tests.rs` (Sitzung gegen RTSP-Attrappe, WHEP gegen HTTP-Attrappe,
  Preset, Grenzen, Beenden), `cli.rs` (Exit 75 und 78, Kindprozess mit SIGTERM), und
  `a_real_mediamtx_takes_the_stream_and_answers_whep` mit echtem MediaMTX (nur wenn `MEDIAMTX_BIN` gesetzt ist;
  lokal mit v1.20.1 ausgeführt: RTSP-Publish angenommen, WHEP-Angebot 201 mit Opus-SDP).

Annahmen und Abweichungen (nicht in der Spezifikation entschieden, so umgesetzt):

| Nr. | Thema | Annahme |
|---|---|---|
| C1 | Auswahl | `{input, channel?}`, `channel` 1-basiert (wie die Dateinamen); Gruppen kennt das Backend nicht (Milestone 6), der Client löst sie auf |
| C2 | Grenzen | Höchstens 8 Sitzungen, 128 Einträge je Auswahl, WHEP-Body 64 KiB. Keine Vorgabe von Jan |
| C3 | Latenz | Start 20 ms hinter dem Ring-Kopf, Sprung bei mehr als 80 ms Rückstand (gezählt). Richtwerte, nicht gemessen |
| C4 | Höhenkanäle | Reihenfolge in 2.1 `TODO_`; Annahme `Ltf Rtf Ltr Rtr` (wie aPlay). Betrifft nur die Seitenzuordnung der Höhen im Downmix |
| C5 | Formate ohne Layout | `n<N>` und Ambisonics: nur kanalweise hörbar, sonst 400 `unsupported_format`. Quadro (4 Kanäle) gilt als `L R Ls Rs`, nicht im Preset-Format (Spezifikation 8.1 `TODO_`) |
| C6 | Mono und Stereo im Preset | Werden angenommen und gespeichert, im Hörzweig nicht angewendet (8.1: kein Downmix für Mono/Stereo) |
| C7 | Preset-Schlüssel | Aufbau wie in aPlay (`id`, `name`, `normalise`, `rules`, `matrices[from,to,gains_db]`), nicht gegen den Mixer geprüft (`TODO_` in 8.1) |
| C8 | WHEP | Die Antwort des `PUT` nennt eine Adresse relativ zum Web-Port (`/api/v1/whep/<Pfad>`), immer über den Proxy, auch mit geteiltem MediaMTX (Spezifikation: "WHEP-Anfragen gehen an den eigenen Web-Port"). `Location` wird nicht durchgereicht. Der WHEP-Client nutzt `HTTP_PROXY` nicht (interner Dienst) |
| C9 | Eingebauter MediaMTX ohne Programm | Der Dienst startet, Warnung, `available: false`, keine Port-Prüfung (so brauchen Tests und Entwicklung das Programm nicht) |
| C10 | MediaMTX-Konfiguration | Wie aPlay, zusätzlich `moq: false` (MediaMTX v1.20.1 öffnet sonst zwei weitere Ports, 8892/8893); WHEP nur auf Loopback. Mit echtem MediaMTX geprüft: genau RTSP und WHEP auf Loopback und der ICE-UDP-Port |
| C11 | Wiederverbinden | Die Sitzung wiederholt den RTSP-Aufbau jede Sekunde (aPlay bricht ab); bis dahin sendet sie nichts, `state` `connecting` mit `error` |
| C12 | Metriknamen | Vier neue Namen (Vorschlag in 12.1, nicht bestätigt) |
| C13 | Beenden | Sitzungsthreads werden nur angehalten, nicht abgewartet (sie enden spätestens nach dem Verbindungs-Timeout von 3 s oder mit dem Prozess) |

Nicht getestet: echter Browser und ICE (kein WebRTC-Client im Test; geprüft bis zur SDP-Antwort von MediaMTX),
Latenz im Betrieb, Ende-zu-Ende mit echtem libmxl (`MXL_LIB_PATH`; die Engine-Seite ist die der Aufnahme und dort
getestet), geteilter MediaMTX der Plattform, das Image (Docker-Daemon lokal nicht verfügbar; die CI baut es und
prüft `/api/v1/monitor` und WHEP 404).

## Milestones 5 bis 8, Stand (Schnittmodell im Backend)

Umgesetzt im Branch `feat-edit` (ohne `web/`): Modul `crates/arec-core/src/project/` (`model`, `ops`,
`history`, `store`, `source`, `peaks`), `control/project.rs`, Routen in `api.rs`, Tests in
`project/tests.rs` (Kommandos, Undo/Redo-Eigenschaft über zufällige Kommandofolgen, Datei) und
`project_api_tests.rs` (REST und WebSocket gegen Port 0, Neustart, Wellenform gegen bekannte WAV).
Die Spezifikation (12.7, Änderungen in 3.3, 6, 10, 12.2, 12.4, 12.5, 15) wurde vor dem Code geändert.
Betroffen: Milestone 5 (Take-Eigenschaften, Clip-Status, Take auf die Timeline), 6 (Gruppen, Spuren),
7 (Schnitt, Auswahlstufen, Bereich), 8 (Undo/Redo), teilweise 13 (Sperre im Show-Modus) und die
Grundlage für 11 (Export: je Clip `sources[]`, Offset, Länge, Position, Gain, Fades, Status, Mute/Solo je Spur).

Annahmen und Abweichungen (Vorschlag, nicht bestätigt):

| Nr. | Thema | Annahme |
|---|---|---|
| C1 | Speicherformat | Begriffe und Feldnamen wie `web/src/project.ts`; der Prototyp-Export ist **nicht** unverändert importierbar: Zeit in Frames statt Sekunden, Spur = Eingang (`armed`, `thru`, `monitor`, `kind`, `input`, `conn`, `be` entfallen, `nmos` heisst `nmosId`), `takes[]` nur als Überlagerung der Bibliothek, neu `envs[]` und `nextId`. Die Umrechnung ist Sache der Oberfläche |
| C2 | Undo | Schritte als Änderung der betroffenen Objekte (vorher/nachher), nicht als Momentaufnahme: Rückgängig berührt nie eine Aufnahme; 200 Schritte, im Speicher; `coalesce`-Schlüssel innerhalb 1 s = ein Schritt. Nicht rückgängig: Mute, Solo, Auf-/Einklappen, Import, Angleichen der Spuren an die Eingänge |
| C3 | Überlappung | Geprüft für jeden geänderten Clip (gemeinsame Kanalzeile, zeitlich überschneidend: 409 `target_busy`). Der Überschreib-Schnitt beim Stop ist davon ausgenommen; sein Undo bringt die alten Clips unter die neuen (wie der Prototyp) |
| C4 | Take unbekannt | Fehlt ein Take der Bibliothek, entfällt die Grenzprüfung (Projekt vor den Audiodaten); `insert` und `paste` verlangen ihn |
| C5 | Schnittcursor | Gibt es nur in der Oberfläche; Kommandos tragen die Position. Während der Aufnahme ist der laufende Take über virtuelle Clips sichtbar (nicht gespeichert) und nicht bearbeitbar |
| C6 | Show-Modus | Gesperrt: alles ausser Marker setzen/umbenennen, Mute, Solo, Auf-/Einklappen |
| C7 | Wellenform | Blockwerte über 4096 Frames im Speicher und in `STATE_DIR/peaks/`, darunter direkt aus der Datei; nur für fertige Takes |
| C8 | Ids | `g<N>`, `clip<N>`, `m<N>`, `env<N>` aus einem wachsenden Zähler |

Offen (`TODO_`): Bestätigung durch Jan; Take-Automatik aus ("an den letzten Take anhängen", 5); Ebene
beim Überschreiben (3.3, immer Spur); Startindex eines später scharf geschalteten Slots im virtuellen Clip;
Wellenform des laufenden Takes; `chOffset` in der Grenzprüfung; Zeit relativ zu einem Projektanfang in
der Oberfläche; Import/Export des Projekts mit Audio-ZIP (9, V10); Export selbst (eigener PR, Milestone 11);
Anbindung der Oberfläche (eigener PR); Schutz guter Takes bei gemischtem Clip-Status (5.1, Ringaufnahme).

## Milestone 11, Stand (Export)

Umgesetzt im Branch `feat-export` (Backend, ohne `web/`), Spezifikation zuerst (9.3, 9.4, 11, 12.3):
`crates/arec-core/src/export/` (`plan.rs` Dateiliste und Namen, `render.rs` Mischen in Blöcken,
`wavout.rs` BWF/RF64, Quantisierung, `jobs.rs` Warteschlange und Arbeits-Thread, `zip.rs`, `live.rs` laufender
Take), `control/exports.rs`, Routen in `api.rs`, Tests `export/tests.rs` und `export_api_tests.rs`.

Annahmen (Vorschlag, nicht bestätigt, Details in SPECIFICATION.md 9.3 und 9.4):

| Nr. | Thema | Annahme |
|---|---|---|
| E1 | Ausgabe | Je Spur und Abschnitt eine Datei (Kanäle der Spur), wahlweise je Kanal eine Mono-Datei; 24 Bit Vorgabe (Prototyp), 16 und 32 Float wählbar; TPDF-Dither bei 16 und 24 Bit |
| E2 | Signalweg | Schlechte Clips und Clips mit `muted` entfallen (`includeBad` schaltet schlechte ein); Überlappung addiert; Hüllkurven `envs` nach den Clip-Werten; `chOffset` verschiebt das Quellfenster des Kanals; Spuren ohne Hörbarkeit (Mute, Solo) werden nicht geschrieben |
| E3 | Kanalmaske und Namen | Maske nur für 3.0, 4.0 Quadro und 5.1; 7.1 und die Höhenformate ohne Maske (die Spec-Reihenfolge passt zu keiner Maske); Höhenkanäle `H1` bis `H4`; iXML-Felder für Ambisonics als `USER`-Block (`AREC_...`) |
| E4 | Jobs | Ein Job zugleich, 4 wartende; Ablage `EXPORT_DIR` (Standard `<LIBRARY_DIR>/.export`); 24 h Aufbewahrung; nach Neustart `failed`/`interrupted` |
| E5 | Drosselung (9.2) | `nice` 19 und E/A-Klasse idle; beim Aufnehmen 16 MiB/s und Pause ab Füllstand 0,5 bis unter 0,25; Werte `TODO_` (Messung) |
| E6 | Laufender Take | Virtuelle Clips (12.7), Dauer höchstens die im Dateikopf bereits eingetragenen Frames (Kopf etwa sekündlich aktualisiert) |

Nicht umgesetzt: Normalisieren im Export (wirkt über `gainDb`), Marker als CSV, Projekt-JSON mit Audio-ZIP,
Import, Oberfläche. Nicht gemessen: Durchsatz und Einfluss auf die Aufnahme mit echtem libmxl auf der Plattform.
