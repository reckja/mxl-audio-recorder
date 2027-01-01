# User guide: web UI

How to operate the web UI. This guide describes the **UI prototype** in `web/`. In the
prototype, audio, levels, monitoring, storage and export are **simulated**: nothing is
recorded, no sound is played and no file is written. The same screens will be connected to
the backend later (milestone 4, see [roadmap.md](roadmap.md)). Terms are explained in
[concepts.md](concepts.md).

The built-in manual (button **Manual** in the top bar) opens a bilingual operating manual
in a new window; this guide follows its structure.

![Overview](screenshots/overview.png)

## Contents

1. [Layout](#layout)
2. [Recording and playback](#recording-and-playback)
3. [Take dialog](#take-dialog)
4. [Tracks, groups and formats](#tracks-groups-and-formats)
5. [Editing](#editing)
6. [Range, loop, gain and fades](#range-loop-gain-and-fades)
7. [Library and markers](#library-and-markers)
8. [Ring recording](#ring-recording)
9. [Export and project](#export-and-project)
10. [Monitoring](#monitoring)
11. [Keyboard shortcuts and learn mode](#keyboard-shortcuts-and-learn-mode)
12. [Edit mode and show mode](#edit-mode-and-show-mode)
13. [Language, theme and other settings](#language-theme-and-other-settings)

## Layout

- **Top bar**: transport (to start, stop, play, record, loop), undo and redo, the time
  display with a choice of time base, the mode switch (Edit mode, Show mode), **Arm all**,
  **Learn**, **Manual**, **Export...** and the menu (the three-line button).
- **Toolbar**: create group and track, the editing level (Group, Block, Channel),
  split, duplicate, delete, copy, cut, paste, marker, loop from selection, range commands,
  snap, selection info, the **Cursor** group (**Keep centred** and **Follow**), zoom.
- **Track list** on the left and **timeline** on the right.
- **Side panel** with **Library** and **Markers**.
- **Status bar**: connection and sample format, number of armed tracks, remaining space,
  monitoring status, ring indicator, display delay indicator, CPU, RAM and write buffer.
  In the prototype it also says that all data is simulated.

## Recording and playback

- **R** on a track (or a group) arms it. **Arm all** arms all tracks; click again to
  disarm.
- **Record** (key **R**) starts recording on all armed tracks. While recording, the top
  bar shows the recording time and the number of tracks. A stop by key within the first
  second after the start is ignored (protection against double taps).
- **Play** and **Stop** use the **Space** key by default. **Home** jumps to the start.
- **Pass-through** (arrow switch per track): on an armed track, the input goes to the
  sender of that track (default on). On playback the recorded audio is heard instead. The
  switch also works in show mode. The prototype shows only the switch and its state.
- Recording over existing material overwrites at the selected level (group, block,
  channel); the cut happens at stop and the source data stays unchanged.
- **Arm all** and disarming tracks are locked while recording.
- The time display can show clock time, recording time from zero, MXL flow time or
  external timecode (LTC).

## Take dialog

After the stop the take dialog opens.

![Take dialog](screenshots/take-dialog.png)

- **Take name**: pre-filled with the last name, the last number counted up (for example
  "Song 2" becomes "Song 3"). The text is selected, so typing replaces it.
- **Note** (optional): if filled in, it is used as the marker text, otherwise the take
  name.
- **Keep** (also Enter), **Bad take** (stays playable, shown in grey) or **Delete...**,
  which asks for confirmation and is final.
- In show mode a take cannot be deleted; mark it as a bad take instead.
- Menu, **Recording**: *Take dialog: always keep without asking*, and *Create a take
  automatically on each new recording*. With the latter off, new recordings are appended
  to the last take (no new library entry, no take dialog).

## Tracks, groups and formats

- **+ Create group** and **+ Create track** (toolbar) open small dialogs. A new track is a
  new input without a fixed width (named "MXL Flow NN" by default, nothing connected yet).
  Its format follows the connection once a sender is routed onto it.
- Drag a track by its grip to reorder it or to put it into a group. Groups can be
  folded.
- Click a **name** to rename it. Click the **colour strip** to change the colour. Click
  the **format field** to change the format (only while the input is not connected, edit
  mode only). A click on
  the rest of the row selects the track.
- Each track row has **R** (arm), **M** (mute), **S** (solo), the pass-through switch and
  the headphone button (monitoring). Groups have the same buttons for all their tracks.
- Blocks have a fold arrow that shows the channel rows. Mono tracks have none.
- Formats: mono, stereo, 3.0, 4.0 quadro, 4.0 ambisonics, 5.1, 7.1, 5.1.4, 7.1.4.
- **Input per track**: every track is one input without a fixed width. The chip *Connected
  with* in the track header lists the available senders (simulated in the prototype) with
  their channel count, plus "nothing connected". The format follows the channel count
  (1 mono, 2 stereo, 3 → 3.0, 4 → 4.0 quadro, 6 → 5.1, 8 → 7.1, 10 → 5.1.4, 12 → 7.1.4, any
  other number an "N ch" block; ambisonics only by hand). The track takes the sender's name
  as long as you have not renamed it. All connected channels together are limited to 64.
  The connection can only be changed in edit mode and only on a track that is neither armed
  nor recording. Clips keep the format they were recorded in and show a small format badge
  when it differs from the track. See
  [concepts.md](concepts.md#input-slots-without-a-fixed-track-width).
- **Connection status** (a dot behind the format badge, read-only, also visible in show
  mode): grey ring = nothing connected, green = connected with signal (the sender name is
  the tooltip), orange = connected but no signal for about two seconds (simulated), red
  frame "armed · nothing connected" = armed track without a connection. A group header shows
  "x/y connected · n without signal". *Arm all* reports how many tracks are not connected.
  Recording is never blocked.
  ![Inputs and connection status](screenshots/inputs.png)

- The track list width is adjustable by dragging the grip in its header (double-click
  restores the default).
- **Names and formats as CSV**: menu, *Names (CSV) export / import...*. Columns: number,
  NMOS UUID (optional), name, group, format. The preview lists each row; faulty rows are
  reported and the rest is applied. A format can be changed only for tracks whose input is
  not connected (otherwise the row error "follows the connection") and is locked in show
  mode. Encoding and separator are `TODO_`.
- Level meters are vertical. A mono channel has one bar, multichannel tracks have narrow
  bars side by side. The meters always show the channels, not the monitoring downmix.
- Row height: menu, *View*, *Row height* (compact, normal, large).

## Editing

Editing is non-destructive. The **level** buttons (Group, Block, Channel) decide what
split, delete, move and gain act on. Hold **Alt** to switch to a single channel
temporarily. The status line names the current selection, for example "Group Audience
selected (3 tracks)".

![Selection with rubber band](screenshots/overview.png)

- **Select**: click selects a clip. **Shift** selects a range. **Ctrl** (Cmd on Mac) adds
  or removes single clips. Dragging on empty space in a track draws a selection rectangle
  over several tracks. **Esc** clears the selection.
- **Split** at the cursor (**C**), **Delete** (**Delete** or **Backspace**),
  **Duplicate** (**Ctrl/Cmd+D**), **Copy**, **Cut**, **Paste** (**Ctrl/Cmd+C, X, V**).
- **Move** by dragging. Drag a clip to another track: mono clips and single channels go to
  any mono track or into a free channel row of an unfolded block; whole block clips go to
  blocks of the same format (proposal). A channel that was pulled out can go back to its
  channel row. A refused drop leaves the clip where it was and says why.
  **Ctrl/Cmd while dragging copies.**
- Dragging at the left clip edge (trim handle) shows a hint.
- **Right-click** a clip: set to good or bad, split, duplicate, delete, gain, fade.
- Clips have no colour bar. A clip keeps its original colour when moved to another
  track. (The specification also describes a colour picker in the toolbar for selected
  clips; the prototype has no such control.)
- **Undo** and **redo** (buttons, **Ctrl/Cmd+Z**, **Ctrl/Cmd+Shift+Z**) cover editing only,
  not recordings. Depth and persistence are `TODO_`.
- **Snap**: the toolbar has a snap switch with a step size. The menu offers a short fade
  at cuts against clicks (0 to 50 ms).
- **Zoom**: buttons, slider, keys **1** and **2** (also **+** and **-**), **Ctrl/Cmd +
  mouse wheel**. **All** fits the whole session.
- **Cursor** group: **Keep centred** keeps the cursor in the middle while the timeline
  moves past (also usable in show mode). **Follow** makes the view follow the cursor during playback.
  Scrolling by hand pauses "keep centred"; a click resumes it.

### Editing while recording (edit mode)

In edit mode you can edit while recording. A click in the ruler sets the **cut cursor**
(its own colour), separate from the record head. Split, delete, move, trim, gain and
fades act at the cut cursor or on the selection. The record head keeps running, and the
clip being recorded is excluded until stop. Markers, arming and monitoring stay free.
In show mode editing during recording is locked.

## Range, loop, gain and fades

![Range handles](screenshots/overview.png)

- Dragging in the **ruler** marks a time **range**. Time range and loop are set only in
  the ruler.
- The range has a **gain handle** at the top centre (drag up and down; the mark shows for
  example "-1 dB") and **fade handles** in the top corners (drag for length; click for the
  curve: fast, linear, slow, smooth). Gain and fades act directly on the range without
  cutting.
- **Range** commands in the toolbar: **Mute**, **Cut**, **Delete**, **Normalize** (the
  peak level is simulated in the prototype).
- **Loop**: switching it on jumps to the loop start and plays. **Ctrl/Cmd+L** puts the
  loop over the range or the selected clips; with no selection it switches the loop on
  or off.

## Library and markers

The side panel can be collapsed, pinned and resized by dragging its edge. It is open at
the start and its state is remembered.

**Library tab**

- Sort by recording time (newest or oldest first), filter by group (chips), switch
  **Hide bad takes**.
- A take card shows name, note, start time, duration and track count. A take whose clips
  have different status shows "mixed (3 of 18 good)". The **good/bad** button sets all
  clips of the take.
- Unfold a card to see its groups and tracks.
- **Insert** puts the take at the cursor; you can also drag the card onto the timeline
  (edit mode). A take removed from the timeline stays in the library; undo brings it back.
- **x** deletes the take from the library after confirmation. This is final, and undo
  does not bring it back.

**Markers tab**

- **M** sets a marker at the cursor. Double-click renames. **Delete** removes a selected
  marker (edit mode only). Clicking a marker jumps there.

## Ring recording

Menu, **Ring recording...**

![Ring recording](screenshots/ring-recording.png)

- Switch ring recording on or off. The limit is either a time or a storage size; the unit
  (GB, h, min) stands right after the number, and the equivalent in the other unit follows
  in grey ("about 29 min" or "about 41 GB"). The derivation (armed channels, 48 kHz, bit
  depth, data rate) is shown below. The prototype also offers a bit depth choice
  (24 bit or 32 bit float) and a mock for free space.
- **Protect good takes** from being overwritten (separate switch).
- The limit applies to the whole recording. Data is written in segments of about
  10 minutes; the oldest whole segment is removed first.
- While recording, the dialog is display only; changes are possible after the stop. In
  show mode ring recording is locked.
- While a ring recording runs, the top bar shows **RING**, the time used against the limit
  and the time left (or "overwriting oldest").

## Export and project

### Export

Top bar, **Export...** (edit mode only).

![Export dialog](screenshots/export.png)

- **Scope**: whole session, selected tracks, or one group.
- **Time range**: whole range, **marker to marker**, free time range, the marked range, or
  **several sections between markers** at once. Files are named after the markers.
- The dialog lists the files that would be written. Mono and stereo become mono and stereo
  WAV, all other formats multichannel WAV; ambisonics names its format in the iXML block.
  Files over 4 GiB are noted as RF64.
- The export is a **copy**; the original stays complete.
- During a recording the export is allowed in edit mode: finished takes and the running
  take "up to now" (only what is already stored). It runs throttled at low priority and
  pauses when the write buffer is full; the recording has priority.
- In the prototype the button reads "Start export (simulation)" and no file is written.

### Project

Menu, **Project export / import...** (not while recording; edit mode only).

- Export as readable, versioned **JSON**, or as **ZIP** (`project.json` plus `audio/` with a
  silent placeholder WAV per track in the prototype). Copy the text or download the file.
- Import accepts JSON or ZIP, checks it first (**Check**) and then replaces groups,
  tracks, clips, takes and markers of the project and resets the undo history.

## Monitoring

![Monitoring](screenshots/monitoring.png)

- The **headphone button** on a track, group or channel adds it to the monitor mix. There
  is only channel selection; level and pan per channel are done by the mixer.
- The status bar shows "Monitoring: 3 channels"; click it to open the monitoring panel.
  It lists the selected channels and the downmix. Source: **Live input** or **Recording**.
- From 3.0 up, channels are mixed to stereo for listening (BS.775: centre and surrounds
  -3 dB, heights -6 dB, LFE omitted). This is for monitoring only; the recording stays
  discrete and the meters show the channels. The panel shows the coefficient per channel.
- A clip LED per channel; click to reset it.
- **The prototype does not play sound.** Monitoring stands at "not active yet (preview)".
  The menu has a test selection, clearly labelled **Test**: "ready", "stream not there yet
  (WHEP 404)", "server not reachable (WHEP 503)".
- **Display delay**: menu, *Display delay (monitoring)*. Mode **Automatic** (default),
  **On** or **Off**, and a value in ms (default 100). Cursor and meters fall behind by that
  amount; only the display changes. Leave it off when you listen through the MXL mixer.

## Keyboard shortcuts and learn mode

### Shortcuts

![Shortcuts](screenshots/shortcuts.png)

Menu, **Keyboard shortcuts...** lists all actions. Click **Change** and press the new key.
Conflicts are reported and nothing changes. Export and import as JSON, and **Restore
defaults**.

| Action | Default |
|---|---|
| Play / stop | Space |
| Record | R |
| Split at cursor | C |
| Delete selection | Delete (also Backspace) |
| Set marker | M |
| Zoom in / out | 2 / 1 (also + and -) |
| To start | Home |
| Loop from time selection | Ctrl/Cmd+L |
| Duplicate | Ctrl/Cmd+D |
| Copy, cut, paste | Ctrl/Cmd+C, X, V |
| Undo | Ctrl/Cmd+Z |
| Redo | Ctrl/Cmd+Shift+Z (also Ctrl/Cmd+Y) |

Fixed keys (not changeable): **Esc** clears the selection, **Alt** (hold) switches to a
single channel, **Ctrl/Cmd + mouse wheel** zooms, **Delete** with a marker selected deletes
the marker. Shortcuts are stored in the browser in the prototype; where they will be
stored later is `TODO_`.

### Learn mode

Top bar, **Learn** (edit mode only).

1. Switch learn mode on. A bar appears under the top bar.
2. Click a control (highlighted), for example the arm button of a group.
3. Press a key, or a MIDI button if the browser supports Web MIDI (MIDI needs to be
   enabled in the dialog).

Double assignments are reported. Menu, **Learn / assignments...** lists the assignments;
you can change or delete them, and export or import them as JSON. Using an assignment in
show mode works in the prototype; assigning does not.

## Edit mode and show mode

Use the mode switch in the top bar. Switching back to edit mode asks for confirmation.

![Show mode](screenshots/show-mode.png)

In **show mode** a banner appears and what could endanger a recording is locked: format,
groups, routing (input connection), cut, move, delete take, delete marker, ring recording, auto-take, export,
learn and assignments. Locked controls say "Locked in show mode". Still free: record,
stop, play, set marker, arm, pass-through, monitoring, meters, library sorting and
**Keep centred**.

## Language, theme and other settings

Menu (three-line button):

- **Language**: German or English (default German). Takes effect at once, including
  dialogs.
- **Appearance**: dark, light, or automatic by system.
- **Row height**: compact, normal, large.
- **Fade at cuts**: 0, 2, 5, 10 or 50 ms.
- **Open source notices...** shows third-party licenses.

Settings of the UI are remembered in the browser in the prototype. Whether and where they
will be persisted later (project, `STATE_DIR`, browser) is `TODO_`.
