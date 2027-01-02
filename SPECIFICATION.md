# aRec - Spezifikation

Status: Entwurf, normativ. Änderungen am Verhalten erfolgen zuerst hier.
Kennzeichnung: `(Vorschlag)` = Vorschlag des Autors, noch nicht bestätigt;
`TODO_` = offen, nicht erfunden. Schlüsselwörter MUSS / SOLL / KANN im Sinne von RFC 2119.
Entscheidungen von Jan (Runde 3, 31.12.2026) sind als MUSS formuliert; was dort nicht
entschieden wurde, steht als `(Vorschlag)` oder `TODO_`. Abschnitt 3.5 (Delay-Kompensation)
ist ausdrücklich noch nicht entschieden.

## 1. Zweck und Abgrenzung

aRec ist ein Mehrspur-Recorder und -Player für MXL-Audio-Flows (Projektname "aRec",
MXL Multitrack Recorder/Player, Repository `mxl-audio-recorder`). Es ist ein Schwesterprojekt des
MXL Audio Players (aPlay, Rust, MIT) und MUSS denselben Plattform-Vertrag V1-V14
einhalten (siehe IMPLEMENTATION_PLAN.md).

Grundprinzip: aRec ist ein **Receiver pro Spur** (Aufnahme) und ein **Sender pro Spur**
(Wiedergabe), dazu ein **Timecode-Receiver** (LTC zuerst, siehe Abschnitt 7).

Nicht-Ziele: In-Ear-Monitoring über MXL (Latenz zu hoch, dafür lokale Stagebox-DSP),
Audio-Bearbeitung mit Effekten (Vorschlag).

## 2. Begriffe, Audioformat und Zeitbasis

- **Gruppe**: Ordnungsgruppe wie Publikum oder Playback.
- **Spur**: ein Mono-Kanal oder ein Multichannel-Block.
- **Block**: Spur mit mehreren Kanälen. Formate: Mono, Stereo, **3.0** (L, R, C),
  **4.0 Quadro** (L, R, Ls, Rs), **4.0 Ambisonics** (1. Ordnung), 5.1, **7.1**, 5.1.4,
  **7.1.4**. Kanalreihenfolge siehe 2.1.
- **Kanal**: ein einzelner Kanal eines aufgeklappten Blocks.
- Insgesamt bis zu 64 Kanäle.
- **Eingangs-Slot**: ein NMOS-Receiver ohne feste Kanalzahl (Abschnitt 3.6). Die Spur, die
  zu einem Slot gehört, übernimmt Kanalzahl, Format und (optional) Namen aus der
  Verbindung.
- Eingang und Ausgang: float32, 48 kHz, planare Ringpuffer (MXL).
- **Takt**: Der Takt ist der Sample-Index auf der Plattform-Uhr (MXL, siehe V2). Alle
  Positionen von Clips, Markern und Timecode beziehen sich darauf.
- **Interne Ablage**: Pro Kanal wird eine Mono-Datei geschrieben, auch bei Multichannel-
  Blöcken. Aufnahme speichert verlustfrei; Containerformat der Rohdaten: TODO_ (Annahme A1 in
  IMPLEMENTATION_PLAN.md: Mono-WAV 32 Bit Float mit `bext`/`iXML`, neuer Teil vor 4 GiB).
- Mehrkanaldateien entstehen nur beim Export (Abschnitt 9).
- Mono-Spuren haben keinen Einklapp-Pfeil. Aufklappen gibt es nur bei Multichannel-Blöcken.

### 2.1 Formate und Kanalreihenfolge

Die Reihenfolge gilt für Anzeige, Mithören (8.1), CSV (6.4) und Export (9).

| Format | Kanäle | Reihenfolge |
|---|---|---|
| Mono | 1 | M |
| Stereo | 2 | L R |
| 3.0 | 3 | L R C |
| 4.0 Quadro | 4 | L R Ls Rs |
| 4.0 Ambisonics (1. Ordnung) | 4 | W Y Z X (AmbiX, SN3D) |
| 5.1 | 6 | L R C LFE Ls Rs (WAV-Norm) |
| 7.1 | 8 | L R C LFE Lss Rss Lrs Rrs (WAV-Norm) |
| 5.1.4 | 10 | TODO_ (Reihenfolge der vier Höhenkanäle festlegen) |
| 7.1.4 | 12 | TODO_ (Reihenfolge der vier Höhenkanäle festlegen) |

- Ambisonics 1. Ordnung ist ein Block mit vier Kanälen in der Reihenfolge **AmbiX**
  (W Y Z X) mit Normalisierung **SN3D**. Das Format MUSS im Export im iXML-Block benannt
  werden (Feldnamen: TODO_), damit Folgeprogramme es erkennen.
- Die Formate stehen überall zur Wahl, wo Formate gewählt werden: Formatfeld der Spur,
  Spur erstellen, CSV-Import, Export.
- Das Format einer Spur bestimmt sich aus dem Flow (3.6). Die manuelle Wahl in der
  Oberfläche gilt nur für Spuren, deren Slot nicht verbunden ist (3.6).

## 3. Aufnahme

- Pro Spur MUSS ein NMOS-Receiver existieren (Eingangs-Slot, 3.6), der mit einem
  MXL-Audio-Flow verbunden wird. Der Eingang einer Spur ist direkt der MXL/NMOS-Flow des
  Receivers. Der Receiver hat **keine feste Kanalzahl**: Die Kanalzahl des verbundenen
  Flows bestimmt das Format der Spur (3.6).
- Der Aufnahmepfad liest aus dem MXL-Ringpuffer und übergibt die Daten in einen
  Writer-Thread (Milestone 1). Der Audio-Thread DARF NICHT allokieren, sperren oder loggen.
- Priorität des Recorder-Threads: `RECORDER_RT_PRIORITY` (`off` oder 1-49, Standard `off`).
- Aufnahmen werden als Takes in der Bibliothek (`LIBRARY_DIR`) abgelegt.
- Undo und Wiederherstellen gelten NICHT für Aufnahmen (Abschnitt 6).

### 3.1 Ringaufnahme

- Im Menü einschaltbar, standardmässig aus, im Show-Modus gesperrt.
- Das Limit ist eine Zeit oder ein Speicherplatz. Der jeweils andere Wert wird live
  berechnet und angezeigt, aus den scharfen Kanälen, der Abtastrate und der Bittiefe.
- Das Limit gilt für die ganze Aufnahme (Vorschlag; Limit pro Gruppe später).
- Geschrieben wird in Segmenten von etwa 10 Minuten. Gelöscht wird immer das älteste ganze
  Segment.
- Als gut markierte Takes können vor dem Überschreiben geschützt werden. Der Schutz ist ein
  eigener Schalter, standardmässig an (Vorschlag).
- Die Oberfläche MUSS deutlich zeigen, dass die Ringaufnahme läuft und wie viel Zeit noch
  vorhanden ist.
- Die Statusleiste zeigt grob, wie lange die Aufnahme noch Platz hat (freier Speicher
  geteilt durch die Datenrate der scharfen Kanäle).
- Metriken zur Ringaufnahme: Vorschlag in 12.1 (Namen noch nicht bestätigt).

**Umsetzung im Backend (Vorschlag, Milestone 12; Verhalten wie im Prototyp `web/`)**

- **Einstellung** `{on, by, minutes, gb, protect}` wie im Prototyp: `on` (Standard false),
  `by` = `time` oder `size` (Standard `time`), `minutes` (Standard 240, 1 bis 525600), `gb`
  (Standard 100, 1 bis 1000000; 1 GB = 10^9 Byte), `protect` (Standard true). Sie ist
  persistent (`STATE_DIR/ring.json`, 12.5) und per API änderbar (12.2, `GET/PUT /api/v1/ring`).
  Die Einstellung wird beim **Start eines Takes** gelesen; sie lässt sich während der Aufnahme
  nicht ändern (409 `recording`) und im Show-Modus nicht (409 `show_mode`).
- **Ring-Take**: Ist `on` beim Start eines Takes gesetzt, ist der Take ein Ring-Take
  (`ring: true` in `take.json`). Er nimmt wie jeder Take auf (eine Mono-Datei je Kanal,
  A1 bis A4), aber in **Segmenten**: Segmentgrenzen liegen auf dem Sample-Index
  `Startindex + k * Segmentlänge`. An einer Grenze schliesst der Writer die Dateien und
  öffnet die nächsten Teile (`_p<N>`) **am nächsten Sample** (kein Sample fehlt, keines
  doppelt; dieselbe Fortsetzung wie bei der 4-GiB-Grenze). Ein Segment sind alle Dateien mit
  gleichem `k` (auch die Teile, die eine später scharf geschaltete Spur erst mitten im
  Take beginnt).
- **Segmentlänge**: `min(600 s, max(5 s, Limit/3))` (wie im Prototyp; bei einem Speicherlimit
  wird die Zeit aus den beim Start scharfen Kanälen berechnet) und nie länger als das Limit.
- **Fenster und Löschen**: Das Fenster umfasst alle Segmente aller Ring-Takes in der
  Bibliothek (`ring: true`, vollständig) und die des laufenden Takes. Beim Öffnen eines neuen
  Segments wird das **älteste ganze, geschlossene Segment** gelöscht, solange Fenster plus
  die volle Länge des neuen Segments das Limit überschreiten (Zeit: Frames der Segmente;
  Speicher: Bytes der Dateien). So liegt das Fenster immer zwischen Limit minus Segment und
  Limit. Das laufende Segment wird nie gelöscht. Ein Ring-Take ohne Segmente wird aus der
  Bibliothek entfernt. Nicht-Ring-Takes zählen nie zum Fenster und werden nie gelöscht.
- **Schutz**: Bei `protect` werden Segmente von Takes mit `good: true` nicht gelöscht
  (Take-Status "gut", 5.1; bis Milestone 5 gibt es dafür `PATCH /api/v1/takes/{id}`,
  Vorschlag, 12.2). Die Segmente zählen weiter zum Fenster. Gibt es nichts Löschbares ausser
  dem laufenden Take, löscht dieser seine eigenen ältesten Segmente; bleibt auch davon
  nichts, wird das Limit überschritten und der Status meldet `limitExceeded`. Ohne `protect`
  wird strikt das älteste Segment gelöscht. Schutz einzelner Segmente durch Marker oder
  Auswahl, und gemischte Takes (5.1): `TODO_` (Marker gibt es erst ab Milestone 5).
- **Anzeige**: `GET /api/v1/ring` (12.2) und WebSocket (12.3) nennen Fenster (Dauer, Bytes,
  Segmente), Limit, Gegenwerte (bei Zeit die Bytes, bei Speicher die Dauer, aus der Datenrate
  der scharfen, verbundenen Kanäle, float32, 48 kHz) und die Zeit, die auf dem freien Speicher
  noch Platz hat.
- **Neustart**: Nach einem Absturz bleibt ein Ring-Take ohne Abschluss zurück. Beim Start
  wird die Bibliothek durchsucht: Von einem unvollständigen Ring-Take werden die Dateien
  (Dateiköpfe gelten bis zum letzten Flush) in `take.json` eingetragen und der Take wird als
  vollständig (`recovered: true`) geführt. So zählen seine Segmente wieder zum Fenster. Andere
  unvollständige Takes werden nicht angefasst (`TODO_`, 12.2 `take`).

### 3.2 Start und Stop per Taste

- Taste **R** startet und stoppt die Aufnahme. Ein Stop innerhalb der ersten Sekunde nach
  dem Start MUSS ignoriert werden (Schutz vor Doppeltipp).

### 3.3 Überschreiben (Overwrite)

- Nimmt man über vorhandenes Material auf, folgt das Überschreiben der gewählten Ebene
  (Gruppe, Block oder Kanal, 6.1). Der Schnitt am vorhandenen Material geschieht beim Stop.
  Die Quelldaten bleiben unverändert (6, nicht-destruktiv).
- Vorschlag (12.7): beim Stop werden die Clips der aufgenommenen Spuren im Aufnahmebereich ausgeschnitten,
  als ein Undo-Schritt, immer auf Spurebene.
- Offen: Ebene (Gruppe, Block, Kanal), Verhalten bei mehreren betroffenen Clips und Rückgängig (TODO_).

### 3.4 Durchschleifen

- Bei **scharfer** Spur wird der Eingang auf den **Sender dieser Spur** durchgeschleift. Der
  Standard ist **an**.
- Beim **Abspielen** kommt auf dem Sender das Aufgenommene (nicht der Eingang).
- Das Durchschleifen ist ein Schalter **pro Spur**. Er ist auch im **Show-Modus** bedienbar.
- Der Durchschleifpfad MUSS die Aufnahme nicht beeinflussen (kein Blockieren des
  Aufnahmepfads, Audio-Thread ohne Allokation und Sperren).
- Der Prototyp in `web/` zeigt nur Schalter und Anzeige, kein Audio.
- Offen: zusätzliche Latenz des Durchschleifens und Verhalten beim Umschalten während
  der Aufnahme (TODO_).

**Umsetzung im Backend (Vorschlag, Milestone 13; Stand dieses Schritts)**

- **Schalter**: `thru` je Eingang (Standard `true`), persistent in `STATE_DIR/inputs.json`
  (12.5), per `PATCH /api/v1/inputs/{id}` mit `{thru}` (12.2). Der Schalter ist im Show-Modus
  und während der Aufnahme bedienbar und ändert nichts an der Aufnahme (beim Umschalten während
  eines Takes bleibt die Datei lückenlos; beantwortet die offene Frage "Umschalten während der
  Aufnahme").
- **Wirkung**: Ein Eingang wird durchgeschleift, solange er **scharf und verbunden** ist und
  `thru` gilt. Der Ausgang ist ein **MXL-Flow** in der eigenen Ausgangs-Domain
  (`MXL_OUTPUT_DOMAIN_DIR`, optional `MXL_OUTPUT_DOMAIN_ID`, 11): gleiche Kanalzahl, float32,
  48 kHz, **derselbe Sample-Index** wie der Eingang (kein Versatz der Zeitachse, nur die Latenz
  unten). Ohne `MXL_OUTPUT_DOMAIN_DIR` gibt es keinen Ausgang; der Status nennt den Grund
  (`thruLive.lastError`), die Aufnahme läuft unverändert. Die Domain wird angelegt, wenn
  `domain_def.json` fehlt, und nie überschrieben (V2); ein anderer Id in der vorhandenen Datei
  ist ein Fehler. Flow-Id: UUIDv5 unter der Domain-Id aus Spur und Kanalzahl (stabil über
  Neustarts; eine andere Kanalzahl ist ein anderer Flow).
- **Aufbau**: Ein eigener Thread je verbundenem Eingang liest denselben Ringpuffer wie der
  Writer-Thread und schreibt in den Ausgangs-Flow. Der Lese-Thread (Audio-Thread) tut dafür
  nichts; er bleibt ohne Allokation, Sperre und Logging. Ein Rückstand des Threads kostet nur
  Ausgangs-Samples, nie Aufnahme. Beim Ausschalten oder Entschärfen endet das Schreiben; beim
  Einschalten beginnt es am aktuellen Kopf des Rings.
- **Latenz (gemessen am Aufbau, nicht an einer Platform-Messung)**: Sicherheitsabstand des
  Lesers (A2: 50 ms) plus Abfrageintervall des Threads (5 ms) plus Blockgrösse (10 ms), also
  grob 65 ms. Eine Messung auf der Plattform: `TODO_`.
- **Sender (NMOS, Vorschlag)**: Je **verbundenem** Eingang (Format bekannt) mit konfigurierter
  Ausgangs-Domain (`MXL_OUTPUT_DOMAIN_DIR`, geladenes libmxl) registriert der Dienst in dieser Domain
  **Source, Flow und Sender** (IS-04) am selben Device wie die Receiver; ohne Ausgangs-Domain gibt es
  keine Sender. Eine Spur, die nicht verbunden ist, hat keinen Sender (kein Format).
  - **Schlüssel und IDs**: Der Schlüssel ist `out-<n>` (`n` = Nummer des Slots `in-<n>`); die IS-04-Ids
    von Source, Flow und Sender folgen wie die der Receiver aus `NMOS_SEED` und dem Schlüssel und sind
    über Neustarts stabil. Die **MXL-Flow-Id** im IS-05 (`mxl_flow_id`) ist die des Ausgangs-Flows
    (UUIDv5 unter der Ausgangs-Domain aus Slot und Kanalzahl, siehe oben); sie darf von der IS-04-Flow-Id
    abweichen (BCP-007-03, wie beim Audio Mixer). `mxl_domain_id` ist die Id der Ausgangs-Domain.
  - **Label (Vorschlag, `TODO_` bestätigen)**: `<NMOS_LABEL> Ausgang N` (N wie beim Receiver
    `<NMOS_LABEL> Eingang N`, die Slot-Nummer); Source, Flow und Sender tragen dasselbe Label. Die
    Beschreibung nennt die Kanalzahl. Ein Umbenennen der Spur ändert das Label nicht (die Plattform
    verbindet über Labels). Ein neues Label-Schema ist eine Breaking Change (CHANGELOG).
  - **Source**: Audio, Kanäle 1 bis N mit dem Label "1" bis "N" (Kanalnamen aus der Flow-Beschreibung:
    `TODO_`, 3.6); **Flow**: `audio/float32`, 48 kHz, 32 Bit.
  - **Lebensdauer**: Der Sender entsteht mit der Verbindung (`connected`) und verschwindet (Abmeldung bei
    der Registry) bei `disconnected`/`pending` und beim Löschen der Spur. Ändert sich die Kanalzahl der
    Verbindung, bleiben Schlüssel, IS-04-Ids und Label gleich; die Source (Kanäle) und der Sender
    (neue `mxl_flow_id`) werden aktualisiert. Der alte Ausgangs-Flow endet mit seinem Writer.
  - **IS-05**: `master_enable` des Senders **spiegelt `thru`**. `PATCH /api/v1/inputs/{id}` mit `thru` setzt
    `staged` und `active.master_enable` des Senders; eine Aktivierung des Senders (`master_enable` true
    oder false, sofort oder geplant) schaltet `thru` und damit auch den Schalter in der API, in
    `inputs.json`, im WebSocket und in den Metriken. Beides ist im Show-Modus und während der
    Aufnahme erlaubt (keine Sperre, wie der Schalter). Der Sender darf nur auf seinen eigenen
    Ausgangs-Flow aktiviert werden: eine andere `mxl_domain_id` oder `mxl_flow_id` bei `master_enable`
    true ist eine Ablehnung (HTTP 500 mit Begründung, `active` bleibt). `master_enable` ist der Schalter,
    nicht der Zustand des Schreibens: der Flow wird nur bei **scharfer** Spur geschrieben; ein
    aktiver Sender einer nicht scharfen Spur liefert noch nichts. `TODO_`: ob `master_enable` auch
    das Scharfsein abbilden soll.
  - **Persistenz**: Der Zustand steht in `thru` (`inputs.json`); die IS-05-Zustände der Sender werden
    **nicht** in `connections.json` gespeichert und nach dem Neustart aus `thru` neu gesetzt. Beim
    Wiederherstellen gespeicherter Verbindungen (`restore`) ändert kein Sender `thru`.
  - Die Ressourcen der Sender (IS-04) sind in der Registry nur zu sehen, solange der Eingang
    verbunden ist; ein Controller, der eine Route auf einen nicht verbundenen Eingang plant, findet
    keinen Sender (404). Auswirkung auf die Plattform: `TODO_`.
- **Abspielen**: Das Abspielen auf dem Sender gehört zum Player (Milestones 7 bis 9) und gibt
  es noch nicht.
- **Lesekonvention von libmxl (Korrektur)**: libmxl benennt einen Bereich mit dem Index seines
  **letzten** Samples (einschliesslich). Der Bereich `[start, start + count)` ist also der
  Bereich, der bei `start + count - 1` endet. Der Lese-Pfad der Engine hat bis Milestone 3
  `start` statt `start + count - 1` übergeben (aufgenommene Samples lagen 479 Samples vor
  ihrem Index); das ist korrigiert und mit einem nicht periodischen Test gesichert.

### 3.5 Delay-Kompensation (Vorschlag, noch nicht entschieden)

**Status: Vorschlag. Nicht entschieden, nicht umgesetzt, nicht in der Oberfläche.** Nichts
in diesem Abschnitt ist MUSS. Dieses **Kanal-Delay-Konzept** ist **getrennt** von der
**Anzeige-Verzögerung beim Mithören** (8.1.1): Diese ist entschieden und verschiebt nur die
Darstellung; das Kanal-Delay-Konzept hier bleibt Vorschlag.

Vorschlag:

- Ein **Kanal-Delay in Samples** wird als Metadatum pro Kanal gespeichert.
- Standard ist **Rohaufnahme** (Delay 0, es wird nichts verschoben).
- Bei **scharfem** Kanal ist der Wert **gesperrt**.
- Es gibt **nur positive Delays**, jeweils **gegen einen Referenzkanal** (der Referenzkanal
  hat Delay 0, die übrigen werden später gespielt).
- Das **Maximum** ist **1 s** (48000 Samples bei 48 kHz).

Offene Fragen:

- Soll das Kanal-Delay im Player (aPlay) bei der Wiedergabe, beim Schreiben oder nur als
  Metadatum wirken? (Die Anzeige-Verzögerung in 8.1.1 ist davon unabhängig.)
- Wirkt sie in Wiedergabe, Mithören, Export, oder nur als Metadatum im Export (iXML)?
- Wie wird der Referenzkanal gewählt (pro Block, pro Gruppe, pro Take)?
- Wo wird der Wert gespeichert (Edit-Liste, Take, Spur) und gilt er pro Kanal oder pro Block?
- Wie verhält sich der Wert zu Clips, die verschoben wurden, und zu Schnitten?
- Vorzeichenkonvention und Anzeigeeinheit (Samples, ms)?

### 3.6 Eingänge ohne feste Spurbreite (Wunsch von Jan, 31.12.2026)

Ziel: Konfigurationszeit sparen. Der Benutzer legt keine Kanalzahl und kein Format pro
Eingang fest; er routet beliebiges auf einen freien Eingang, und der Recorder richtet die
Spur danach ein. Der Audio-Mixer (AMX) der Plattform arbeitet bereits so (Eingänge
unabhängig von der Kanalzahl). Der AMX meldet das in NMOS als Receiver mit BCP-004-01-Caps:
Audio, float32, 48 kHz, Kanalzahl 1 bis 64 (geprüft im Quelltext des Mixers, `src/nmos.rs`,
Funktion `receiver`). aRec übernimmt diese Form (Milestone 2).

**Eingangs-Slots**

- Es gibt **keine feste Zahl** von Eingangs-Slots und keine Einstellung dafür. Slots
  entstehen mit **Spur erstellen** (6.4): Jede neue Spur ist ein neuer NMOS-Receiver ohne
  feste Breite. Er wird beim Anlegen bei der Registry registriert. Das **Löschen einer
  Spur entfernt den Receiver**. Technische Obergrenze der Slot-Zahl: `TODO_`.
- Die 64-Kanal-Grenze (Abschnitt 2) gilt für die **Summe der Kanäle aller verbundenen
  Slots**, nicht für die Zahl der Slots.
- Jeder Slot hat einen **stabilen Schlüssel**, der **einmal beim Anlegen** erzeugt wird
  (wie bei den Ausgängen von aPlay). Die IDs werden aus `NMOS_SEED` abgeleitet
  (Plattform-Vertrag V3) und hängen NIE von der Position in der Oberfläche ab.
- Anlegen und Entfernen eines Receivers zur Laufzeit: `insert_receiver` und `erase` von
  `mxl-nmos` melden die Änderung sofort an die Registry (Registrierung bzw. DELETE). Vor dem
  Entfernen wird die Verbindung gelöst (Flow freigeben, IS-05 `staged` und `active` leeren).
  Geprüft gegen eine Mini-Registry im Test (Milestone 2), nicht gegen nmos-cpp.
- Receiver-Label-Schema: `TODO_` (Vorschlag `<NMOS_LABEL> Eingang N`, in Milestone 2 so
  umgesetzt; N ist die Slot-Nummer, die nie wiederverwendet wird, nach dem Löschen entstehen
  also Lücken). Die Plattform
  verbindet über Labels. Ein neues Schema ist deshalb eine **Breaking Change** und MUSS im
  CHANGELOG stehen.
- Fähigkeiten der Receiver (IS-04): Audio, float32, 48 kHz, Kanalzahl 1 bis 64. Ausdruck in
  den Receiver-Caps (wie beim AMX): `media_types` `audio/float32`, ein Constraint-Set mit
  `urn:x-nmos:cap:format:channel_count` `{"minimum":1,"maximum":64}`,
  `urn:x-nmos:cap:format:sample_rate` `{"enum":[{"numerator":48000,"denominator":1}]}` und
  `urn:x-nmos:cap:format:sample_depth` `{"enum":[32]}`.

**Beim Verbinden (IS-05-Aktivierung)**

- Der Recorder liest die Beschreibung des verbundenen Flows und bestimmt die Kanalzahl.
  Das Spurformat folgt daraus automatisch:

  | Kanäle | Format |
  |---|---|
  | 1 | Mono |
  | 2 | Stereo |
  | 3 | 3.0 |
  | 4 | 4.0 Quadro |
  | 6 | 5.1 |
  | 8 | 7.1 |
  | 10 | 5.1.4 |
  | 12 | 7.1.4 |
  | andere Zahl N | Block "N ch" ohne Surround-Bedeutung |

- 4.0 Ambisonics wird nie automatisch erkannt; es ist nur manuell wählbar (siehe unten).
- Ein Block "N ch" hat keine Kanalbezeichnungen und keine Downmix-Bedeutung (8.1): die
  Kanäle sind einzeln, die interne Ablage bleibt eine Mono-Datei pro Kanal (2).
- **Nicht verbunden**: Der Slot ist leer, die Spur zeigt "nichts verbunden".
- **Anzeige pro Spur** (Ergänzung von Jan, 31.12.2026; Oberfläche siehe 13.1): drei
  Zustände. "Nichts verbunden" (IS-05 nicht aktiv), "verbunden" (Sender bekannt) und davon
  getrennt "Signal" bzw. "verbunden, aber kein Signal" (Pegel seit einer Schwelle unter
  dem Grenzwert; Schwelle und Dauer: `TODO_`). Eine **scharfgeschaltete Spur ohne
  Verbindung** wird deutlich markiert. **Alle scharf** meldet die Zahl der nicht
  verbundenen Spuren. Die Aufnahme wird dadurch **nie blockiert**.
- Metrik und API-Zustand pro Spur (verbunden, Signal): Name `TODO_`; Vorschlag in 12.2
  (`connection.state`: `disconnected`, `pending`, `connected`, `no_signal`).
- Summe über 64 Kanäle: Die Verbindung wird abgelehnt, der Benutzer bekommt eine Meldung.
  Im IS-05 ist das eine Ablehnung des Aktivierungs-Callbacks: HTTP 500 mit der Begründung im
  Feld `debug`, `active` bleibt unverändert (Annahme, so verhält sich `mxl-nmos`). Der
  endgültige Wortlaut: `TODO_` (aktuell englisch, nennt Kanalzahl, bereits verbundene Kanäle
  und die Grenze 64).
- Ein Flow, den es noch nicht gibt, wird angenommen; der Slot wartet (Kanäle werden noch
  nicht gezählt) und versucht es jede Sekunde erneut. Ein Flow, der dann nicht passt
  (Kanalsumme, Format), wird freigegeben; die Anzeige dafür: `TODO_`.

**Name**

- Der Spurname wird aus dem Label des verbundenen Senders (oder, falls es fehlt, des
  Flows) übernommen (Sender-Label über die Query API der Registry, Zeitgrenze unter 1 s;
  ohne Query API, ohne Sender oder ohne Treffer gilt das Label des Flows), **nur solange der Name nicht vom Benutzer vergeben wurde**. Danach ist
  er frei änderbar (6.4) und wird von einer neuen Verbindung nicht mehr überschrieben.
- Kanalnamen aus der Flow-Beschreibung, falls vorhanden: `TODO_` (Quelle und
  Abbildung prüfen).

**Format und Clips**

- Das Format der Spur folgt der **aktuellen Verbindung**. Bereits aufgenommene Clips
  behalten ihr eigenes Format (Vorschlag).
- Die manuelle Formatwahl (Oberfläche, CSV) gilt nur für **nicht verbundene** Slots. Bei
  einem verbundenen Slot ist ein Format in der CSV ein **Zeilenfehler** "folgt der
  Verbindung" (6.4).

**Sperren und Ausfall**

- Die Verbindung eines Slots darf nur im **Edit-Modus** geändert werden und nur, wenn die
  Spur **nicht scharf** ist und **nicht aufnimmt**. Im Show-Modus ist sie gesperrt (10).
  Eine Aktivierung, die dagegen verstößt, wird abgelehnt (HTTP 500 mit Begründung, Annahme
  wie oben), nicht verschoben. Das Wiederherstellen gespeicherter Verbindungen beim Start
  fragt die Sperre nicht ab.
- Fällt die Quelle während der Aufnahme weg, läuft die Aufnahme weiter. Die Lücke (Stille)
  wird gezählt und gemeldet, wie bei Lücken im MXL-Flow. Es wird nicht geraten oder
  stillschweigend ersetzt (Prinzip wie in 3.5: deutlich melden).

## 4. Wiedergabe

- Pro Spur MUSS ein NMOS-Sender existieren, der einen MXL-Audio-Flow in der Output-Domain
  (`MXL_OUTPUT_DOMAIN_DIR`, `MXL_OUTPUT_DOMAIN_ID`) bereitstellt.
- Transport: Play, Stop, Locate, Loop. Details TODO_.
- Zeitbereich und Loop werden nur im Lineal oben gezogen.
- Bei der Wiedergabe liefert der Sender das Aufgenommene (3.4).

### 4.1 Loop und Bereich (wie audio-ui)

- **Loop einschalten** springt sofort an den Loop-Start und spielt dort ab, ohne dass Start
  gedrückt werden muss.
- **Strg/Cmd+L** legt den Loop über die Auswahl (Bereich oder gewählte Clips). Ohne Auswahl
  schaltet es den Loop an oder aus.
- Der markierte **Bereich** hat oben in der Mitte einen **Gain-Griff** (hoch/runter ziehen,
  die Marke zeigt zum Beispiel "-1 dB") und in den oberen Ecken **Fade-Griffe** (Fade in,
  Fade out). Die Kurvenform der Fades wird per Klick gewählt: schnell, linear, langsam,
  glatt.
- Gain und Fades wirken direkt auf den Bereich, **ohne zu schneiden** (nicht-destruktiv).
- Befehle für den Bereich: Stummschalten, Ausschneiden, Löschen, Normalisieren.
- Die Oberfläche kennt zwei Button-Arten wie audio-ui: Icon-Buttons (Transport oben) und
  Buttons mit Text.

## 5. Take-Dialog, Bibliothek und Marker

- Nach einer Aufnahme MUSS ein Take-Dialog angeboten werden: gut / schlecht / löschen.
- Der Take-Name im Dialog ist automatisch vorausgefüllt (letzter Name, Zahl am Ende
  hochgezählt) und lässt sich überschreiben.
- Takes erhalten Name, Zeitstempel und Farbe (Vorschlag).
- Löschen MUSS bestätigt werden (Vorschlag).
- Ein Schalter im Menü bestimmt, ob jede neue Aufnahme automatisch einen Take anlegt. Bei
  aus wird an den letzten Take angehängt, ohne neuen Bibliothekseintrag und ohne
  Take-Dialog (Vorschlag).
- Marker lassen sich setzen, umbenennen und löschen. Im Show-Modus ist Löschen gesperrt,
  Setzen bleibt erlaubt.

### 5.1 Clip-Status gut/schlecht

- Jeder **Clip** hat einen Status gut oder schlecht. Der Status des Takes ist der
  **Standard**, der Status des Clips **übersteuert** ihn.
- Rechtsklick auf einen Clip: "Auf gut setzen" / "Auf schlecht setzen". Das Menü darf weitere
  Befehle haben: Teilen, Duplizieren, Löschen, Gain, Fade.
- Hat ein Take Clips mit unterschiedlichem Status, zeigt die Library "gemischt
  (3 von 18 gut)".
- Der Take-Schalter in der Library setzt weiterhin **alle** Clips des Takes.
- "Bad Takes ausblenden" blendet nur Takes aus, deren Clips **alle** schlecht sind.
- Der Schutz guter Takes in der Ringaufnahme (3.1) bei gemischten Takes: TODO_.

### 5.2 Take aus der Library auf die Timeline

- Entfernt man einen Take aus der Timeline, **bleibt er in der Library** und lässt sich per
  Rückgängig zurückholen.
- Ein Take lässt sich aus der Library per **Drag** oder **an der Cursorposition** auf die
  Timeline einsetzen.
- **Löschen aus der Library ist endgültig** (mit Bestätigung), es gibt keinen Papierkorb.

## 6. Bearbeitung (DAW-artig, nicht-destruktiv)

- Schneiden, Verschieben und Gain pro Clip. Die Quelldaten werden NIE verändert.
- Der Schnittzustand (Projekt) wird als Edit-Liste in `STATE_DIR/project.json` persistiert; Modell, Kommandos und
  Schnittstelle: 12.7.

### 6.1 Bearbeitungsstufen

- Bearbeitet wird auf drei Stufen: **Gruppe**, **Block**, **Kanal**.
  - Gruppe: Eine Aktion wirkt auf alle Clips der Gruppe, die zum selben Take gehören
    (Vorschlag).
  - Block: Eine Aktion wirkt auf alle Kanäle des Blocks.
  - Kanal: Eine Aktion wirkt auf einen Kanal.
- In keinem Modus werden zusätzlich einzelne Kanäle markiert, die nicht zur gewählten Stufe
  gehören.

### 6.2 Auswahl und Verschieben

- Auswahl wie im Datei-Explorer: Klick wählt einen Clip, Shift wählt einen Bereich, Strg
  (am Mac Cmd) fügt einzelne Clips hinzu oder nimmt sie weg, Ziehen in der Spur zieht ein
  Auswahlrechteck über mehrere Spuren. Ausgewählte Clips lassen sich gemeinsam verschieben.
- Clips lassen sich auf andere Spuren ziehen. Mono-Clips gehen auf jede Monospur. Ein
  einzelner Kanal eines aufgeklappten Blocks geht auf jede Monospur. Ganze Block-Clips gehen
  nur auf Blöcke gleichen Formats (Vorschlag).
- **Kanalzeilen** aufgeklappter Blöcke sind gültiges Ziel für Mono-Clips und einzelne
  Kanäle, wenn die Zeile frei ist. Ein herausgelöster Kanal kann zurück in seine
  Kanalzeile.
- Ein **verweigerter Drop** MUSS den Clip an seiner Stelle lassen: Meldung und Ergebnis
  stimmen überein, die Zeit ändert sich nicht.
- **Strg-Ziehen kopiert** (am Mac Cmd). **Alt** bleibt der Wechsel der Ebene (Einzelkanal).
- Die Statuszeile weist darauf hin: im Block- oder Gruppenmodus zieht ein Kanal den ganzen
  Block.
- Nach dem Herausziehen beider Stereo-Kanäle bleibt kein leerer Streifen mit "!" zurück.
- Eine Gruppenzeile wird nicht als Ziel für die nächste Spur gewählt.
- Ein Drag am linken Clip-Rand (Trimm-Griff) zeigt einen Hinweis, statt nichts zu tun.
- Ein Cursor-Klick im Lane setzt den Cursor wie bisher (jeder Klick setzt ihn).
- Clips haben **keine Farbleiste**. Die Farben von Gruppe und Spur bleiben. Ein Clip behält
  beim Verschieben auf eine andere Spur seine ursprüngliche Farbe.
- Die Statuszeile nennt die Auswahl nach Stufe, zum Beispiel «Gruppe Publikum gewählt
  (3 Spuren)», «Block Publikum Surround 5.1 gewählt (6 Kanäle)» oder «Kanal Ls gewählt».
  Im Modus Gruppe erscheint nie «1 Clip gewählt».
- Die Farbwahl in der Werkzeugleiste färbt die gewählten Clips. Das Kreuz setzt sie auf die
  Spurfarbe zurück.

### 6.3 Undo und Tastaturkürzel

- **Undo und Wiederherstellen** gibt es als Knöpfe und per Tastatur. Sie gelten nur für
  Schnitt und Bearbeitung, nicht für Aufnahmen. Tiefe 200 Schritte, nur im Speicher (Vorschlag, 12.7).
- **Tastaturkürzel** sind im Menü frei änderbar, mit Lernmodus (Taste drücken, zuweisen),
  wie beim Audioplayer. Beispiele: Teilen = C, Zoom rein = 2, Zoom raus = 1. Der
  Tastaturdialog MUSS vollständig lesbar sein (keine überlagerten Zeilen, auch bei den
  festen Kürzeln und der letzten Zeile). Lernen für beliebige Funktionen: 6.7.
- Ein USB-Shuttle (Shuttle Pro) wird über die Tastenzuordnung des Rechners angebunden, dann
  reicht der Lernmodus (Vorschlag). Direktes Auslesen per WebHID bleibt eine spätere Option.

### 6.4 Spuren und Gruppen verwalten

- Es gibt die Knöpfe **Gruppe erstellen** und **Spur erstellen**; ein Zahnrad-Menü gibt es
  nicht.
- Der Spurname wird per Einzelklick auf den Namen bearbeitet, das Format per Klick auf das
  Formatfeld (nur bei nicht verbundenen Slots und im Edit-Modus, 3.6), die Farbe per Klick auf den
  Farbstreifen. Ein Klick auf die übrige Zeile wählt die Spur. Gruppe und Spur haben je
  eine eigene Farbe.
- Die **Spurliste links** ist breiter als bisher, besonders der Gruppenkopf. Die Breite ist per
  Ziehen einstellbar, der Standard ist grösser, Namen werden nicht so stark gekürzt.
- Beim Start einer Aufnahme zeigt eine Gruppenzeile entweder einen **durchgehenden Balken**
  in der Gruppenfarbe oder nichts (keine kleinen Striche). Beim Stop verschwinden die Balken.
- Die Zuordnung einer Spur zu einer Gruppe geschieht durch Einordnen (Ziehen).
- **Namen per CSV** lassen sich exportieren und importieren. Spalten: Nummer, NMOS-UUID
  (optional), Name, Gruppe, **Format** (Mono, Stereo, 3.0, 4.0 Quadro, 4.0 Ambisonics, 5.1,
  7.1, 5.1.4, 7.1.4). Die Zuordnung läuft über die Spurnummer oder die NMOS-UUID.
  Dateikodierung und Trennzeichen: TODO_.
  - Das Format lässt sich per CSV nur bei **nicht verbundenen Slots** ändern. Bei einem
    verbundenen Slot gibt die Importvorschau den **Zeilenfehler** "folgt der Verbindung"
    (3.6); die übrigen Zeilen werden angewendet.
  - Im Show-Modus ist der CSV-Import des Formats gesperrt.

### 6.5 Bearbeiten während der Aufnahme (Schnittcursor)

- Die Sperre "Bearbeiten während der Aufnahme" gilt **nur im Show-Modus**.
- Im **Edit-Modus** gibt es einen zweiten Cursor, den **Schnittcursor**, getrennt vom
  **Aufnahmekopf** und in eigener Farbe.
- Teilen (C), Löschen, Verschieben, Trimmen, Gain und Fades wirken am Schnittcursor bzw. auf
  die Auswahl. Der Aufnahmekopf läuft weiter.
- Der gerade aufgenommene Clip ist **bis zum Stop ausgenommen**.
- Cursor-Sprünge im Lineal setzen den **Schnittcursor**, nie den Aufnahmekopf. Ein Sprung
  darf die Aufnahme nicht stören.
- Marker, Scharfschalten und Mithören bleiben während der Aufnahme frei. **Alle scharf** und
  **Spuren entschärfen** bleiben während der Aufnahme gesperrt.
- Der Export während der Aufnahme: 9.2.

### 6.6 Bereichsbearbeitung

Gain, Fades und die Befehle für den markierten Bereich: siehe 4.1. Sie sind
nicht-destruktive Edit-Listen-Einträge (6) und gelten für Undo (6.3).

### 6.7 Lernen für beliebige Funktionen

Wie beim Player (aPlay, Abschnitt "MIDI und Tastaturkürzel im Browser (Learn-Modus)" der
aPlay-Spezifikation; Details dort nachsehen, TODO_ Abgleich).

- Ein **Lern-Button** schaltet den Lernmodus ein. Man klickt ein Bedienelement an und drückt
  dann eine Taste oder sendet MIDI. Die Zuordnung wird gespeichert.
- Es gibt eine **Liste** der Zuordnungen. **Doppelbelegungen** MÜSSEN gemeldet werden.
- **Export und Import als JSON.**
- Lernen und Zuordnen gehen nur im **Edit-Modus**. Benutzen der Zuordnung im Show-Modus:
  (Vorschlag) erlaubt, TODO_ bestätigen.
- Beispiel: "Gruppe Drums scharf schalten".
- **Web MIDI** wird verwendet, wo der Browser es kann.
- Ob die Zuordnungen im Browser, in `STATE_DIR` oder im Projekt liegen: TODO_.

## 7. Timecode

- Der Recorder hat einen **Timecode-Receiver**. Die Quelle ist wählbar; zuerst wird der
  LTC-Receiver umgesetzt (Milestone 9).
- Weitere Quellen: TODO_. Framerate-Handhabung: TODO_.

## 8. Monitoring und Pegelanzeigen

### 8.1 Mithören per WebRTC

Entscheidung von Jan: Abhören läuft per WebRTC, wie beim Player (aPlay). Milestone 10.
Wortwahl: In der Oberfläche heisst es **"Mithören"** (englisch "Monitoring") mit
Kopfhörer-Symbol (Menü, Statuszeile "Mithören: 3 Kanäle", Panel), nicht "Hörweg". Diese
Spezifikation darf Abhören und Hörweg sagen.

- WebRTC ist nur der **Hörweg**. Es dient nicht der Aufnahme, nicht einem virtuellen
  Soundcheck, nicht der Pegelanzeige und nicht der Bedienung.
- Kette: Opus (Stereo, 10 ms Frames, 128 kbit/s), per RTSP an MediaMTX, im Browser per WHEP,
  wie bei aPlay.
- Die Latenz liegt bei etwa 80-150 ms (Richtwert, nicht zugesichert).
- **Abhörmischung**: eine Mischung **pro Sitzung**, ohne Mischpult-Funktionen. Es gibt nur
  die **Kanalwahl** (per Kopfhörer-Knopf an Kanal, Block oder Spur); es gibt **keinen Pegel
  und kein Panorama pro Kanal** (das macht der Audio-Mixer AMX). Mehrere gewählte Einzelkanäle
  gehen als Mono-Summe (Leistungssumme, Vorschlag) auf beide Ohren. Die Oberfläche zeigt die
  gewählten Kanäle und den Downmix an (ersetzt das Pegel/Pan-Panel des Prototyps).
- **Downmix auf Stereo (ab 3.0), nur fürs Mithören**:
  - Ein Block mit drei oder mehr Kanälen (3.0, 4.0 Quadro, 5.1, 7.1, 5.1.4, 7.1.4) wird im
    Hörzweig auf Stereo heruntergemischt, mit Anzeige in der Oberfläche. Für Mono und
    Stereo gibt es keinen Downmix.
  - Es gilt **ITU-R BS.775**: Center und Surrounds mit **-3 dB**, Höhenkanäle mit **-6 dB**,
    **LFE weggelassen**.
  - Die **Aufnahme bleibt immer diskret**. Der Downmix verändert weder Aufnahme noch
    Dateien noch Export.
  - Die **Meter zeigen die Kanäle** (8.2), nicht den Downmix.
  - Ein **weicher Limiter** wirkt **nur im Hörzweig**, nie in der Aufnahme.
  - Ambisonics (4.0): Downmix auf Stereo nicht festgelegt (TODO_).
- **Preset-Format des Audio-Mixers**: Der Downmix ist als Preset beschreibbar, im Format des
  MXL Audio Mixers (Schlüssel und JSON-Aufbau: TODO_, aus dem Mixer übernehmen).
  - Formate: mono, stereo, 3.0, 5.1, 7.1, 5.1.4, 7.1.4. (4.0 Quadro im Preset: TODO_.)
  - Verstärkung pro Eintrag von **-inf** (als Text "-inf") bis **+24 dB**.
  - API-Pfade wie bei aPlay: `GET /downmix`, `PUT /downmix`, `DELETE /downmix` (zurück auf
    BS.775) und `GET /downmix/reference` (liefert die BS.775-Referenz). Präfix `/api/v1` (12.2,
    8.1.2); Authentisierung: wie die übrige API (14.1).
- **Zwei Hörarten** (Vorschlag): live die Eingänge, und aufgenommene Dateien. Dateien werden
  blockweise von der Platte gelesen, nie ganz in den Arbeitsspeicher.
- **Pegel** kommen per WebSocket (10 Hz, dBFS pro Kanal) mit Clip-Anzeige pro Kanal.
- Der Encoder läuft in einem eigenen Thread, nie im Audio-Thread. Die Aufnahme hat Vorrang.
- Das Hören startet auf Abruf mit Keepalive; ohne Keepalive stoppt es nach 15 s.
- WHEP-Antworten 404 und 503 zeigt die Oberfläche als "Hören nicht bereit" bzw. "Mithören
  nicht bereit" (Wortlaut TODO_).
- Einstellungsnamen wie bei Mixer und aPlay (Vorschlag, Milestone 10 in der Konfiguration
  umgesetzt, Abschnitt 11): `PREVIEW_PUBLISH_URL`, `PREVIEW_PATH_PREFIX`, `PREVIEW_WHEP_URL`,
  `MEDIAMTX_API_URL`, `MEDIAMTX_RTSP_PORT`, `MEDIAMTX_WHEP_PORT`, `MEDIAMTX_ICE_UDP_PORT`,
  `MEDIAMTX_BIN`. Default-Ports des eingebauten MediaMTX: **8974/8619/8219**; sie
  unterscheiden sich von denen von aPlay (8964/8609/8209) und vom Mixer. Pfad-Präfix
  `stack/audio-recorder`. (Entscheidung von Jan, 31.12.2026; Hinweis: gegen die echte Port-Übersicht des Stacks prüfen, sobald vorhanden.)
- **MXL braucht keinen Port**, nur Pfade (Domain-Verzeichnisse). Ports gibt es nur für HTTP,
  NMOS und das Mithören.
- **Betrieb auf der Plattform** (Quelle: Projektdokument zu Ports, Backend, MXL, NMOS und
  WebRTC; aPlay läuft so, das Hören funktioniert): Der Recorder übernimmt denselben Weg wie
  aPlay, mit gleichen Variablen und dem **gemeinsamen MediaMTX** des Stacks.
  - Im Stack belegte Plattformwerte des gemeinsamen MediaMTX: RTSP **8554**, WHEP **8889**,
    ICE-UDP **8189**. Die API des MediaMTX liegt **nur auf localhost** (9997).
  - Variablen: `PREVIEW_PUBLISH_URL` (RTSP-Ziel), `PREVIEW_WHEP_URL`, `MEDIAMTX_API_URL`
    (localhost, 9997) und `PREVIEW_PATH_PREFIX`. Beispielwerte der drei URLs: TODO_ (aus dem
    Stack übernehmen). Defaults: keiner der drei URLs ist vorbelegt; ohne
    `PREVIEW_PUBLISH_URL` läuft der eingebaute MediaMTX (8.1.2).
  - **Nur der Pfad-Präfix trennt die Programme** im gemeinsamen MediaMTX; der UDP-Port bleibt
    derselbe, daher ist keine neue Freigabe nötig.
  - Die **eingebauten MediaMTX-Ports** (`MEDIAMTX_RTSP_PORT`, `MEDIAMTX_WHEP_PORT`,
    `MEDIAMTX_ICE_UDP_PORT`, `MEDIAMTX_BIN`) gelten **nur im Einzelbetrieb** mit eigenem
    MediaMTX-Kindprozess.
  - **WHEP-Anfragen gehen an den eigenen Web-Port** des Recorders:
    `POST /api/v1/whep/<Pfad>`. Antwort **404**, bis der Strom da ist, **503** ohne
    MediaMTX.
  - **UDP-ICE läuft nicht durch die Ingress**; der Browser muss den ICE-UDP-Port des MediaMTX
    direkt erreichen.
  - `NMOS_HOST_ADDRESS` ist beim **eingebauten** MediaMTX zugleich die ICE-Adresse.
- **Ports des Recorders** (Entscheidung von Jan, 31.12.2026; Hinweis: gegen die echte Port-Übersicht des Stacks prüfen, sobald vorhanden): `WEB_PORT` **8210**, `NMOS_PORT` **3362**
  (NMOS-WebSocket 3363, Stand Milestone 2 nicht umgesetzt, siehe Abschnitt 11), eingebauter MediaMTX RTSP/WHEP/ICE **8974/8619/8219**,
  `PREVIEW_PATH_PREFIX` `stack/audio-recorder`. Zur Einordnung (nur Beleg): aPlay Web 8200
  und NMOS 3352, Mixer Web 8190 und NMOS 3342.
- **Netzfreigaben**:

  | Richtung | Ziel | Port | Zweck |
  |---|---|---|---|
  | Eingang über Ingress | Recorder | TCP `WEB_PORT` | Oberfläche, API, WHEP |
  | Intern | Recorder | `NMOS_PORT` und `NMOS_PORT`+1 | NMOS-API und WebSocket |
  | Ausgehend | NMOS-Registry und Query | `NMOS_REGISTRY_PORT`, `NMOS_QUERY_PORT` | Registrierung, Abfrage |
  | Ausgehend | gemeinsamer MediaMTX | RTSP (8554), API (9997, localhost) | Publish, Pfadverwaltung |
  | Browser zu MediaMTX | gemeinsamer MediaMTX | UDP ICE (8189) | WebRTC-Audio |

- Offen: ICE-Port und TURN, gemeinsames Crate mit aPlay, und die Prüfung der Ports gegen die
  echte Port-Übersicht des Stacks (welche Port-Paare wirklich frei sind).
- Quellenangabe: Wird Code aus dem MXL Audio Mixer (MIT) übernommen, gehört er in
  THIRD_PARTY_NOTICES.md. Für die Aufnahme-Engine (Milestone 1) ist das geschehen; für den
  Hörweg (Milestone 10: RTSP-Publisher, MediaMTX-Betrieb, Downmix-Preset, Mischung) ist es
  über aPlay (MIT, derselbe Eigentümer, selbst vom Mixer abgeleitet) geschehen.
- Prototyp: Mithören steht standardmässig auf **"noch nicht aktiv (Vorschau)"**, es kommt
  kein Ton. Die Kopfhörer-Knöpfe bleiben bedienbar. Die Testauswahl im Menü ist klar als
  "Test" beschriftet: "bereit", "Strom noch nicht da (WHEP 404)", "Server nicht erreichbar
  (WHEP 503)".

#### 8.1.1 Anzeige-Verzögerung beim Mithören (Entscheidung von Jan)

Das Hören im Browser per WebRTC kommt etwa 80-150 ms später als das, was die Oberfläche
zeigt; Cursor und Pegelanzeigen laufen dem Ton voraus. Die Kompensation lässt die Anzeige
(Wiedergabe-Cursor, Meter, Clip-LED) um die Hörverzögerung **zurückfallen**.

- Drei **Modi**, **gemerkt pro Browser**: **"Automatisch"** (Standard), **"An"** und **"Aus"**.
  - Automatisch: Die Verzögerung schaltet sich zu, sobald ein Kopfhörer (Mithören per WebRTC)
    aktiv ist, und wieder ab, wenn kein Kopfhörer aktiv ist.
  - Beim Hören über den **MXL-Mixer** ist im Recorder kein Kopfhörer aktiv, die Anzeige läuft
    also ohne Verzögerung (dort beträgt sie nur etwa 10 ms, die Kompensation würde die Anzeige
    sichtbar nachziehen und stört). Mit "Aus" lässt sie sich auch dauerhaft abschalten.
- Der Wert ist in **ms einstellbar**. Standard 100 ms (Vorschlag). Eine automatische Messung
  aus dem WebRTC-Weg ist ein späterer Vorschlag.
- Sie wirkt **nur auf die Darstellung** (Cursor, Meter), nie auf Aufnahme, Schnitt oder
  Ausgänge. Bearbeitungen (Teilen, Marker setzen) arbeiten an der echten Position.
- Prototyp: Menü "Anzeige-Verzögerung (Mithören)" mit Modus
  (Automatisch/An/Aus) und ms-Wert, simuliert.
- Das ist **etwas anderes** als das Kanal-Delay-Konzept in 3.5, das weiter nur Vorschlag ist.

#### 8.1.2 Umsetzung im Backend (Milestone 10, Stand: nur Backend)

Die Oberfläche (`web/`) ist noch nicht angebunden. Umgesetzt ist der Hörweg im Backend mit den
Entscheidungen dieses Abschnitts; was hier nicht steht, gilt wie in 8.1.

- **Hörsitzung.** Jede Browser-Sitzung hat höchstens einen Hörstrom. Die Sitzungskennung wählt
  der Client (Zeichen `a-z 0-9 -`, 1 bis 40). Höchstens **8 gleichzeitige Sitzungen**
  (Annahme, nicht von Jan vorgegeben); eine neue Sitzung darüber: 409 `monitor_limit`.
  Die Pfade auf MediaMTX sind `<PREVIEW_PATH_PREFIX>/<Sitzung>`.
- **Kanalwahl** (nur Auswahl, kein Pegel, kein Panorama): eine Liste von Einträgen
  `{input, channel?}`. `input` ist der Eingangs-Slot (`in-<n>`, die **Spur** der Oberfläche),
  `channel` ein Kanal dieser Spur, **1-basiert** (wie die Dateinamen `_NN`, 3.6). Ein Eintrag
  ohne `channel` wählt den **Block**. **Gruppen** kennt das Backend noch nicht (Milestone 6):
  der Client löst eine Gruppe in ihre Spuren auf. Doppelte Einträge zählen einmal.
- **Mischung.** Ein Block mit 1 Kanal geht auf beide Ohren, Stereo bleibt Stereo, ein Block ab
  3 Kanälen wird mit dem **Downmix** (8.1) auf Stereo gemischt. Einzelne Kanäle (Einträge mit
  `channel`) gehen als **Mono-Leistungssumme** (Summe geteilt durch die Wurzel der Anzahl) auf
  beide Ohren. Mehrere Blöcke und die Kanalsumme werden addiert; danach wirkt der **weiche
  Limiter** (ab 0,9 Vollaussteuerung biegt die Summe mit `tanh` gegen 1,0, nie darüber). Die
  Mischung liest nur; Aufnahme, Meter und Dateien bleiben unberührt.
- **Formate im Hörzweig.** Definiert ist der Downmix für 3.0, 4.0 (Quadro), 5.1, 7.1, 5.1.4 und
  7.1.4 (Reihenfolge nach 2.1; die Reihenfolge der Höhenkanäle ist dort `TODO_`, **Annahme**:
  links und rechts wechseln sich ab, also `Ltf Rtf Ltr Rtr`). Ein verbundener Block mit anderer
  Kanalzahl (`n<N>`, Ambisonics) lässt sich nur **kanalweise** hören; ein Eintrag ohne
  `channel` dafür ist 400 `unsupported_format`. Ein Eingang, der erst später verbunden wird,
  ist zulässig; bis dahin (und bei unpassendem Format) kommt Stille.
- **Downmix-Preset.** Gilt für das ganze Backend (nicht pro Sitzung), gespeichert in
  `STATE_DIR/downmix.json` (atomar), zurück auf BS.775 mit `DELETE`. Für Mono und Stereo gibt
  es keinen Downmix: Einträge dafür werden angenommen und gespeichert, im Hörzweig aber nicht
  angewendet. Format: wie aPlay (Vorlage: Preset des MXL Audio Mixers), `matrices[]` mit `from`,
  `to` (nur `stereo` wird gebraucht) und `gains_db[Ausgang][Eingang]`, `"-inf"` als Text, höchstens
  +24 dB; auch die ganzen Mixer-Einstellungen (`presets[]`, `settings.downmix_set`) werden
  angenommen. Das Format `4.0` (Quadro) steht nicht in der Formatliste des Presets (TODO_): dafür
  gilt immer BS.775. Schlüssel und Aufbau sind aus dem Format von aPlay übernommen, nicht gegen
  den Mixer geprüft (TODO_).
- **Hörzweig.** Ein eigener Thread je Sitzung liest aus den Ringpuffern der Engine (der
  Lese-Thread der Engine wird nicht berührt, keine Sperre und keine Allokation auf dessen Pfad),
  mischt Blöcke zu 10 ms (480 Samples), kodiert Opus (Stereo, 10 ms, 128 kbit/s) und sendet
  per RTSP. Er liest **etwa 20 ms hinter dem Schreibkopf** des Rings; fällt er mehr als **80 ms**
  zurück (Annahmen, Richtwerte), springt er vor und zählt die übersprungenen 10-ms-Blöcke. Bricht
  die RTSP-Verbindung ab oder ist MediaMTX noch nicht da, wiederholt er den Verbindungsaufbau
  jede Sekunde, solange die Sitzung lebt; `state` ist dann `connecting` mit `error`.
- **Keepalive.** Jedes `PUT` und `POST .../keepalive` hält die Sitzung am Leben; nach
  **15 s** ohne Lebenszeichen stoppt der Strom (8.1).
- **WHEP.** `POST /api/v1/whep/<Pfad>` (Body `application/sdp`, höchstens 64 KiB) wird an den
  WHEP-Teil des MediaMTX weitergereicht (`PREVIEW_WHEP_URL`, ohne den Wert beim eingebauten
  MediaMTX `http://127.0.0.1:<MEDIAMTX_WHEP_PORT>`); Status, `Content-Type` und Body kommen
  zurück (201 mit der SDP-Antwort, 404 solange der Strom fehlt). 503, wenn MediaMTX nicht
  erreichbar ist oder (geteilter MediaMTX ohne `PREVIEW_WHEP_URL`) keine WHEP-Adresse bekannt
  ist. Erlaubt sind nur Pfade unter `PREVIEW_PATH_PREFIX` (sonst 404). Der `Location`-Header
  (Sitzungsressource für `PATCH`/`DELETE`) wird nicht weitergereicht; der Browser schliesst die
  Verbindung über die Peer-Connection (TODO_: Sitzungsressource durchreichen). Die Antwort des
  `PUT` nennt die Adresse relativ zum Web-Port: `whepUrl` = `/api/v1/whep/<Pfad>`.
- **Eingebauter MediaMTX** (ohne `PREVIEW_PUBLISH_URL`): ein Kindprozess (`MEDIAMTX_BIN`), den
  der Recorder mit einer erzeugten Konfiguration `STATE_DIR/mediamtx.yml` startet: RTSP nur auf
  `127.0.0.1:<MEDIAMTX_RTSP_PORT>`, WHEP auf `127.0.0.1:<MEDIAMTX_WHEP_PORT>` (erreichbar nur über
  den Proxy oben), ICE-UDP auf `<MEDIAMTX_ICE_UDP_PORT>`, ICE-Adresse `NMOS_HOST_ADDRESS`
  (sofern gesetzt), API, Metriken, HLS, SRT, RTMP und MoQ aus (es bleiben genau RTSP, WHEP und der ICE-Port), Veröffentlichen nur von Loopback und nur unter dem
  Präfix. Endet der Kindprozess, startet ihn der Recorder nach 1 s, dann 2, 4 bis 30 s neu
  (zurück auf 1 s nach einer Minute Laufzeit). Beim Beenden (V8) wird er gestoppt. Sind die
  Ports belegt, endet der Start mit Exit 75. Ist `MEDIAMTX_BIN` nicht ausführbar, startet der
  Recorder trotzdem (Warnung, `mediamtx.running` false, Hören nicht bereit).
- **API** (Präfix `/api/v1`, wie 12.2): `GET /monitor`, `PUT|GET|DELETE /monitor/{session}`,
  `POST /monitor/{session}/keepalive`, `POST /whep/{pfad}`, `GET|PUT|DELETE /downmix`,
  `GET /downmix/reference` (Einzelheiten in 12.2). Die Authentisierung gilt später wie für die
  übrige API (12.4, TODO_).
- **Nicht umgesetzt:** Hören aufgenommener Dateien (zweite Hörart, Abschnitt 8.1), die
  Anzeige-Verzögerung (8.1.1, Oberfläche), Ambisonics-Downmix (TODO_), Sitzungsressource und
  Trickle-ICE per `PATCH`, Pfadverwaltung über `MEDIAMTX_API_URL` (die Einstellung wird gelesen
  und geprüft, sonst nicht verwendet), automatische Latenzmessung.

### 8.2 Pegelanzeigen

- Pegel (Meter) und Live-Peaks werden über WebSocket geliefert (Milestone 3).
- Pegelanzeigen sind senkrecht. Jeder Balken ist so hoch wie eine Kanalzeile. Ein Mono-Kanal
  hat einen Balken, bei Multichannel stehen die Balken nebeneinander und sind schmaler. Die
  Zeilenhöhe ist einstellbar.
- Die Meter zeigen immer die **Kanäle** der Spur, auch wenn der Hörzweig heruntergemischt
  wird (8.1). Bei eingeschalteter Anzeige-Verzögerung fallen sie zurück (8.1.1).

### 8.3 CPU- und RAM-Anzeige

- Wie beim Player: Anzeige von CPU und RAM für **Prozess** und **System**, zusätzlich der
  **Füllstand des Schreibpuffers** der Aufnahme.
- Metrik- und API-Namen: TODO_ (V7). Der Prototyp simuliert die Werte.

## 9. Export und Projekt

- Export der Spuren nach **Mehrkanal-BWF** und **RF64 WAV** (Milestone 11). Metadaten
  (bext, iXML): 9.3 (Vorschlag). Für Ambisonics (2.1) wird der Formatname im iXML geschrieben.
  Renderer und Job-Schnittstelle (nur Backend): 9.3 und 9.4.
- Das ganze **Projekt** lässt sich als JSON exportieren und importieren, wie beim
  Audioplayer. Das Audio kommt als ZIP dazu. Die Audioformate gehen bis 7.1.4, inklusive
  3.0, 4.0 Quadro, 4.0 Ambisonics und 7.1. Zusammenhang mit
  `GET/POST /api/v1/config/export|import` (V10) und die Endpunkte des ZIP-Pakets: TODO_.

### 9.1 Export-Dialog

- Der Export ist eine **Kopie**; das Original bleibt vollständig.
- Wählbarer **Bereich**: von **Marker bis Marker**, zusätzlich ein freier Zeitbereich und der
  markierte Bereich.
- **Mehrere Abschnitte** zwischen Markern lassen sich auf einmal exportieren; die Dateien
  werden nach den Markern benannt (Muster bei doppelten Namen: TODO_).
- Das Zielformat ist aus den Formaten in 2.1 wählbar.

### 9.2 Export während der Aufnahme

- Der Export ist nur im **Edit-Modus** möglich, auch während der Aufnahme. Im Show-Modus ist
  er gesperrt.
- Exportierbar sind fertige Takes und der laufende Take "bis jetzt" (nur das bereits
  Gespeicherte).
- Der Export läuft **gedrosselt mit niedriger Priorität** und **pausiert bei vollem
  Schreibpuffer**. Die **Aufnahme hat Vorrang** (V12: Audio-Thread schreibt nie selbst auf
  Platte).
- Konkrete Drosselung (Rate, Threads): Vorschlag in 9.4 ("Drosselung"), Werte `TODO_`
  (Messung auf der Plattform).

### 9.3 Renderer (Entwurf, Milestone 11, nur Backend)

Alles in 9.3 und 9.4 ist ein **Vorschlag**, solange Jan es nicht bestätigt. Die Oberfläche
(`web/`) wird später angebunden. Der Export liest das **Projekt** (12.7) als Momentaufnahme
beim Start des Jobs und die Audiodateien der Takes (`LIBRARY_DIR`); er verändert keines von
beiden (9.1: Kopie). Später geänderte Clips wirken nicht auf einen laufenden Job.

**Ausgabedateien.** Je Spur und Abschnitt eine Datei mit den Kanälen der Spur in der
Reihenfolge von 2.1 (Mono: Mono, Stereo: Stereo, alle anderen Formate einschliesslich
`n<N>`: eine Mehrkanaldatei). Mit `split:"channel"` (Vorschlag) stattdessen eine
Mono-Datei je Kanal. Abtastrate 48 kHz.

- **Container:** WAV mit BWF-Chunks, Reihenfolge `fmt `, `bext`, `iXML`, `data`, danach
  optional `cue ` und `LIST adtl` (Marker). Bis zwei Kanäle und 16 Bit: `fmt ` als PCM
  beziehungsweise IEEE-Float (Format 1 und 3); sonst `WAVE_FORMAT_EXTENSIBLE` mit
  Kanalmaske: 3.0 = 0x7, 4.0 Quadro = 0x33, 5.1 = 0x3F, alle anderen 0 (nicht festgelegt).
  Für 7.1 (Spec-Reihenfolge `Lss Rss Lrs Rrs`) gibt es keine Maske, die diese
  Reihenfolge wiedergibt (0x63F liest die Kanäle 5 und 6 als rückwärtige Lautsprecher);
  die Kanalnamen stehen im iXML (`TODO_`: Bestätigung).
- **RF64:** Mit `container:"auto"` (Vorgabe) schreibt der Renderer RIFF, solange die ganze Datei
  höchstens 4 GiB minus 64 KiB (0xFFFF0000 Byte) gross ist, sonst **RF64** (`RF64`, `ds64`
  mit 64-Bit-Grössen, Grösse 0xFFFFFFFF in RIFF-Kopf und `data`). `container:"rf64"` erzwingt RF64.
  Die Länge steht vorab fest (Bereich x Kanäle x Bytes), die Kopfzeile ist beim Schreiben
  schon endgültig.
- **Bit-Tiefe** `bitDepth`: 16, **24 (Vorgabe, wie im Prototyp)** oder 32 (IEEE-Float). Bei
  16 und 24 Bit ist die Umrechnung aus float32 eine Reduktion: **TPDF-Dither** (Vorgabe
  `dither:"tpdf"`, Dreieck-Verteilung von +-1 LSB aus zwei Gleichverteilungen, deterministischer
  Zufallsgenerator je Datei), Rundung auf die nächste Stufe, Begrenzung auf den Bereich der
  Ganzzahl (Zähler `clippedSamples` im Job). `dither:"none"` schaltet den Dither ab. Bei 32 Bit
  Float: kein Dither, keine Begrenzung, Werte über 1 bleiben erhalten, ohne Gain und Fade
  sind die Proben **bitgleich** zur Quelle.

**Signalweg je Spur, Kanal und Abschnitt** (Reihenfolge; Vorschlag):

1. **Clip-Auswahl:** alle Clips der Spur, die den Abschnitt schneiden. Nicht hörbar und damit
   ausgeschlossen: Clips mit `muted` und **schlechte** Clips (`bad` des Clips, sonst `bad` des Takes,
   5.1), ausser bei `includeBad:true` (Vorgabe false).
2. **Quelle:** je Quellkanal aus `clip_sources` (12.7): Slot, Kanal der Datei `<slot>_<NN>.wav`
   (mehrere Teile `_p<N>` zählen als eine durchgehende Datei), Kanalzeile der Spur = Ausgabekanal.
   Die Probe zur Zeit `t` ist die Quellprobe bei `srcOffset + (t - start) - chOffset[Zeile]`
   (relativ zum Take-Start); ausserhalb der Datei und in Lücken: **Stille**. Der Clip selbst
   gilt von `start` bis `start + dur`.
3. **Clip-Gain** `gainDb` und **Fades** (`fadeIn`, `fadeOut` auf `dur/2` begrenzt). Formen wie im
   Prototyp, mit `x` von 0 (stumm) bis 1 (voll): `fast` = 1-(1-x)^2, `linear` = x, `slow` = x^2,
   `smooth` = x^2 (3-2x); beim Fade-out läuft `x` rückwärts.
4. **Summe:** Clips, die sich auf derselben Kanalzeile überlappen (nach einem Import oder
   Überschreib-Schnitt möglich), werden addiert.
5. **Bereichs-Hüllkurven** `envs` (12.7): Gain und Fades im Bereich [a, b) auf das Summensignal aller
   Spuren; mehrere Hüllkurven multiplizieren sich. Das ist die Reihenfolge nach den Clip-Werten
   (in 12.7 war sie offen).
6. **Mute und Solo** je Spur (Vorgabe `applyMuteSolo:true`): gibt es eine Spur mit Solo, sind nur
   Spuren mit Solo hörbar, sonst alle ohne Mute. Nicht hörbare Spuren werden **nicht
   geschrieben** und stehen in `skipped[]` (`muted` oder `not_soloed`).
7. Umrechnung auf die Bit-Tiefe (oben). Ein Normalisieren gibt es im Export nicht: die Bereichsfunktion
   `normalize` (12.7) ändert `gainDb` im Projekt und wirkt so im Export.

**Bereich und Abschnitte** (9.1). Zeiten sind absolute Frames (12.7). `range.kind`:
`all` (von der frühesten Clip-Grenze der gewählten hörbaren Spuren bis zur spätesten), `free`
und `selection` (`a`, `b`), `markers` (`from` und `to`, Marker-Ids, `to` nach `from`) und
`sections` (Liste von Marker-Ids; jeder Abschnitt geht vom Marker bis zum nächsten Marker
des Projekts in der Zeit; der letzte Marker hat keinen Abschnitt). Abschnitte ausserhalb der Clips
sind Stille. Ein Abschnitt hat mindestens 1 Frame.

**Dateinamen.** Erlaubt: `A-Z a-z 0-9 ä ö ü Ä Ö Ü _ . -`, alles andere wird `_` (wie im Prototyp).
`<Abschnitt>_<Spur>.wav`, bei genau einem Abschnitt der Arten `all`, `free`, `selection` nur
`<Spur>.wav`. Abschnittsname: Markername (bei `sections` und `markers` der Name des Startmarkers),
`Session` (`all`), `Bereich` (`selection`), `Zeit_<a>-<b>s` (`free`, Sekunden, höchstens 3
Nachkommastellen). Mit `split:"channel"` folgt `_<Kanalname>` (Kanalnamen unten). **Doppelte Namen
(Lösung für `TODO_` in 9.1, Vorschlag):** ab der zweiten gleichnamigen Datei wird `_2`, `_3` vor
`.wav` angehängt (ohne Beachtung der Gross-/Kleinschreibung).

**Kanalnamen** (für iXML und `split:"channel"`): die Namen aus 2.1 (`M`, `L`, `R`, `C`, `LFE`,
`Ls`, `Rs`, `Lss`, ...; `W Y Z X` bei Ambisonics; `1` bis `N` bei `n<N>`). Für die vier Höhenkanäle
von 5.1.4 und 7.1.4 (2.1: `TODO_`) gilt vorläufig `H1` bis `H4`.

**Metadaten:**

- `bext`: `Description` = Abschnittsname und Spurname; `Originator` = `aRec`;
  `OriginationDate`/`OriginationTime` = Start des Jobs (UTC); `TimeReference` = **absoluter
  Sample-Index des ersten Frames der Datei** (Start `a` des Abschnitts, wie A3 der Aufnahme:
  Plattform-Uhr, nicht "seit Mitternacht"); BWF-Version 1.
- `iXML` (Version 1.5): `TAPE` = Abschnittsname, `NOTE`, `SPEED` (`FILE_SAMPLE_RATE`,
  `AUDIO_BIT_DEPTH`), `TRACK_LIST` mit `TRACK_COUNT` und je Kanal `CHANNEL_INDEX`, `INTERLEAVE_INDEX`,
  `NAME` (`<Spurname> <Kanalname>`, bei Mono nur der Spurname). Dazu ein `USER`-Block mit den
  Feldern `AREC_TRACK_FORMAT` (Format-Kennung aus 2.1) und, **für Ambisonics**,
  `AREC_AMBISONICS_ORDER` (1), `AREC_AMBISONICS_CHANNEL_ORDER` (`ACN W Y Z X`) und
  `AREC_AMBISONICS_NORMALIZATION` (`SN3D`). Diese Feldnamen sind ein **Vorschlag** und lösen
  das `TODO_` aus 2.1 nur vorläufig.
- **Marker** (`markers:"cue"`, Vorgabe `"none"`): je Marker, der im Abschnitt liegt (a <= t <= b), ein
  Eintrag in `cue ` und ein `labl` in `LIST adtl`, Position in Frames ab Dateianfang. Ein CSV
  der Marker gibt es nicht (Format von 6.4 ist `TODO_`).

### 9.4 Export-API (Entwurf, Milestone 11)

Der Export ist ein **Job**: `POST /api/v1/exports` legt ihn an und kehrt sofort zurück; ein
Arbeits-Thread (`arec-export`) rendert die Dateien nacheinander, **ein Job zugleich**, weitere
warten in einer Warteschlange (höchstens 4 wartende Jobs, sonst 409 `export_queue_full`).
Der Export ist nur im **Edit-Modus** anlegbar (409 `show_mode`, 9.2); Abfragen, Abbrechen,
Löschen und Herunterladen gehen auch im Show-Modus.

`POST /api/v1/exports`, Body (alle Felder optional ausser `range`; unbekannte Felder: 400):

```json
{
  "tracks": ["in-1", "in-2"], "groupId": null,
  "range": {"kind": "sections", "markers": ["m1", "m2"]},
  "bitDepth": 24, "dither": "tpdf", "split": "track", "container": "auto",
  "markers": "none", "includeBad": false, "applyMuteSolo": true
}
```

- `tracks` (Spur-Ids) und `groupId` schliessen sich aus (400); ohne beide alle Spuren.
  `range`: wie in 9.3. `includeRunning` (Vorgabe true): enthält während der Aufnahme den laufenden
  Take "bis jetzt" (9.2, siehe unten).
- Die Antwort ist 201 mit dem **Job**. Zur Prüfung beim Anlegen: unbekannte Spur oder Marker,
  `a` >= `b`, ungültiger Wert (400 `invalid_request`), nichts zu exportieren (keine hörbare Spur,
  kein Abschnitt: 400 `nothing_to_export`), Marker-Bereich ohne Frames.

**Job:**

```json
{
  "id": "<32 Hex-Zeichen>", "state": "running", "createdUnix": 1798761600,
  "startedUnix": 1798761601, "finishedUnix": null, "options": {},
  "progress": {"framesDone": 0, "framesTotal": 0, "fraction": 0.0, "filesDone": 0,
               "filesTotal": 0, "current": null},
  "throttled": false, "recording": false, "estimatedBytes": 0,
  "files": [{"name": "Session_Stage.wav", "track": "in-1", "section": "Session",
             "channels": 2, "bitDepth": 24, "frames": 0, "bytes": 0, "rf64": false,
             "state": "pending"}],
  "skipped": [{"track": "in-3", "reason": "muted"}],
  "clippedSamples": 0, "error": null
}
```

- `state`: `queued`, `running`, `done`, `failed`, `cancelled`. `files[].state`: `pending`,
  `writing`, `done`. `files[].bytes` ist die endgültige Grösse (steht vorab fest).
  `error` bei `failed`: `{code, message}` mit `source_missing` (Take fehlt in der Bibliothek,
  ist nicht fertig oder die Datei fehlt), `io_error` (auch voller Datenträger) und
  `interrupted` (Neustart während des Jobs). Ein fehlgeschlagener oder abgebrochener Job lässt
  **keine** halb geschriebenen Dateien zurück.
- `progress.fraction` = `framesDone` / `framesTotal` (Frames aller Ausgabedateien, nicht
  Kanäle x Frames).

| Methode und Pfad | Wirkung |
|---|---|
| `POST /api/v1/exports` | legt den Job an (oben); 201 |
| `GET /api/v1/exports` | `{exports:[job]}`, älteste zuerst |
| `GET /api/v1/exports/{id}` | der Job (Fortschritt durch Abfragen); 404 |
| `POST /api/v1/exports/{id}/cancel` | bricht einen wartenden oder laufenden Job ab; Antwort: der Job (ein laufender endet beim nächsten Block, `state` wird dann `cancelled`, halb geschriebene Dateien sind gelöscht); 409 `export_finished` bei einem beendeten Job |
| `DELETE /api/v1/exports/{id}` | löscht den Job und seine Dateien (ein laufender wird zuerst abgebrochen); 204 |
| `GET /api/v1/exports/{id}/files/{name}` | eine Ergebnisdatei (`audio/wav` als Anhang); 404, 409 `export_not_done` |
| `GET /api/v1/exports/{id}/download` | alle Ergebnisdateien als ZIP (`application/zip`, ohne Kompression, ZIP64 bei Bedarf), gestreamt; 409 `export_not_done` |

**WebSocket** (12.3): `{"type":"export","event":"state"|"progress","job":{...}}`: `state` bei jedem
Wechsel von `state` (auch Anlegen und Löschen: `event:"state"` mit `state:"deleted"` im Job-Objekt),
`progress` höchstens 4 Mal je Sekunde.

**Ablage und Aufräumen.** Ergebnisse liegen in `EXPORT_DIR/<id>/` (11, Vorschlag), dort auch
`job.json` (Job nach dem Ende; ohne die Datei gilt das Verzeichnis beim Start als unterbrochen und
wird gelöscht; Jobs, die bei einem Neustart `queued` oder `running` waren, sind danach
`failed` mit `interrupted`). Beendete Jobs (`done`, `failed`, `cancelled`) löscht das Backend
**24 Stunden nach dem Ende** samt Dateien (Vorschlag, `TODO_` Bestätigung); sofortiges Löschen per `DELETE`.
Der Export schreibt nie nach `LIBRARY_DIR/<take>` und nie in `STATE_DIR`.

**Drosselung und Vorrang der Aufnahme (9.2, Vorschlag, Werte `TODO_`).**

- Der Arbeits-Thread läuft mit niedrigster Priorität (Linux: `nice` 19 und E/A-Klasse "idle", falls das
  System es erlaubt; sonst nur `nice`), nie im Audio-Thread und nie im Schreib-Thread der Aufnahme.
- Der Speicherbedarf ist unabhängig von der Dateigrösse: der Renderer arbeitet in Blöcken von 16384 Frames
  (je Kanal) und hält keine ganze Datei im Speicher.
- **Während einer Aufnahme** (`recording` im Job true): Ausgaberate höchstens **16 MiB/s**, und der
  Job **pausiert** (`throttled` true), solange der Füllstand des Schreibpuffers (8.3) **0,5** erreicht
  oder überschreitet, bis er unter **0,25** fällt. Ausserhalb der Aufnahme keine Ratenbegrenzung.
- Während der Aufnahme ist der **laufende Take** exportierbar, soweit er schon gespeichert ist:
  der Renderer bildet die virtuellen Clips von 12.7 (Dauer = bis zum Start des Jobs geschriebene Frames,
  höchstens das, was die Dateien nach dem letzten Schreiben des Kopfs enthalten) und liest
  die Dateien des Takes direkt aus dem Verzeichnis. Die Spur muss im Projekt existieren; Mute, Solo und
  Hüllkurven gelten wie sonst.

## 10. Betriebsarten

- **Edit-Modus**: volle Bearbeitung. Standard (Vorschlag).
- **Show-Modus**: Bedienung eingeschränkt auf Aufnahme/Wiedergabe, Bearbeitung gesperrt;
  versehentliche Änderungen MÜSSEN verhindert werden. Details TODO_. Bereits festgelegt:
  - Ringaufnahme ist gesperrt (3.1).
  - Marker löschen ist gesperrt, Marker setzen bleibt erlaubt (5).
  - Das Format einer Spur ist nur im Edit-Modus änderbar (6.4), ebenso das Format per CSV.
  - Die Verbindung eines Eingangs-Slots ist gesperrt (3.6).
  - Bearbeiten während der Aufnahme ist im Show-Modus gesperrt (6.5).
  - Export ist nur im Edit-Modus möglich (9.2).
  - Schnitt (Clips, Gruppen, Spuren, Undo, Import) ist gesperrt, Marker setzen und umbenennen, Mute, Solo
    und Aufklappen nicht (12.7, Vorschlag).
  - Lernen und Zuordnen von Funktionen nur im Edit-Modus (6.7).
  - Durchschleifen (3.4), Marker setzen, Scharfschalten und Mithören bleiben bedienbar.
- Der aktuelle Modus MUSS als Metrik `mxl_recorder_mode` sichtbar sein. Umschalten: `PUT /api/v1/mode` (12.2,
  Vorschlag). Im Backend (Milestone 3) sperrt der Show-Modus die Verbindungsänderung und das
  Entfernen eines Eingangs (3.6); die übrigen Sperren dieser Liste gehören zu Milestone 13.

## 11. Konfiguration

Alle Einstellungen kommen aus Umgebungsvariablen, optional aus einer JSON-Datei.
Rangfolge: Umgebung > Datei > Standardwert. Leere Umgebungswerte gelten als nicht gesetzt.
Unbekannte Schlüssel in der Datei werden abgelehnt.

| Einstellung | Standard |
|---|---|
| STATE_DIR | /config (MUSS beschreibbar sein, sonst Exit 78; enthält `inputs.json`, `connections.json`, `ring.json`, `node-id`) |
| LIBRARY_DIR | /data/library |
| EXPORT_DIR | `<LIBRARY_DIR>/.export` (Vorschlag, Milestone 11, 9.4): Ergebnisse der Export-Jobs, je Job ein Verzeichnis `<id>/`. Wird bei Bedarf angelegt; ein Punkt-Verzeichnis, damit die Bibliothek es nicht als Take liest. Nicht beschreibbar: der Job scheitert mit `io_error`, der Dienst startet trotzdem |
| WEB_PORT | 8210 (Entscheidung von Jan, 31.12.2026; gegen die Port-Übersicht des Stacks prüfen) |
| NMOS_PORT | 3362 (Entscheidung von Jan, 31.12.2026). Ein NMOS-WebSocket auf `NMOS_PORT`+1 = 3363 war vorgesehen; `mxl-nmos` v0.1.2 bietet keinen, Stand Milestone 2 ist er nicht umgesetzt (`TODO_`: nötig?) |
| MEDIAMTX_RTSP_PORT, MEDIAMTX_WHEP_PORT, MEDIAMTX_ICE_UDP_PORT | 8974, 8619, 8219 (nur eingebauter MediaMTX; Entscheidung von Jan, 31.12.2026) |
| PREVIEW_PATH_PREFIX | stack/audio-recorder (Entscheidung von Jan, 31.12.2026) |
| PREVIEW_PUBLISH_URL | nicht gesetzt (Vorschlag, Milestone 10): RTSP-Ziel des **geteilten** MediaMTX, `rtsp://<Adresse>:<Port>` ohne Pfad und ohne Zugangsdaten (ein `@` ist Exit 78). Nicht gesetzt: eingebauter MediaMTX (8.1.2) |
| PREVIEW_WHEP_URL | nicht gesetzt (Vorschlag, Milestone 10): WHEP-Basis des MediaMTX, `http://` oder `https://`, für den Proxy `POST /api/v1/whep/<Pfad>`. Nicht gesetzt: beim eingebauten MediaMTX `http://127.0.0.1:<MEDIAMTX_WHEP_PORT>`, beim geteilten keine (WHEP 503) |
| MEDIAMTX_API_URL | nicht gesetzt (Vorschlag): API des MediaMTX (`http://` oder `https://`); Milestone 10 liest und prüft sie nur |
| MEDIAMTX_BIN | `mediamtx` (Vorschlag, Milestone 10): Programm des eingebauten MediaMTX, gesucht im `PATH` oder als Pfad |
| NMOS_SEED, NMOS_LABEL | nicht gesetzt |
| NMOS_TAGS | {} (JSON-Objekt: String auf Array von Strings) |
| NMOS_HOST_ADDRESS | nicht gesetzt (Standard: erste IPv4 ausser Loopback; nur IPv4-Literal, nicht `0.0.0.0`, nicht Loopback, sonst Exit 78) |
| NMOS_REGISTRY_ADDRESS / _PORT | nicht gesetzt |
| NMOS_QUERY_ADDRESS / _PORT | nicht gesetzt (mit Registry: Adresse der Registry, Port der Registry + 1) |
| NMOS_DNS_SD | false (`true` ist in diesem Build ein Fehler, Exit 78, solange `mxl-nmos` ohne Feature `dns-sd` gebaut ist) |
| MXL_LIB_PATH | nicht gesetzt (Vorschlag, Milestone 3): Verzeichnis mit `libmxl.so.1`; ohne Wert sucht der Linker (`LD_LIBRARY_PATH`); der Wert `off` lädt libmxl nicht (nur Entwicklung und Tests ohne libmxl, die Engine meldet "nicht verfügbar") |
| MXL_DOMAIN_SCAN_PATH | /Volumes/mxl |
| MXL_OUTPUT_DOMAIN_DIR, MXL_OUTPUT_DOMAIN_ID | nicht gesetzt. Ohne `MXL_OUTPUT_DOMAIN_DIR` kein Durchschleifen (3.4); `_ID` KANN die Domain-Id vorgeben (Vorschlag, sonst die der vorhandenen `domain_def.json`, sonst eine neue) |
| MXL_HISTORY_DURATION_NS | 200000000 |
| MXL_CLEANUP_ON_EXIT | false |
| SHUTDOWN_TIMEOUT_S | 10 (mindestens 1) |
| RECORDER_RT_PRIORITY | off (max. 49) |
| API_TOKEN | nicht gesetzt (API offen, Warnung beim Start). Gesetzt: MUSS 16 bis 128 Zeichen aus `A-Z a-z 0-9 - . _ ~` sein, sonst Exit 78 (Meldung nennt Schlüssel und Grund, nie den Wert; 14.1). DARF NIE geloggt werden |
| WIDGET_FRAME_ANCESTORS | 'self' |
| WEB_ROOT | nicht gesetzt (Vorschlag, 12.6): Verzeichnis der gebauten Web-Oberfläche (`index.html` und Dateien); im Container-Image `/app/web`. Leer oder nicht gesetzt: keine Auslieferung der Oberfläche. Ein Verzeichnis ohne `index.html` (oder das nicht existiert) ist kein Fehler (Warnung beim Start) |

Die WebRTC-Einstellungen sind Vorschlag (8.1); die Standardwerte der drei URLs sind bewusst
leer (Beispielwerte des Stacks: TODO_).

Die Ringaufnahme-Einstellung liegt in `STATE_DIR/ring.json` (3.1, 12.5). Einstellungen für Take-Automatik, Tastaturkürzel, Zeilenhöhe, Lern-Zuordnungen,
Sprache, Farbschema, Breite von Spurliste und Seitenpanel, Anzeige-Verzögerung sind
Bedienoberflächen-Einstellungen (Abschnitte 5, 6.3, 6.7, 8.1.1, 8.2, 13.1). Ob und wo sie persistiert
werden (Projekt, `STATE_DIR`, Browser): TODO_.

Ungültiger Wert: Prozess MUSS mit Exit-Code 78 und klarer Meldung (Schlüssel + Grund) enden.
Port-Bind-Fehler: Exit-Code 75. SIGTERM: geordnetes Beenden innerhalb `SHUTDOWN_TIMEOUT_S`,
Exit-Code 143.

## 12. HTTP-Schnittstelle

### 12.1 Probes und Metriken

- `/livez`: 200, solange der Prozess läuft.
- `/readyz`: 503 bis bereit, danach 200. Die Antwort nennt bei 503 den Grund im Text. Bereit
  heisst (Milestone 3):
  1. mit konfigurierter Registry: die Registry hat den Node angenommen (bleibt danach bereit,
     auch wenn die Registry ausfällt); ohne Registry gilt die Bedingung als erfüllt;
  2. `STATE_DIR` und `LIBRARY_DIR` sind beschreibbar (Probedatei, Prüfung beim Start und danach
     etwa alle 5 s; `LIBRARY_DIR` wird bei Bedarf angelegt);
  3. libmxl ist geladen (11, `MXL_LIB_PATH`). Bei `MXL_LIB_PATH=off` entfällt diese Bedingung
     (Entwicklung und Tests); die Engine ist dann "nicht verfügbar" (12.2).

  Der Dienst startet auch ohne libmxl (Exit 78 gibt es dafür nicht): `/livez` bleibt 200,
  `/readyz` bleibt 503 mit dem Ladefehler, Eingänge lassen sich anlegen und benennen, aber
  keine Verbindung und keine Aufnahme kommen zustande.
- `/metrics`: Prometheus-Text, Präfix `mxl_recorder_`; mindestens `mxl_recorder_build_info` und
  `mxl_recorder_mode`. **Vorschlag (Namen noch nicht bestätigt, Milestone 3)**:

  | Metrik | Typ | Bedeutung |
  |---|---|---|
  | `mxl_recorder_realtime` | gauge | 1, wenn `RECORDER_RT_PRIORITY` gesetzt und für alle Lese-Threads wirksam ist (V12), sonst 0 |
  | `mxl_recorder_engine_available` | gauge | 1, wenn libmxl geladen ist |
  | `mxl_recorder_nmos_registered` | gauge | 1, wenn die Registry den Node gerade hält (`is_registered`) |
  | `mxl_recorder_recording` | gauge | 1, solange ein Take läuft |
  | `mxl_recorder_takes_total` | counter | seit Prozessstart abgeschlossene Takes |
  | `mxl_recorder_inputs` | gauge | Zahl der Eingangs-Slots |
  | `mxl_recorder_inputs_armed` | gauge | Zahl der scharfen Eingänge |
  | `mxl_recorder_connected_channels` | gauge | Summe der Kanäle aller verbundenen Slots (höchstens 64) |
  | `mxl_recorder_write_buffer_fill` | gauge | Füllstand des vollsten Ringpuffers, 0 bis 1 (8.3) |
  | `mxl_recorder_free_bytes` | gauge | freier Platz auf dem Volume von `LIBRARY_DIR` (fehlt, wenn unbekannt) |
  | `mxl_recorder_gap_events_total{input}` | counter | Lücken der Quelle pro Eingang (3.6) |
  | `mxl_recorder_gap_frames_total{input}` | counter | Frames in diesen Lücken (Stille) |
  | `mxl_recorder_overrun_frames_total{input}` | counter | Frames, die der Schreib-Thread zu spät abholte (Annahme A8) |
  | `mxl_recorder_errors_total{input,cause}` | counter | Fehler pro Ursache, `cause` = `read` oder `write` |
  | `mxl_recorder_websocket_clients` | gauge | verbundene WebSocket-Clients |
  | `mxl_recorder_ring_enabled` | gauge | 1, wenn die Ringaufnahme eingeschaltet ist (3.1) |
  | `mxl_recorder_ring_active` | gauge | 1, solange ein Ring-Take läuft |
  | `mxl_recorder_ring_window_seconds` | gauge | Dauer des Fensters (alle Ring-Takes) |
  | `mxl_recorder_ring_window_bytes` | gauge | Bytes der Dateien des Fensters |
  | `mxl_recorder_ring_segments` | gauge | Segmente im Fenster |
  | `mxl_recorder_ring_pruned_segments_total` | counter | gelöschte Segmente seit Prozessstart |
  | `mxl_recorder_ring_limit_exceeded` | gauge | 1, wenn das Fenster über dem Limit liegt und nichts Löschbares bleibt |
  | `mxl_recorder_thru_active{input}` | gauge | 1, solange der Durchschleif-Ausgang geschrieben wird (3.4) |
  | `mxl_recorder_thru_frames_total{input}` | counter | Frames im Durchschleif-Ausgang |
  | `mxl_recorder_thru_errors_total{input}` | counter | Fehler des Durchschleif-Ausgangs |
| `mxl_recorder_monitor_sessions` | gauge | laufende Hörsitzungen (Mithören, 8.1.2) |
| `mxl_recorder_monitor_dropped_frames_total` | counter | 10-ms-Blöcke, die der Hörzweig übersprungen hat, weil er zurückfiel (8.1.2) |
| `mxl_recorder_mediamtx_running` | gauge | 1, solange der eingebaute MediaMTX läuft (nur mit eingebautem MediaMTX) |
| `mxl_recorder_mediamtx_restarts_total` | counter | Neustarts des eingebauten MediaMTX (nur mit eingebautem MediaMTX) |

  Die Zähler pro Eingang beginnen bei 0, wenn der Eingang neu verbunden wird (sie gehören zur
  Engine-Verbindung); Prometheus behandelt das als Zähler-Reset. Weitere Namen (Ringaufnahme,
  CPU/RAM, 3.1, 8.3): `TODO_`.

### 12.2 REST-API (Entwurf, Milestone 3)

Allgemein:

- Präfix `/api/v1`. Anfragen und Antworten sind JSON (UTF-8). Feldnamen in camelCase, wie im
  Prototyp `web/` (`armed`, `nameUser`, Format-Kennungen `mono`, `stereo`, `3.0`, `4.0`,
  `5.1`, `7.1`, `5.1.4`, `7.1.4`, `n<N>`; `amb1` wird nie automatisch vergeben, 3.6).
- Die **Spur der Oberfläche ist der Eingangs-Slot**: `id` = Slot-Schlüssel `in-<n>` (3.6).
  Gruppen, Clips, Marker und Edit-Liste: 12.7. Export-Jobs: 9.4 (`/exports`).
- Fehler: `{"error":{"code":"<kennung>","message":"<Text, englisch>"}}`. Statuscodes: 400
  `invalid_request`, 404 `not_found`, 409 Sperre oder Zustandskonflikt (`show_mode`, `armed`,
  `recording`, `already_recording`, `not_recording`, `nothing_armed`, `take_exists`,
  `take_running`), 503 `engine_unavailable` (libmxl nicht geladen) oder `shutting_down`, 500
  `internal`. Das Wort hinter `message` ist nicht stabil; maschinenlesbar ist `code`.
- **Authentisierung (Vorschlag, 14.1):** Ist `API_TOKEN` gesetzt, verlangt jede Anfrage an
  `/api/v1/...` (auch unbekannte Pfade und der WebSocket) ein gültiges Token, sonst 401 mit
  `{"error":{"code":"unauthorized","message":"..."}}` und `WWW-Authenticate: Bearer`. Ist
  `API_TOKEN` nicht gesetzt, ist die API offen.
- Anfragen, die den Zustand ändern, antworten 503 `shutting_down`, sobald das Beenden läuft.

| Methode und Pfad | Wirkung |
|---|---|
| `GET /api/v1/version` | `{name, version, apiVersion}` (`apiVersion` 1) |
| `GET /api/v1/health` | Bereitschaft im Detail (wie `/readyz`): `{ready, reasons[], nmos{required, registered}, stateDir{writable}, libraryDir{writable}, libmxl{required, loaded, error}}` |
| `GET /api/v1/state` | vollständiger Zustand (unten) |
| `GET /api/v1/inputs` | `{inputs:[input]}` |
| `POST /api/v1/inputs` | legt einen Eingang an (Receiver wird registriert, 3.6); Antwort 201 mit dem `input`. Kein Body nötig |
| `GET /api/v1/inputs/{id}` | ein `input`, 404 bei unbekannter Kennung |
| `PATCH /api/v1/inputs/{id}` | Body `{name?, armed?, thru?}`. `thru` schaltet das Durchschleifen (3.4; Standard true; auch im Show-Modus und während der Aufnahme erlaubt; Vorschlag). `name` als Text setzt den Namen und `nameUser` auf true; `name: null` gibt den Namen frei (`nameUser` false, die nächste Verbindung übernimmt wieder den Sendernamen); Text: 1 bis 128 Zeichen nach Trimmen, keine Steuerzeichen (Vorschlag). `armed` schaltet scharf oder unscharf (auch ohne Verbindung und während der Aufnahme, 6.5). Antwort: das `input` |
| `DELETE /api/v1/inputs/{id}` | entfernt Eingang und Receiver (3.6); 204. 409 bei Sperre (Show-Modus, scharf, Aufnahme) |
| `POST /api/v1/inputs/arm` | "Alle scharf" / "Alle entschärfen": Body `{armed: true\|false}`; Antwort `{changed, unconnected}` (Zahl geänderter Eingänge, Zahl der scharfen Eingänge ohne Verbindung, 3.6). Die Aufnahme wird nie blockiert; während einer Aufnahme 409 `recording` (6.5) |
| `GET /api/v1/mode` | `{mode:"edit"\|"show"}` |
| `PUT /api/v1/mode` | Body `{mode}`; setzt den Modus (10). Der Modus ist nicht persistent und startet als `edit` (Vorschlag, `TODO_` bestätigen) |
| `GET /api/v1/transport` | `{recording: null \| {takeId, name, startIndex}}` |
| `POST /api/v1/transport/record` | startet einen Take; Body optional `{name?, id?}`. Ohne `id` wird eine UUID (32 Hex-Zeichen) vergeben, ohne `name` `Take <erste 8 Zeichen der id>` (Vorschlag; die Oberfläche füllt den Namen vor, 5). Antwort 201 `{recording}`. 409 `nothing_armed` ohne scharfen, verbundenen Eingang (ein scharfer Eingang ohne Verbindung genügt nicht), 409 `already_recording`, 409 `take_exists`, 400 bei ungültiger `id` (erlaubt `A-Za-z0-9_-`, 1 bis 64), 503 `engine_unavailable` |
| `POST /api/v1/transport/stop` | stoppt den Take (Dateien werden abgeschlossen); Antwort `{take}` (wie in `GET /takes/{id}`). 409 `not_recording`. Den Schutz vor Doppeltipp innerhalb der ersten Sekunde (3.2) leistet die Oberfläche, nicht die API |
| `GET /api/v1/takes` | `{takes:[take]}`, aus `LIBRARY_DIR/<id>/take.json`, älteste zuerst (nach `createdUnix`, dann `id`); unlesbare Verzeichnisse werden übersprungen |
| `GET /api/v1/takes/{id}` | ein `take`, 404 |
| `PATCH /api/v1/takes/{id}` | Body `{good}`: setzt den Status "gut" des Takes (5.1, Take-Ebene; Vorschlag, schützt Ring-Segmente, 3.1); Antwort: das `take`. 404, 409 `take_running` |
| `GET /api/v1/ring` | `{config, status}` der Ringaufnahme (3.1, Vorschlag), siehe unten |
| `PUT /api/v1/ring` | Body mit beliebigen der Felder `{on, by, minutes, gb, protect}`; fehlende Felder bleiben. 400 bei ungültigem Wert (`minutes` 1 bis 525600, `gb` 1 bis 1000000, `by` = `time` oder `size`, unbekannte Felder), 409 `recording` während eines Takes, 409 `show_mode` im Show-Modus. Antwort wie `GET`. Die Einstellung wird in `STATE_DIR/ring.json` gespeichert |
| `DELETE /api/v1/takes/{id}` | löscht den Take endgültig (5.2; Bestätigung ist Sache der Oberfläche); 204. 409 `take_running` für den laufenden Take. Nur Verzeichnisse mit `take.json` werden gelöscht |
| `GET /api/v1/monitor` | Mithören, Stand (8.1.2): `{available, mediamtx{builtin, running, restarts, lastExit}, whep, maxSessions, sessions:[{session, state}]}`. `available` ist true, wenn ein Hörstrom veröffentlicht werden kann (eingebaut: Kindprozess läuft; geteilt: `PREVIEW_PUBLISH_URL` gesetzt); `whep` ist true, wenn eine WHEP-Adresse bekannt ist |
| `PUT /api/v1/monitor/{session}` | startet oder ändert das Mithören der Sitzung; Body `{select:[{input, channel?}]}` (8.1.2). Eine leere Liste beendet die Sitzung (Antwort `{session, state:"stopped"}`). Antwort: `{session, path, whepUrl, state, error, keepaliveSeconds, selection[], downmix}` mit `selection[]` = `{input, channel, connected, channels, format, mode}` (`mode`: `mono`, `stereo`, `downmix` oder `channel`) und `downmix` = true, wenn ein Eintrag heruntergemischt wird. 400 `invalid_request` (Sitzungskennung, Body, `channel` ausserhalb des Blocks) und 400 `unsupported_format`, 404 `not_found` (unbekannter Eingang), 409 `monitor_limit`, 503 `shutting_down` |
| `GET /api/v1/monitor/{session}` | wie die Antwort des `PUT`, 404 ohne laufende Sitzung. `state`: `connecting` (noch nicht veröffentlicht), `playing`, `stopped` |
| `POST /api/v1/monitor/{session}/keepalive` | hält die Sitzung am Leben; 204, 404 ohne Sitzung |
| `DELETE /api/v1/monitor/{session}` | beendet die Sitzung; 204, 404 ohne Sitzung |
| `POST /api/v1/whep/{pfad}` | WHEP-Angebot (`application/sdp`) an MediaMTX (8.1.2). 400 bei unsauberem Pfad oder über 64 KiB, 404 (Strom fehlt oder Pfad ausserhalb des Präfixes), 503 ohne MediaMTX |
| `GET /api/v1/downmix` | das gespeicherte Preset (Standard: BS.775) im Format von 8.1 |
| `PUT /api/v1/downmix` | setzt das Preset (Format von 8.1; 400 bei Fehlern); Antwort: das gespeicherte Preset |
| `DELETE /api/v1/downmix` | zurück auf BS.775; Antwort: das Preset |
| `GET /api/v1/downmix/reference` | die Referenz BS.775 im Format des Presets |
| `GET /api/v1/ws` | WebSocket (12.3) |

**`input`**:

```json
{
  "id": "in-1", "number": 1,
  "nmosId": "<UUID des Receivers>", "label": "aRec Eingang 1",
  "name": "Stage Mics", "nameUser": false,
  "format": "stereo", "channels": 2,
  "armed": false, "armedUnconnected": false,
  "thru": true,
  "thruLive": {"active": false, "domainId": null, "flowId": null, "frames": 0, "errors": 0, "lastError": null},
  "connection": {"state": "connected", "domainId": "<UUID>", "flowId": "<UUID>", "senderId": "<UUID>"},
  "level": {"peakDb": -12.3, "rmsDb": -20.1},
  "live": {"gapEvents": 0, "gapFrames": 0, "overrunFrames": 0, "readErrors": 0,
           "writeErrors": 0, "recordedFrames": 0, "bufferFill": 0.0, "lastError": null}
}
```

- `name`: Text oder `null` (noch kein Name: die Oberfläche zeigt `label`). `format` und `channels`:
  aus der Verbindung (3.6 Tabelle); `null` und 0 ohne Verbindung.
- `connection.state` (Vorschlag, Name `TODO_` in 3.6 bestätigen): `disconnected` (IS-05 nicht
  aktiv), `pending` (aktiviert, der Flow existiert noch nicht), `connected` (Flow offen, die
  Engine liest Blöcke) und `no_signal` (Flow offen, der letzte Block war nicht lesbar; die
  Pegelschwelle aus 3.6 ist weiter `TODO_`). Die Ids fehlen bei `disconnected`.
  Vorschlag für die Farben der Oberfläche: grau = `disconnected`, grün = `connected`, orange =
  `pending` oder `no_signal`, rot = `armedUnconnected` oder `live.lastError` gesetzt.
- `armedUnconnected`: scharf ohne Verbindung (3.6: deutlich markieren).
- `thru`: Schalter Durchschleifen (3.4). `thruLive` (`null` ohne Verbindung, Vorschlag): `active` =
  der Ausgangs-Flow wird gerade geschrieben (scharf, `thru`, Flow offen); `domainId`/`flowId` =
  der Ausgangs-Flow, sobald er offen ist; `frames`, `errors`, `lastError` (zum Beispiel "no
  output domain is configured").
- `level`: Spitze und RMS in dBFS (höchster Kanal, letzter Messschritt, Untergrenze -120), `null`
  ohne Verbindung. `live`: Zähler der Engine, `null` ohne Verbindung.

**`state`**: `{version, mode, engine{available, error, realtime}, recording, inputs[], status{connectedChannels,
armedUnconnected, writeBufferFill, freeBytes}, ring}`; `freeBytes` ist `null`, wenn unbekannt.

**`take`**: `{id, name, createdUnix, complete, startIndex, sampleRate, fileFormat, durationFrames,
files[{slot, channel, part, file, startIndex, frames}], ring, good, recovered}`. `ring`: Ring-Take (3.1); `good`: Status gut (Standard false); `recovered`: nach einem Absturz abgeschlossen (nur Ring-Takes). Bei einem Ring-Take listet `files` nur die noch vorhandenen Segmente, `durationFrames` ist die Dauer des Rests. `complete` ist false, solange der Take
läuft oder abgestürzt ist (dann sind `files` leer und `durationFrames` null, `TODO_`: Dauer aus den
Dateien lesen). `durationFrames` ist der grösste Wert über alle Slot-Kanäle (Summe über die Teile).

**`ring`** (Vorschlag, 3.1): `{config{on, by, minutes, gb, protect}, status{active, takeId, segmentFrames,
segments, windowFrames, windowBytes, prunedSegments, prunedTakes, limitExceeded, limitFrames, limitBytes,
rateBytesPerSecond, recordableFrames, freeBytes}}`. `limitFrames` und `limitBytes` nennen das Limit in beiden
Einheiten; die nicht eingestellte wird aus der Datenrate der scharfen, verbundenen Kanäle berechnet
(`rateBytesPerSecond` = Kanäle x 48000 x 4; `null`, wenn keine Kanäle scharf sind). `recordableFrames` =
freier Speicher geteilt durch die Datenrate (so lange hätte die Aufnahme ohne Ring noch Platz).

### 12.3 WebSocket `/api/v1/ws` (Entwurf, Milestone 3)

- Server zu Client, je Nachricht ein JSON-Objekt mit `type`. Clients senden nichts (Eingaben
  werden ignoriert); die Steuerung läuft über die REST-API.
- **Die erste Nachricht ist der vollständige Zustand**: `{"type":"state","state":{...}}` (wie
  `GET /api/v1/state`). Danach nur Änderungen:

  | `type` | Inhalt |
  |---|---|
  | `input` | `{event, id, input}`: `event` = `created`, `removed`, `connected`, `pending`, `disconnected`, `renamed`, `armed`, `thru`, `state` (Wechsel von `connected` und `no_signal`); `input` ist das ganze Objekt (bei `removed` `null`) |
  | `recording` | `{recording, take}`: Start (`take` null) und Stop (`recording` null, `take` = abgeschlossener Take) |
  | `mode` | `{mode}` |
  | `meters` | `{inputs:{"in-1":{peakDb:[..], rmsDb:[..]}}}` je verbundenem Eingang, ein Wert pro Kanal in dBFS (Untergrenze -120), etwa **20 Hz**; keine Nachricht, solange nichts verbunden ist. `peakDb` ist die Spitze seit der vorigen Nachricht, `rmsDb` der RMS der letzten 100 ms (Engine) |
  | `status` | etwa 1 Hz: `{status{connectedChannels, armedUnconnected, writeBufferFill, freeBytes}, inputs:{"in-1":{live{...}, thruLive{...}}}, ring{...}}` (Lücken-Zähler, Schreibpuffer, freier Speicher, Durchschleif-Ausgang, Status der Ringaufnahme wie `ring.status`) |
  | `ring` | `{event, ring}`: `event` = `config` (Einstellung geändert) oder `segment` (neues Segment, Segment gelöscht); `ring` wie in `GET /api/v1/ring` (Vorschlag, 3.1) |
  | `export` | `{event, job}`: `event` = `state` oder `progress` (höchstens 4 Mal je Sekunde); `job` wie in 9.4 (Vorschlag) |

- Die Pegel von 8.1 (10 Hz) gelten für das Mithören; für die Meter der Oberfläche gilt hier 20 Hz
  (Auftrag Milestone 3, `TODO_` bestätigen).
- **Authentisierung** (14.1): Ist `API_TOKEN` gesetzt, prüft der Server das Token vor dem
  Upgrade; ohne gültiges Token antwortet er 401 (kein WebSocket). Ein Browser kann beim
  `WebSocket`-Konstruktor keine Header setzen; darum gilt zusätzlich die Variante
  `Sec-WebSocket-Protocol` (14.1). Der Server wählt als Unterprotokoll immer `arec.v1`,
  das Token wird nie zurückgegeben.
- **Die Engine wartet nie auf Clients.** Ein Abtast-Thread liest Pegel und Status und legt sie in
  einen beschränkten Broadcast-Puffer (256 Nachrichten). Ein Client, der zurückfällt (Puffer
  überlaufen) oder dessen Schreiben länger als 5 s dauert, wird getrennt; er holt sich beim
  erneuten Verbinden den vollständigen Zustand.

### 12.4 Offen und Vorschlag

- Authentisierung über `API_TOKEN`: Vorschlag in 14.1. Offen bleiben CORS (nicht nötig, solange die
  Oberfläche vom selben Port kommt, 12.6), Begrenzung der Clients, Ratenbegrenzung
  fehlgeschlagener Versuche, mehrere Tokens und Rollen.
- Gruppen, Clips, Marker und Edit-Liste: 12.7. Export: 9.3 und 9.4 (Entwurf, Milestone 11, Backend).
  Formatwahl für nicht verbundene Slots und Timecode: spätere Milestones. Das Mithören (`/monitor`, `/downmix`, WHEP) ist in Milestone 10
  im Backend umgesetzt (8.1.2).
- Einbettung als Widget nur gemäss `WIDGET_FRAME_ANCESTORS`.

### 12.5 Persistenz (Milestone 3)

- `STATE_DIR/inputs.json`: Slots mit Nummer, Name, `nameUser` und **`armed`** (neu, Vorgabe
  false; ältere Dateien ohne das Feld bleiben lesbar). Der Schlüsselzähler wächst nur.
- `STATE_DIR/inputs.json` enthält je Slot zusätzlich **`thru`** (Durchschleifen, 3.4; Vorgabe
  true; ältere Dateien ohne das Feld gelten als an).
- `STATE_DIR/connections.json` enthält nur die Receiver (3.6); die Sender des Durchschleifens (3.4) stehen
  dort nicht.
- `STATE_DIR/ring.json`: `{version:1, on, by, minutes, gb, protect}` (3.1, Vorschlag), atomar
  geschrieben; fehlt die Datei, gelten die Vorgaben, ist sie ungültig, wird sie beim Start
  gemeldet und es gelten die Vorgaben (die Datei wird erst bei der nächsten Änderung ersetzt).
- `LIBRARY_DIR/<id>/take.json` eines Ring-Takes trägt zusätzlich `ring: true`, `segment_frames`,
  `good`; nach einer Wiederherstellung `recovered: true` (3.1).
- `STATE_DIR/connections.json`: die aktiven IS-05-Verbindungen. Nach dem Neustart stellt der
  Dienst zuerst den Scharf-Zustand her und dann über `restore` (ohne Sperrprüfung, 3.6) die
  Verbindungen.
- `STATE_DIR/project.json`: das Projekt (Schnittzustand, 12.7); `STATE_DIR/peaks/`: Zwischenspeicher der
  Wellenformen (12.7, jederzeit löschbar).
- `STATE_DIR/downmix.json`: das Downmix-Preset (8.1.2); fehlt die Datei oder ist sie nicht
  lesbar, gilt BS.775. `STATE_DIR/mediamtx.yml`: die erzeugte Konfiguration des eingebauten
  MediaMTX (wird bei jedem Start neu geschrieben).
- Modus, Aufnahme, Meter und Hörsitzungen sind nicht persistent. Ein laufender Take wird beim Beenden
  abgeschlossen (V8) und nach dem Neustart nicht fortgesetzt.

### 12.6 Auslieferung der Web-Oberfläche (Vorschlag)

Die Web-Oberfläche (13) wird vom **selben Port** ausgeliefert wie die API (`WEB_PORT`), damit
Oberfläche und API denselben Ursprung haben (kein CORS).

- Einstellung `WEB_ROOT` (11, **Vorschlag**): Verzeichnis mit dem Ergebnis von `npm run build`
  in `web/` (`dist/`, eine einzelne `index.html` mit eingebettetem Code). Im Container-Image
  ist es `/app/web`. Nicht gesetzt oder leer: die Oberfläche wird nicht ausgeliefert; der
  Dienst startet trotzdem, `/livez`, `/readyz`, `/metrics` und die API sind unberührt.
  Fehlt das Verzeichnis oder darin `index.html`, ist das kein Fehler (keine Bedingung für
  `/readyz`, Exit 78 gibt es dafür nicht); der Dienst warnt beim Start und verhält sich wie
  ohne `WEB_ROOT`.
- **Vorrang**: `/livez`, `/readyz`, `/metrics` und `/api/v1/...` gelten vor allem anderen.
  Unbekannte Pfade unter `/api` (also auch `/api` selbst und `/api/v2/...`) antworten mit
  **404** und dem JSON-Fehlerobjekt von 12.2, nie mit `index.html`.
- `GET /` liefert `index.html`. Andere `GET`- und `HEAD`-Pfade liefern die gleichnamige Datei
  unter `WEB_ROOT`. Gibt es sie nicht: hat das letzte Segment eine Dateiendung, **404**;
  sonst liefert der Dienst `index.html` (Fallback, Status 200; die Oberfläche ist eine einzelne
  Seite).
  Andere Methoden: 405.
- **Pfadsicherheit**: Der Pfad wird prozent-dekodiert und in Segmente zerlegt; Segmente `..`,
  versteckte Segmente (Anfang `.`), Rückwärtsschrägstriche, NUL und absolute Pfade werden
  abgewiesen (404); symbolische Links, die aus `WEB_ROOT` herausführen, werden nicht
  verfolgt (die aufgelöste Datei MUSS unter dem aufgelösten `WEB_ROOT` liegen).
- `Content-Type` nach Dateiendung (mindestens html, js, css, json, svg, png, ico, woff2, txt,
  map; sonst `application/octet-stream`). `index.html`: `Cache-Control: no-cache`. Andere
  Dateien: `Cache-Control: public, max-age=3600` (Vorschlag; gehashte Dateinamen gibt die
  einzelne `index.html` derzeit nicht her).

### 12.7 Projekt-API (Entwurf, Schnittmodell im Backend)

Das **Projekt** ist der nicht-destruktive Schnittzustand (6): Gruppen, Spuren, Clips, Marker,
Bereichs-Hüllkurven und die Take-Eigenschaften (gut/schlecht, Name, Notiz, Farbe). Es gibt
genau ein Projekt. Die Audiodaten der Takes (`LIBRARY_DIR`) werden nie verändert (6). Alles
hier ist ein **Vorschlag**, solange Jan es nicht bestätigt; nur Backend, die Oberfläche
(`web/`) wird später angebunden.

**Speicherformat und Begriffe.** Das Projekt ist ein JSON-Objekt
`{format:"arec-project", version:1, nextId, groups[], tracks[], takes[], clips[], markers[], envs[]}`
(camelCase). Die Feldnamen folgen `web/src/project.ts` und `web/src/types.ts`; Abweichungen
(der Prototyp-Export ist damit **nicht** unverändert importierbar, die Umrechnung ist Sache
der Oberfläche):

- **Zeit in Frames** (ganze Zahlen, Samples bei 48 kHz), nicht Sekunden: `start`, `dur`,
  `srcOffset`, `refAlign`, `chOffset[]`, `fadeIn`, `fadeOut`, Marker-`t`, Bereichsgrenzen `a`, `b`.
  `start`, `t`, `a`, `b` sind **absolute Positionen auf dem Takt** (2: Sample-Index auf der
  Plattform-Uhr); `srcOffset` ist relativ zum Take-Start (`startIndex` des Takes). Ob die
  Oberfläche die Zeit relativ zu einem Projektanfang zeigt: `TODO_`.
- `tracks[]`: die Spur ist der Eingangs-Slot, `id` = `in-<n>` (12.2). Das Projekt hält je Spur
  `{id, name, format, nmosId, groupId, color?, mute, solo, expanded, folded, height?}`; `name`
  und `format` sind ein Abbild des Eingangs (das Backend führt sie nach; `format` bleibt
  bei getrennter Verbindung der letzte Wert). Es gibt keine Felder `armed`, `thru`, `monitor`,
  `kind`, `input`, `conn`, `be` (das ist der Eingang, 12.2). Spuren entstehen und
  verschwinden mit den Eingängen (eine Spur mit Clips bleibt beim Entfernen des Eingangs erhalten).
- `groups[]`: `{id, name, color, collapsed}`. Neue Spuren kommen in die erste Gruppe; gibt
  es keine, legt das Backend die Gruppe `Gruppe 1` an.
- `takes[]`: nur die **Überlagerung** der Bibliothek: `{id, name?, note, bad, color?}`
  (`name` übersteuert den Namen aus `take.json`; `bad` ist der Standard-Status des Takes, 5.1).
  Start, Dauer und Dateien liefert `GET /api/v1/takes` (12.2).
- `clips[]`: `{id, trackId, takeId, start, dur, srcOffset, gainDb, refAlign, chOffset[], fadeIn,
  fadeOut, fadeInShape, fadeOutShape, muted?, bad?, color?, fmt?, chTaken?[], src?{trackId, ch}}`.
  Kanalindizes (`chOffset`, `chTaken`, `src.ch`) sind **0-basiert** wie im Prototyp (die
  Datei `<slot>_<NN>.wav` hat `NN` = Index + 1). `fadeInShape`/`fadeOutShape`: `fast`, `linear`,
  `slow`, `smooth`. `bad` fehlt = der Take-Status gilt (5.1); `null` im Patch entfernt ihn.
  Die Quelle eines Clips ergibt sich wie im Prototyp aus `trackId` (Slot) beziehungsweise
  `src` (einzelner Kanal); `GET /project/clips/{id}` löst sie zu `sources[]` auf (`{slot, channel, row, offset}`): je Quellkanal der Slot, der
  0-basierte Kanal in der Datei `<slot>_<NN>.wav`, die Kanalzeile auf der Spur und der
  Versatz `chOffset` (Export, 9).
- `markers[]`: `{id, t, name, takeId?}`. `envs[]`: Bereichs-Hüllkurven `{id, a, b, gainDb, fadeIn,
  fadeOut, inShape, outShape}` (4.1, 6.6; gelten wie im Prototyp für alle Spuren; in der
  Exportabfolge nach den Clip-Werten, 9.3).
- Ids: `g<N>` (Gruppe), `clip<N>`, `m<N>` (Marker), `env<N>`, aus dem Zähler `nextId`
  (wächst nur). Take-Ids und Spur-Ids kommen aus der Aufnahme (3, 12.2).

**Regeln (Validierung)**, geprüft für jeden geänderten Clip und beim Import
(Verletzung: 400 `invalid_request`, ausser wo ein anderer Code steht):

- Die Spur des Clips MUSS existieren. Den Take prüft das Backend nur, wenn er in der Bibliothek
  liegt (dann gelten die Grenzen unten); fehlt er (ein importiertes Projekt vor den
  Audiodaten), entfällt die Prüfung. `insert` und `paste` eines Takes, den weder die
  Bibliothek noch ein Clip des Projekts kennt: 409 `take_missing`; ein Take ohne fertige
  Dateien: 409 `take_incomplete`. `fmt`/Spurformat MUSS ein Format aus 2.1 sein (`mono`,
  `stereo`, `3.0`, `4.0`, `amb1`, `5.1`, `7.1`, `5.1.4`, `7.1.4`, `n<N>` mit N von 5 bis 64
  ausser 6, 8, 10, 12); `chOffset` hat genau so viele Einträge wie das Format Kanäle.
- `start` >= 0, `dur` >= 1, `srcOffset` >= 0, `gainDb` von -48 bis 12 (Vorschlag); Fades
  werden auf `dur/2` begrenzt. Clip-Grenzen MÜSSEN in der Quelle liegen: für jeden Quellkanal
  gilt `srcOffset + dur` <= Ende der Datei(en), `srcOffset` >= Anfang der Datei(en) (relativ zum
  Take-Start; ein später scharf geschalteter Slot beginnt später, 3.6). Der Versatz
  `chOffset` wird dabei nicht berücksichtigt (der Export füllt Lücken mit Stille, 9.3).
- **Keine Überlappung**: zwei Clips derselben Spur dürfen sich in der Zeit nicht überschneiden,
  wenn sie eine gemeinsame Kanalzeile belegen (Zeilen = Kanäle der Spur ohne `chTaken`).
  Verletzung: 409 `target_busy`. Gilt für jede Änderung eines Clips (Verschieben, Trimmen,
  Einfügen, Duplizieren, Kopieren); nicht für den Überschreib-Schnitt beim Stop (unten).
- Ablegen auf eine andere Spur (`drop`): die Regeln von 6.2 (Mono-Clips und einzelne Kanäle auf
  Monospuren oder in eine freie Kanalzeile, Block-Clips nur auf Blöcke gleichen Formats, ein
  Clip mit abweichendem Aufnahmeformat `fmt` bleibt auf seiner Spur). Verstoss: 409
  `drop_refused`; der Clip bleibt unverändert.
- Die Summe der Kanäle aller Spuren mit Format ist höchstens 64 (2).
- Projektdatei: unbekannte Felder werden ignoriert; `version` grösser als bekannt: 400
  beim Import, beim Start wird die Datei nicht überschrieben (unten). Der Import prüft die
  Struktur und die Formen (Spuren, Gruppen, Formate, Kanal-Summe, Zeiten), nicht die
  Überlappung und nicht die Quelle.
- Fehlercodes dazu (409): `target_busy`, `drop_refused`, `clip_recording`, `take_missing`,
  `take_incomplete`, `tracks_missing`, `group_not_empty`, `audio_unavailable` (Normalisieren
  kann die Datei nicht lesen), `show_mode`, `recording`.

**Bearbeitungsstufen (6.1).** Die Kommandos für Clips nehmen `clipIds` und `level`
(`group`, `block` oder `channel`, Standard `block`). Bei `group` wirkt das Kommando zusätzlich
auf alle Clips, die zum selben Take und zur selben Gruppe gehören und sich mit einem
gewählten Clip zeitlich überschneiden (Vorschlag aus 6.1; wie `linked()` im Prototyp).
`block` und `channel` wirken nur auf die genannten Clips.

**Undo/Redo (6.3).** Jedes Kommando ist ein Schritt mit seiner Umkehrung (die geänderten
Objekte vor und nach dem Schritt). Tiefe **200** Schritte, nur im Speicher (nach einem
Neustart leer; Vorschlag, entscheidet 6.3 "Tiefe und Persistenz"). Ein neuer Schritt leert
Redo. Mehrere Kommandos mit demselben `coalesce`-Schlüssel (Textfeld im Body, höchstens 64
Zeichen) innerhalb von 1 s ergeben **einen** Schritt (Ziehen). Undo und Redo gelten nur für
diese Kommandos, **nie** für Aufnahmen: ein Take und seine automatisch gelegten Clips
(unten) sind kein Schritt; Rückgängig berührt nur, was der Schritt geändert hat. Wird ein Take
aus der Bibliothek gelöscht (5.2, endgültig), verschwinden seine Clips aus dem Projekt und
aus allen Schritten. Nicht rückgängig zu machen sind: Mute/Solo/Aufklappen/Einklappen
von Spuren und das Einklappen von Gruppen (wie `track_flag` im Prototyp), der Import und die
automatische Anpassung der Spuren an die Eingänge.

**Aufnahme und Projekt (5, 5.2, 6.5).**

- **Beim Stop** legt das Backend für jeden aufgenommenen Slot einen Clip auf die gleichnamige
  Spur: `start` = erster Frame der Datei des Slots, `srcOffset` = dessen Abstand zum
  Take-Start (0, ausser bei später scharf geschalteten Slots), `dur` = Länge der Datei(en),
  `refAlign` = Take-Start. Weicht die Kanalzahl der Aufnahme vom Format der Spur ab, trägt
  der Clip `fmt` (ein Format gleicher Kanalzahl). Der Status `bad` der Clips fehlt (der Take
  gilt, 5.1). Es ist **kein** Undo-Schritt.
- **Überschreiben (3.3, Vorschlag)**: vorhandene Clips auf diesen Spuren werden im Bereich
  der neuen Clips ausgeschnitten (Rest links und rechts bleibt, Überlappungen unter 10 ms
  werden ignoriert). Das ist **ein** Undo-Schritt, der nur die ausgeschnittenen Clips
  zurückholt; die neuen Clips bleiben (dann überlagern sie die zurückgeholten). Die Ebene
  (Gruppe, Block, Kanal, 3.3) wird nicht berücksichtigt: immer die ganze Spur; Verhalten bei
  mehreren betroffenen Clips und Rückgängig: weiter `TODO_` (3.3).
- **Während der Aufnahme** zeigt `GET /project` zusätzlich je aufnehmendem Slot einen
  **virtuellen Clip** `{id:"live-<takeId>-<slot>", live:true, start, dur, ...}` mit `dur` =
  bisher geschriebene Frames (aus dem Status, 12.3 `status`). Er ist **nicht Teil des
  Projekts** (nicht gespeichert, nicht in den WebSocket-Änderungen): die Oberfläche lässt
  ihn wachsen und ersetzt ihn beim Stop durch den echten Clip. Kommandos auf ihn: 409
  `clip_recording` ("bis zum Stop ausgenommen", 6.5). Ein später scharf geschalteter Slot
  zeigt seinen Clip ab dem Take-Start (`TODO_`: eigener Startindex).
- Den **Schnittcursor** und den Aufnahmekopf gibt es nur in der Oberfläche; die Kommandos
  tragen ihre Position (`at`) selbst. Sprünge des Schnittcursors berühren die Aufnahme nie.
- Bearbeiten im **Edit-Modus** ist auch während der Aufnahme erlaubt, im **Show-Modus** nicht
  (409 `show_mode`, 10). Im Show-Modus bleiben erlaubt: Marker setzen und umbenennen, Mute,
  Solo, Aufklappen, Einklappen (ohne Undo). Marker löschen und verschieben, jede Clip-,
  Gruppen- und Spuränderung sowie Undo, Redo und Import sind gesperrt.
- Nicht umgesetzt (`TODO_`): "Take-Automatik aus = an den letzten Take anhängen" (5), die
  Ebene beim Überschreiben, Wellenform des laufenden Takes.

**Persistenz (12.5).** `STATE_DIR/project.json` (atomar geschrieben), gespeichert höchstens
1 s nach jeder Änderung (Autosave, ausserdem beim Beenden, V8) und geladen beim Start. Ist
die Datei nicht lesbar oder neuer als bekannt, wird sie nicht überschrieben, sondern nach
`project.json.unreadable-<unix>` verschoben; der Dienst startet mit einem leeren Projekt und
meldet es im Log.

| Methode und Pfad | Wirkung |
|---|---|
| `GET /api/v1/project` | das Projekt (Speicherformat) plus `revision`, `canUndo`, `canRedo` und die virtuellen Clips der Aufnahme |
| `PUT /api/v1/project` | ersetzt das Projekt (Import, 9); Body im Speicherformat; nur im Edit-Modus und nicht während der Aufnahme (409 `recording`); leert Undo und Redo. Antwort wie `GET` |
| `POST /api/v1/project/undo`, `.../redo` | ein Schritt zurück oder vor; Antwort wie jede Änderung, `changed:false` ohne Schritt |
| `POST /api/v1/project/groups` | Body `{name?, color?}`; 201 |
| `PATCH /api/v1/project/groups/{id}` | `{name?, color?, index?}` oder, in einem eigenen Aufruf, `{collapsed}` (ohne Undo) |
| `DELETE /api/v1/project/groups/{id}` | nur leere Gruppen, sonst 409 `group_not_empty` |
| `PATCH /api/v1/project/tracks/{id}` | `{groupId?, index?, color?, height?, mute?, solo?, expanded?, folded?}`; `index` = Platz in der Gruppe (ab 0), `color` und `height` mit `null` zurücksetzen; `mute`, `solo`, `expanded`, `folded` ohne Undo und in einem eigenen Aufruf (400, wenn beides kommt) |
| `GET /api/v1/project/clips/{id}` | der Clip mit `sources[]` |
| `POST /api/v1/project/clips/split` | `{clipIds, at, level?}`; Clips, in denen `at` mindestens 10 ms (480 Frames) von beiden Rändern liegt, werden geteilt (Fade-out links und Fade-in rechts entfallen); `created` = die rechten Teile |
| `POST /api/v1/project/clips/delete` | `{clipIds, level?}` |
| `POST /api/v1/project/clips/duplicate` | `{clipIds, level?}`; die Kopien liegen direkt hinter der Auswahl (Spanne der Auswahl als Abstand) |
| `POST /api/v1/project/clips/move` | `{clipIds, delta, copy?, level?, coalesce?}`: Verschieben in der Zeit (Frames, auch negativ), auf derselben Spur; `copy` kopiert; die Verschiebung wird so begrenzt, dass kein Clip vor 0 beginnt (`clamped:true`); bei `level:group` bleibt `refAlign` mit dem Clip verbunden, sonst nicht (der Clip ist dann nicht mehr synchron, `sync`) |
| `POST /api/v1/project/clips/drop` | `{clipId, start, trackId, ch?, toRow?, copy?}`: auf eine andere Spur oder Kanalzeile (6.2): `ch` = ein einzelner Kanal des Block-Clips, `toRow` = Zielkanalzeile; Regeln oben |
| `POST /api/v1/project/clips/trim` | `{clipId, edge:"start"\|"end", to, level?, coalesce?}`: neuer Rand (absolut); wird auf Quelle, Mindestlänge 2400 Frames (50 ms) und auf alle Clips der Auswahl begrenzt (`clamped:true`) |
| `POST /api/v1/project/clips/patch`, `PATCH /api/v1/project/clips/{id}` | `{clipIds, level?, coalesce?, patch:{gainDb?, muted?, bad?, color?, fadeIn?, fadeOut?, fadeInShape?, fadeOutShape?, chOffset?}}` (bei `PATCH` ohne `clipIds`/`level`); `bad:null`, `color:null` entfernen den Wert (5.1) |
| `POST /api/v1/project/clips/{id}/sync` | setzt den Clip synchron: `start = refAlign + srcOffset`, `chOffset` alle 0 |
| `POST /api/v1/project/clips/paste` | `{clips:[clip], at, coalesce?}`: legt Kopien der Clips (Objekte wie von `GET`, `id` wird ignoriert) so, dass der früheste bei `at` beginnt; die Zwischenablage hält die Oberfläche |
| `POST /api/v1/project/range` | `{op, a, b, trackIds?}` (4.1, 6.6) mit `op` = `mute` (teilt an `a` und `b`, das Mittelstück wird stumm), `delete` (Lücke), `cut` (wie `delete`, Antwort `removed[]` = die entnommenen Stücke als Clips), `copy` (nichts geändert, `removed[]` = die Stücke), `duplicate` (Stücke hinter `b`) und `normalize` (Mittelstück, `gainDb` so, dass die Spitze -0,1 dBFS erreicht, in den Grenzen von -48 bis 12 dB; aus den Audiodateien gelesen). Ohne `trackIds` alle Spuren |
| `PUT /api/v1/project/envs` | `{a, b, gainDb?, fadeIn?, fadeOut?, inShape?, outShape?}`: legt die Hüllkurve für den Bereich an oder ändert die mit gleichem `a`, `b` |
| `DELETE /api/v1/project/envs/{id}` | |
| `POST /api/v1/project/markers` | `{t, name?, takeId?}`; 201; Standardname `Marker <n>`; erlaubt im Show-Modus |
| `PATCH /api/v1/project/markers/{id}` | `{t?, name?}` (`t` im Show-Modus gesperrt) |
| `DELETE /api/v1/project/markers/{id}` | im Show-Modus gesperrt (5) |
| `PATCH /api/v1/project/takes/{id}` | `{name?, note?, bad?, color?}` (Take muss in der Bibliothek sein; `bad` setzt **alle** Clips des Takes, ihre Übersteuerung entfällt, 5.1; `color:null` setzt zurück) |
| `POST /api/v1/project/takes/{id}/insert` | `{at, trackIds?}`: legt den Take auf die Timeline, jeder Slot bei `at` + Abstand des Slots (5.2); ohne `trackIds` alle Slots des Takes, deren Spur es noch gibt (sonst 409 `tracks_missing`); belegtes Ziel: 409 `target_busy`; unvollständiger Take: 409 `take_incomplete` |
| `POST /api/v1/project/takes/{id}/remove` | entfernt die Clips des Takes von der Timeline; der Take bleibt in der Bibliothek, Undo holt sie zurück (5.2) |
| `GET /api/v1/takes/{id}/peaks` | Überblicksdaten der Wellenform (unten) |

`DELETE /api/v1/takes/{id}` (12.2) entfernt zusätzlich die Clips und die Überlagerung des
Takes aus dem Projekt.

**Antwort einer Änderung**: `{revision, canUndo, canRedo, changed, created[], removed[]?, clamped?,
delta}` (`removed[]` nur bei `range` mit `cut` und `copy`: die Stücke als Clips). `revision` zählt jede Änderung des Projekts (auch Undo) und beginnt nach einem Neustart bei 0. `delta` nennt, was sich
geändert hat: `{groups, tracks, takes, clips, markers, envs}`, je `{upsert:[objekt], remove:[id]}`
(leere fehlen), dazu `order:{groups?:[id], tracks?:[id]}` mit der neuen Reihenfolge, wenn sie
sich ändert. Eine Änderung ohne Wirkung (`changed:false`) ist kein Undo-Schritt.

**WebSocket (12.3)**: je Änderung `{"type":"project","event":<e>,"revision":N,"canUndo":b,
"canRedo":b,"delta":{...}}`; `event` = `changed` (Kommando), `undo`, `redo`, `system` (Clips
eines neuen Takes, Anpassung der Spuren an die Eingänge, Löschen eines Takes) oder `replaced`
(Import, ohne `delta`: neu laden). Ein Client, dem eine Revision fehlt (Lücke in `revision`
oder nach Wiederverbinden), lädt `GET /project` neu.

**Wellenform** (`GET /api/v1/takes/{id}/peaks?slot=<slot>&channel=<n>&columns=<n>&from=<frame>&to=<frame>`):
`channel` ist 1-basiert wie der Dateiname (Standard 1), `from`/`to` relativ zum Take-Start in
Frames (Standard 0 und Ende der Datei), `columns` 1 bis 8192 (Standard 1024). Antwort
`{takeId, slot, channel, from, to, columns, framesPerColumn, min[], max[]}` mit linearen Werten
je Spalte (-1 bis 1, Spitzen über 1 bleiben erhalten). Lücken vor dem Anfang einer später
gestarteten Datei zählen als Stille (0). 400 bei ungültigen Angaben, 404 für unbekannten
Take, Slot oder Kanal, 409 `take_incomplete` für einen laufenden oder abgestürzten Take.
Gelesen werden die WAV-Dateien des Takes (auch mehrere Teile); ab 4096 Frames je Spalte aus einem
**Zwischenspeicher** (Blockwerte über 4096 Frames, im Speicher und als Datei
`STATE_DIR/peaks/<take>/<datei>.pk`, gültig für genau die Dateigrösse; gelöscht mit dem Take), darunter
direkt aus der Datei.

## 13. Web-Oberfläche

- Die Web-Oberfläche baut auf `ouestlabs/audio-ui` (MIT) auf (Timeline-, Clip- und
  Meter-Bausteine, vendored in `web/src/vendor/audio-ui/`, siehe THIRD_PARTY_NOTICES.md).
  Die Audio-Engine von audio-ui wird nicht verwendet; die Oberfläche ist reine Anzeige und
  Fernsteuerung.
- Abweichungen vom Design von audio-ui, jeweils mit eigenem Code:
  - Ziehen in der Spur wählt Clips (Rechteck), nicht einen Zeitbereich. Shift und Strg wie
    im Explorer.
  - Alt schaltet auf Einzelkanal; in audio-ui bedeutet Alt Kopieren.
  - Der Name wird per Einzelklick bearbeitet; ein Klick auf die übrige Zeile wählt die Spur.
  - Die Wellenform wird eigens gezeichnet, weil die Komponente von audio-ui echte Audiodaten
    braucht.
- Der Prototyp in `web/` simuliert die Bedienung (Auswahl, Undo, Ringaufnahme, CSV, Projekt,
  Mithören, Durchschleifen, CPU/RAM, Anzeige-Verzögerung) ohne Backend. Er ist keine Referenz für Backend-Verhalten; massgeblich ist diese
  Spezifikation.

### 13.1 Bedienoberfläche (Entscheidungen Runde 3)

- **Sprache**: Deutsch und Englisch umschaltbar, Standard Deutsch.
- **Farbschema**: Dunkel, Hell und automatisch nach System umschaltbar, wie beim Player.
- **Seitenpanel** (Library und Marker): wegklappbar, anpinnbar, in der Breite einstellbar. Es
  ist beim Start offen; der Zustand wird gemerkt.
- **Ringaufnahme-Dialog**: Die Einheit (GB, h, min) steht direkt hinter der Zahl, der
  Gegenwert ("≈ 29 min" bzw. "≈ 41 GB") direkt dahinter, leicht angegraut. Die Herleitung
  unten bleibt, ebenso die Dimmung des inaktiven Felds.
- **Handbuch**: Ein Knopf öffnet ein Markdown-Handbuch in einem neuen Fenster, Aufbau wie
  beim Player (aPlay-Spezifikation nachsehen; steht dort nichts, ein einfaches
  Inhaltsverzeichnis). Zweisprachig, nur Bedienung, Technik später. Ort der Dateien: TODO_.
- **Verbindungsanzeige pro Spur** (3.6): drei Zustände "nichts verbunden", "verbunden" und
  "kein Signal" bzw. "Signal"; scharfe Spur ohne Verbindung deutlich markiert; **Alle scharf**
  nennt die Zahl der nicht verbundenen Spuren und blockiert nie. Darstellung (Symbol,
  Farbe, Text): `TODO_`.
- Spurlisten-Breite, Gruppenbalken, Clip-Farben: 6.2 und 6.4. Mithören-Panel: 8.1.

### 13.2 Live-Modus (Anbindung an das Backend, Milestone 4b)

- **Umschaltung**: Beim Start fragt die Oberfläche `GET /api/v1/version` auf demselben Origin
  (Zeitgrenze 1,5 s; die Antwort muss JSON mit `apiVersion` sein, eine HTML-Fallback-Seite
  zählt nicht). Antwortet das Backend, arbeitet die Oberfläche im **Live-Modus**, sonst im
  **Demo-Modus** (Artifact, Datei, `vite dev` ohne Backend): dort bleibt alles wie im Prototyp
  (13). `?demo` in der Adresse erzwingt den Demo-Modus. Der Modus gilt bis zum Neuladen.
- **Zustand**: `GET /api/v1/state` beim Start, danach `/api/v1/ws` (12.3). Bei Verbindungsverlust
  wiederholt die Oberfläche den Aufbau mit wachsender Wartezeit (0,5 s bis 10 s) und holt den
  Zustand neu (die erste Nachricht ist der ganze Zustand). Die **Kopfzeile zeigt den
  Verbindungsstatus** (verbunden, verbindet, getrennt). Solange getrennt, sind die angezeigten
  Werte veraltet; Meter gehen auf leer.
- **Spur = Eingang** (12.2): "Spur erstellen" legt per `POST /inputs` einen Eingang an (ohne
  Dialog), Löschen per `DELETE` (mit Bestätigung), Umbenennen und Scharf per `PATCH`, "Alle
  scharf" per `POST /inputs/arm`. Der Name kommt vom Sender, solange `nameUser` false ist. Format
  und Kanalzahl kommen aus der Verbindung (`null` = "–", nichts verbunden). Verbunden wird **nicht
  in der Oberfläche**, sondern per NMOS (IS-05) von aussen; die Spur zeigt dafür das Label des
  Receivers (`label`).
- **Verbindungsfarben** (3.6, 12.2): grau = `disconnected`, grün = `connected`, orange = `pending`
  oder `no_signal`, rot = `armedUnconnected` oder `live.lastError` gesetzt.
- **Pegel und Status**: die Meter zeigen `peakDb` je Kanal aus `meters` (20 Hz). Die Statusleiste
  zeigt aus `status` die Lücken (`gapEvents`, `gapFrames`, Summe aller Eingänge), den
  Schreibpuffer (`writeBufferFill`) und den freien Speicher (`freeBytes`).
- **Aufnahme**: Record und Stop per `POST /transport/record` und `/transport/stop`. Die Zeit
  kommt aus dem Serverzustand (`live.recordedFrames` bei 48 kHz, zwischen den Statusmeldungen mit
  der lokalen Uhr fortgeschrieben). Der Schutz vor Doppeltipp in der ersten Sekunde (3.2) bleibt
  in der Oberfläche. Die Oberfläche sperrt nichts vorab, was das Backend selbst beantwortet;
  Fehler (409 `show_mode`, `armed`, `recording`, `already_recording`, `not_recording`,
  `nothing_armed`, `take_running`, 503 `engine_unavailable` und weitere) erscheinen als
  verständliche, zweisprachige Meldung anhand des `code`. Unverändert bleibt die Sperre des
  Scharfschaltens während der Aufnahme im Prototyp.
- **Modus**: Edit und Show per `PUT /mode`; der Zustand kommt vom Server.
- **Bibliothek**: die Takes aus `GET /takes` (Name, Dauer, Kanäle, Zeit); Löschen per
  `DELETE /takes/{id}` nach Bestätigung, endgültig (5.2). Im Show-Modus bleibt das Löschen in der
  Oberfläche gesperrt (Prototyp-Regel, das Backend sperrt es noch nicht). Die Timeline zeigt
  **keine Clips**: es gibt noch keine Audiodaten in der Oberfläche; aufgenommene Takes stehen
  nur in der Bibliothek.
- **Token** (14.1): Antwortet `GET /api/v1/version` mit 401 `unauthorized`, gilt das als Backend (Live-Modus,
  nicht als Demo). Die Oberfläche fragt **einmal** nach dem Token (Dialog mit Passwortfeld), hält es **nur in
  `sessionStorage`** (nie in der Adresse, nie im Log, nie angezeigt) und sendet es bei REST als
  `Authorization: Bearer`, beim WebSocket als Unterprotokoll `["arec.v1", "arec.token.<Token>"]`. Bei jedem
  weiteren 401 (auch beim Aufbau des WebSocket, der nur eine geschlossene Verbindung meldet) wird das gespeicherte
  Token verworfen und erneut gefragt ("Token abgelehnt"); die abgewiesene Anfrage wird danach einmal wiederholt.
  Ohne `API_TOKEN` erscheint nie ein Dialog.
- **Ringaufnahme** (3.1): Das Menü "Ringaufnahme…" öffnet den Dialog im Live-Modus. Einstellung
  `{on, by, minutes, gb, protect}` kommt von `GET /ring` bzw. dem `ring` des Zustands und wird mit `PUT /ring` gesetzt
  (je Änderung, nur die geänderten Felder). Gesperrt (nur Anzeige) im Show-Mode und während der Aufnahme; das
  Backend antwortet sonst 409 `show_mode` oder `recording`. Der Dialog zeigt den Status des Backends
  (`ring.status`: Fenster in Dauer und Bytes, Segmente, Limit in beiden Einheiten aus `limitFrames` und `limitBytes`,
  Platz auf dem freien Speicher aus `recordableFrames`, `limitExceeded` als Warnung); die Felder "Bittiefe" und
  "Freier Speicher (Mock)" des Prototyps entfallen (das Backend schreibt float32). Die Statusleiste zeigt
  "RING" mit dem Fenster, solange `config.on` gilt; ein laufender Ring-Take ist in der Bibliothek als Ring gekennzeichnet.
  Der Status kommt aus `status` (1 Hz) und `ring` (WebSocket) und wird nie aus Annahmen der Oberfläche berechnet.
- **Take-Status "gut"**: In der Bibliothek schaltet ein Knopf je Take `good` per `PATCH /takes/{id}` (schützt Ring-Segmente
  bei `protect`); im Show-Mode nicht gesperrt, da das Backend es nicht sperrt. 409 `take_running` als Meldung.
- **Durchschleifen** (3.4): Der Schalter je Spur setzt `thru` per `PATCH /inputs/{id}` (auch im Show-Mode und während
  der Aufnahme bedienbar). Die Anzeige folgt `thruLive`: `active` = Ausgang wird geschrieben; `lastError` (zum Beispiel
  "no output domain is configured") erscheint im Tooltip und färbt den Schalter rot. Es gibt noch keinen NMOS-Sender (3.4).
- **Mithören** (8.1): Die Kopfhörer-Knöpfe von Spur, Gruppe und Kanal wählen Kanäle (wie im Prototyp). Die Oberfläche
  hält **eine Sitzung** (`ui-<8 Hex>`, je Browser-Tab) und schickt die Auswahl per `PUT /monitor/{session}`
  (`{select:[{input, channel?}]}`; sind alle Kanäle einer Spur gewählt, ein Eintrag für den Block, sonst je Kanal
  `channel` 1-basiert; Gruppen löst die Oberfläche in Spuren auf). Die Änderungen werden über etwa 150 ms
  zusammengefasst. Die Antwort nennt `whepUrl`; der Browser tauscht das SDP selbst (`RTCPeerConnection`, nur Empfang,
  gesammelte ICE-Kandidaten, kein Trickle) per `POST` an `whepUrl` (`application/sdp`), bei 404 wiederholt er bis zu
  15 Mal alle 700 ms ("Hören nicht bereit: Strom noch nicht da"), 503 heisst "Mithören nicht bereit (kein MediaMTX)".
  `POST .../keepalive` alle 0,6 x `keepaliveSeconds`, höchstens alle 10 s (Grenze des Backends 15 s); 404 darauf startet die Sitzung neu. Eine leere Auswahl
  beendet die Sitzung (`DELETE`, Verbindung schliessen). Beim Schliessen des Tabs wird `DELETE` gesendet (`keepalive`-fetch).
  Die Statuszeile zeigt "Mithören: n Kanäle" mit Zustand (`connecting` = "verbindet", `playing`, Fehler) und den
  Downmix-Hinweis, wenn `downmix` gilt; der Dialog zeigt je gewähltem Kanal `mode` (`mono`, `stereo`, `downmix`,
  `channel`) und ob verbunden. Fehler erscheinen verständlich anhand des `code`: 400 `unsupported_format` ("Dieses Format
  lässt sich nur kanalweise mithören"), 409 `monitor_limit` ("Zu viele Hörsitzungen"), 404 `not_found`. Die Schalter
  "Quelle: Aufnahme", Testauswahl (WHEP), Anzeige-Verzögerung (8.1.1) und Pegel je Kanal bleiben im Live-Modus
  ausgegraut ("folgt in einer späteren Version"); das Hören aufgenommener Dateien gibt es im Backend nicht.
- **Export** (9, 9.3, 9.4): Der Knopf "Export…" öffnet im Live-Modus einen Dialog, der **Jobs** des Backends
  anlegt und verfolgt. Die Auswahl (Umfang: ganze Session, gewählte Spuren, Gruppe; Zeitbereich: gesamt, Marker bis
  Marker, freier Bereich, Abschnitte zwischen Markern; Bit-Tiefe 16/24/32 Float, Dither TPDF oder aus, eine Datei je Spur
  oder je Kanal, Marker als cue, schlechte Clips, Mute/Solo anwenden, bei laufender Aufnahme der laufende Take) wird
  als `POST /exports` gesendet. Spuren kommen aus den Eingängen, Gruppen und Marker aus dem Projekt (`GET /project`,
  siehe "Schnitt"). Der **freie Bereich** wird in Sekunden ab dem Anfang des Projekts (frühester Clip, sonst 0)
  eingegeben und als absolute Frames gesendet (Annahme, 12.7 nennt absolute Positionen). "Markierter Bereich" ist
  wählbar, sobald in der Timeline ein Zeitbereich markiert ist, und sendet `{kind:"selection", a, b}` (dieselben
  absoluten Frames wie die Schnittbefehle). Die Jobliste zeigt Zustand (`queued`, `running`,
  `done`, `failed`, `cancelled`), Fortschritt (`progress.fraction`), "gedrosselt" (`throttled`), die Dateien und
  übersprungene Spuren (`skipped`); der Stand kommt aus `GET /exports` beim Start und danach aus den WebSocket-Meldungen
  `export` (`state`, `progress`, `state: "deleted"` entfernt den Job). Knöpfe: Abbrechen (wartend oder laufend),
  Herunterladen (ZIP über `/exports/{id}/download`, nur bei `done`), Löschen. Ohne Token ist das Herunterladen ein
  gewöhnlicher Link (gestreamt); mit Token holt die Oberfläche die Datei mit `Authorization` und speichert sie aus dem
  Arbeitsspeicher (ein Link kann keinen Header senden; bei sehr grossen Exporten `TODO_`). Anlegen ist nur im Edit-Mode
  möglich (das Backend antwortet sonst 409 `show_mode`); Fortschritt, Abbrechen, Herunterladen und Löschen gehen
  auch im Show-Mode. Fehler erscheinen anhand des `code` (`nothing_to_export`, `export_queue_full`, `export_finished`,
  `export_not_done`, `show_mode`, `invalid_request`); ein fehlgeschlagener Job zeigt `error.code`
  (`source_missing`, `io_error`, `interrupted`) verständlich.
- **Schnitt** (5, 12.7): Die Oberfläche liest `GET /project` beim Start, beim Aufnahmestart und bei jeder WebSocket-
  Meldung `project` (Delta wird nach `revision` eingearbeitet; Lücke in der Revision oder `event: "replaced"` heisst
  neu laden). Das Backend ist die Wahrheit: jede Änderung ist **ein Befehl** an `/project/...` (Clips: `move`, `trim`,
  `split`, `delete`, `duplicate`, `patch` für Gain/Fade/Mute/gut-schlecht, `paste`, `sync`; `range` für Bereiche;
  `PUT /project/envs` für die Bereichs-Pegelkurve; Marker, Gruppen, Spuren per POST/PATCH/DELETE; Take einsetzen,
  entfernen, gut/schlecht). Undo und Redo sind `POST /project/undo|redo` (Stapel des Servers, `canUndo`/`canRedo`).
  - **Zeit**: Das Backend rechnet in Frames (48 kHz, absolut auf der Plattformuhr), die Oberfläche in Sekunden. Der
    Zeitursprung der Timeline ist der früheste Clip (auch laufend) bzw. der Aufnahmestart, nur abnehmend, sonst 0
    (Annahme, `TODO_` mit dem Backend klären). `sec = (frame - ursprung) / 48000`; Marker zählen nicht für den Ursprung.
  - **Ebenen**: Ebene Clip/Block sendet `level: "block"`, Ebene Gruppe `level: "group"`; Kanal-Ebene wirkt wie Block.
  - **Ziehen** (Verschieben, Trimmen, Gain-Griff): die Vorschau läuft lokal, beim Loslassen geht **ein** Befehl
    (Verschieben mit `delta` in Frames, auch auf andere Spur per `drop`). Schlägt er fehl (409 `target_busy`,
    `drop_refused` ...), zeigt die Oberfläche die Meldung und stellt den Stand des Servers wieder her (Rollback).
    Mute/Solo/Einklappen werden sofort gezeigt (ohne Folgen bei Fehler), alles andere erst nach der Antwort.
  - **Laufende Aufnahme**: je scharfem Eingang ein wachsender Live-Clip (`live: true`, nicht bearbeitbar; das Backend
    antwortet 409 `clip_recording`). Nach dem Stopp ersetzt ihn der echte Clip.
  - **Wellenform**: `GET /takes/{id}/peaks` (Kanal 1-basiert, höchstens 512 Spalten je Kachel, Auflösung folgt dem
    Zoom, Zwischenspeicher im Browser); fertige Takes ändern sich nie. Laufende Takes haben keine Wellenform (Backend: `TODO_`).
  - **Zwischenablage** ist lokal (Clips wie vom Backend geliefert, Einfügen per `POST /project/clips/paste`).
  - **Show-Mode**: gesperrt wie im Backend (alles ausser Marker setzen/umbenennen, Mute, Solo, Einklappen); ein
    trotzdem gesendeter Befehl wird mit 409 `show_mode` als Meldung beantwortet.
  - Fehler erscheinen auf Deutsch und Englisch anhand des `code` (`target_busy`, `drop_refused`, `clip_recording`,
    `take_missing`, `take_incomplete`, `tracks_missing`, `group_not_empty`, `audio_unavailable`).
- **Noch nicht am Backend oder in der Oberfläche** (in Live **ausgegraut mit dem Hinweis "folgt in einer späteren
  Version"**; die Oberfläche tut nie so, als ob): Wiedergabe und Loop, Zeitbasis-Umschaltung, CSV, Projekt-Datei
  (`PUT /project`), Take-Dialog (Umbenennen, Notiz, Farbe), Gruppe löschen, Spur-Monitor-Schalter, Wellenform eines
  laufenden Takes. Die simulierten Anzeigen (CPU, RAM, MXL-Flow verbunden) entfallen.

## 14. Sicherheit und Betrieb

- Container läuft als Nicht-Root (uid/gid 1000).
- Keine Geheimnisse in Logs oder Metriken.

### 14.1 Authentisierung der HTTP-Schnittstelle (Vorschlag)

Einfaches gemeinsames Geheimnis (ein Token für alle Clients). Es schützt vor zufälligem und
unbefugtem Zugriff im Netz; es ersetzt kein TLS. **Ohne TLS (Reverse-Proxy) ist das Token im
Netz mitlesbar**; `WEB_PORT` nie ungeschützt in untrusted Netze stellen.

- **Einstellung:** `API_TOKEN` (11). Nicht gesetzt: keine Prüfung, die API ist offen; der
  Dienst schreibt beim Start eine Warnung ins Log (ohne Wert). Gesetzt: 16 bis 128 Zeichen aus
  `A-Z a-z 0-9 - . _ ~` (Vorschlag: zufällig erzeugt, z. B. 32 Zeichen). Das Alphabet gilt,
  damit das Token ohne Kodierung in HTTP-Header und Unterprotokoll passt. Zu kurz, zu lang
  oder ein anderes Zeichen: Exit 78; die Meldung nennt `API_TOKEN` und den Grund, nie den Wert.
- **Geschützt:** alles unter `/api/v1/` (REST, unbekannte Pfade und `/api/v1/ws`), bei jeder
  Methode. Die Prüfung läuft vor Routing und Handler: ohne gültiges Token ändert keine Anfrage
  etwas, und auch 404 und 405 verraten nichts.
- **Nicht geschützt (Begründung):**
  - `/livez` und `/readyz`: Kubernetes-Probes und Compose-Healthchecks können keine Header
    setzen; sie enthalten nur ok oder den Bereitschaftsgrund.
  - `/metrics`: Prometheus-Scraper laufen meist ohne Token; die Metriken enthalten keine
    Geheimnisse (oben), wohl aber Betriebszahlen. Schutz gehört ins Netz (Vorschlag: Zugriff
    auf `/metrics` am Reverse-Proxy oder per Netzrichtlinie einschränken). Offen: Token-Pflicht
    für `/metrics` per eigener Einstellung (`TODO_`).
  - `GET /` und die statischen Dateien der Oberfläche (12.6): die Oberfläche muss ladbar sein,
    um das Token abzufragen. Sie enthält keine Betriebsdaten.
- **Übergabe des Tokens (zwei Wege, Header hat Vorrang):**
  1. `Authorization: Bearer <token>` (Schema ohne Beachtung der Gross-/Kleinschreibung) für
     REST und für WebSocket-Clients, die Header setzen können.
  2. **Nur WebSocket, Browser:** `Sec-WebSocket-Protocol: arec.v1, arec.token.<token>`
     (im Browser `new WebSocket(url, ["arec.v1", "arec.token." + token])`). Der Server
     wählt `arec.v1` und gibt das Token nicht zurück. Das Token steht **nicht in der URL**: Eine
     Query (`?token=`) wird bewusst nicht unterstützt, weil URLs in Zugriffslogs von
     Reverse-Proxys, im Browserverlauf und in Referer-Headern landen.
  Ist ein Weg vorhanden, aber ungültig, gilt die Anfrage als nicht authentisiert (kein
  Rückgriff auf den anderen Weg).
- **Oberfläche (für den späteren UI-Teil):** Die Oberfläche fragt das Token beim ersten 401
  vom Nutzer ab, schickt es bei `fetch` als `Authorization: Bearer` und beim WebSocket als
  Unterprotokoll. Sie hält es nur im Speicher oder in `sessionStorage`, nie in der URL, und
  zeigt bei erneutem 401 die Abfrage wieder.
- **Vergleich:** in konstanter Zeit (kein Abbruch beim ersten abweichenden Byte); die Länge
  des Tokens ist nicht geheim.
- **Antwort bei Fehlen oder Fehler:** 401, `{"error":{"code":"unauthorized","message":"..."}}`,
  `WWW-Authenticate: Bearer`. Die Meldung ist für fehlendes und falsches Token gleich. Der
  Server loggt weder das erhaltene noch das erwartete Token noch Header; Fehlversuche werden
  nicht in Metriken gezählt (keine neuen Metriknamen).
- Beispiele und Doku verwenden nur example.com und 192.0.2.0/24.

## 15. Offene Punkte

Technisch offen (`TODO_`):

- Ports (8210, 3362, 8974/8619/8219) gegen die echte Port-Übersicht des Stacks prüfen
- Format der Rohaufnahmen, Undo-Tiefe und -Persistenz, Timecode-Quellen und Framerate
- WebRTC: Standardwerte der URLs, ICE-Port und TURN, gemeinsames Crate mit aPlay
- Ort der JSON-Konfigurationsdatei (aktuell nur `--config <Pfad>`)
- Endpunkte für ZIP-Paket und Projekt-Export, CSV-Format (Kodierung, Trennzeichen)
- Metriken zu Ringaufnahme, Schreib-Thread, Puffer, freiem Speicher (V7); Namen der CPU-/
  RAM-/Schreibpuffer-Anzeige (8.3)
- Kanalreihenfolge von 5.1.4 und 7.1.4 (2.1); iXML-Feldnamen für Ambisonics
- Eingänge ohne feste Spurbreite (3.6): Schwelle und Dauer für "kein Signal", Name von
  Metrik und API-Zustand der Verbindung pro Spur, technische Obergrenze der Slot-Zahl, Receiver
  zur Laufzeit gegen nmos-cpp prüfen (bisher nur Mini-Registry), Label-Schema der
  Receiver (umgesetzt als Vorschlag), Kanalnamen aus dem Flow, endgültiger Wortlaut der
  Ablehnungen (gesperrte Aktivierung, mehr als 64 Kanäle), Anzeige eines nachträglich
  abgelehnten Flows, NMOS-WebSocket auf `NMOS_PORT`+1 (`mxl-nmos` hat keinen)
- Downmix: Preset-JSON-Aufbau und Präfix der Pfade `/downmix` (8.1), Downmix von
  Ambisonics, 4.0 Quadro im Preset
- API (12.2, Entwurf): Bestätigung der Authentisierung (14.1), Namen der Metriken und Zustände (als Vorschlag
  umgesetzt), Standard-Takename, Modus persistent oder nicht, Dauer abgestürzter Takes
- Überschreiben: Ebene (Gruppe, Block, Kanal) und Verhalten bei mehreren betroffenen Clips und
  Rückgängig (3.3; Vorschlag in 12.7 umgesetzt)
- Projekt (12.7): Bestätigung des Modells und der Feldnamen, Zeit relativ zu einem Projektanfang in der
  Oberfläche, Take-Automatik aus ("an den letzten Take anhängen", 5), Clips eines später scharf geschalteten
  Slots während der Aufnahme (eigener Startindex), Wellenform des laufenden Takes, Versatz `chOffset`
  in der Grenzprüfung, Import/Export des
  Projekts mit Audio-ZIP (9), Undo-Tiefe und -Persistenz (Vorschlag 200, im Speicher)
- Durchschleifen: Latenz und Umschalten während der Aufnahme (3.4)
- Schutz guter Takes bei gemischtem Clip-Status (5.1)
- Lernen: Ablage der Zuordnungen, Abgleich mit aPlay, Benutzen im Show-Modus (6.7)
- Export (Vorschlag 9.3, 9.4, Bestätigung durch Jan): Drosselwerte (9.2, 9.4), Kanalmaske und Reihenfolge 7.1 sowie
  5.1.4/7.1.4 (2.1), iXML-Feldnamen für Ambisonics und `USER`-Block, Vorgabe 24 Bit, schlechte Clips
  ausgeschlossen, nicht hörbare Spuren nicht geschrieben, Aufbewahrung 24 h, `EXPORT_DIR`;
  Projekt-JSON mit Audio-ZIP und CSV-Format der Marker (9) bleiben offen
- Handbuch: Ablage der Dateien (13.1)

Vorschlag, noch nicht entschieden:

- **Kanal-Delay-Konzept** (3.5): Delay in Samples pro Kanal als Metadatum. Offene Fragen in
  3.5. Es ist getrennt von der Anzeige-Verzögerung (8.1.1), die entschieden ist.
- Standardwert 100 ms der Anzeige-Verzögerung und deren automatische Messung (8.1.1)
- Ringaufnahme pro Gruppe statt für die ganze Aufnahme (3.1)
- Shuttle Pro über Tastenzuordnung oder WebHID (6.3)
- Leistungssumme für mehrere gewählte Einzelkanäle im Mithören (8.1)
- Zwei Hörarten live und Datei (8.1)

Sonstiges:

- Inhalt der Plattform-Verträge V1-V14: übernommen in IMPLEMENTATION_PLAN.md
