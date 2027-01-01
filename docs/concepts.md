# Concepts

Terms used throughout aRec. The normative definitions are in sections 2 to 10 of the
[specification](../SPECIFICATION.md) (German).

## Group, track, channel

| Term | Meaning |
|---|---|
| **Group** | An ordering group of tracks, for example *Audience*, *Playback*, *Drums*. A track is placed into a group by dragging. Group and track each have their own colour. |
| **Track** | A mono channel or a multichannel **block**. Every track has one NMOS receiver (recording input, an [input slot](#input-slots-without-a-fixed-track-width)) and one NMOS sender (playback output). |
| **Block** | A track with more than one channel (stereo, 5.1, and so on). Only blocks can be unfolded. Mono tracks have no fold arrow. |
| **Channel** | One channel of an unfolded block. |

Up to 64 channels in total. Input and output are float32, 48 kHz, planar ring buffers (MXL).

Editing works on three **levels**: group, block and channel.

- Group: an action affects all clips of the group that belong to the same take (proposal).
- Block: an action affects all channels of the block.
- Channel: an action affects a single channel. Holding **Alt** switches to channel level
  temporarily.

## Formats

The format of a track follows from its connection (the channel count of the connected
flow). The manual choice in the UI applies only to tracks whose input slot is not connected. The order below is used for display, monitoring, CSV and
export.

| Format | Channels | Order |
|---|---|---|
| Mono | 1 | M |
| Stereo | 2 | L R |
| 3.0 | 3 | L R C |
| 4.0 Quadro | 4 | L R Ls Rs |
| 4.0 Ambisonics (first order) | 4 | W Y Z X (AmbiX, SN3D) |
| 5.1 | 6 | L R C LFE Ls Rs (WAV order) |
| 7.1 | 8 | L R C LFE Lss Rss Lrs Rrs (WAV order) |
| 5.1.4 | 10 | `TODO_` order of the four height channels |
| 7.1.4 | 12 | `TODO_` order of the four height channels |

- **7.1** has side surrounds (Lss, Rss) and rear surrounds (Lrs, Rrs).
- **Quadro** is four channels L R Ls Rs.
- **Ambisonics** (first order) is one block of four channels in AmbiX order with SN3D
  normalisation. The export names the format in the iXML block (field names: `TODO_`).
  How Ambisonics is downmixed for monitoring is not decided (`TODO_`).

Internally every channel is written as its own mono file, also for multichannel blocks.
The container format of the raw files is `TODO_`. Multichannel files only appear at
export (BWF and RF64 WAV).

## Input slots without a fixed track width

Proposal by Jan (31 Dec 2026), specification section 3.6. Every track created with
*Create track* is an **input slot**: a new NMOS receiver, registered at creation and removed
when the track is deleted. There is no fixed number of slots and no setting for it (technical
upper limit `TODO_`). Each receiver has no fixed channel count (audio, float32, 48 kHz, 1 to 64 channels). You route anything
to a slot; the recorder reads the channel count of the connected flow and sets up the
track format and width accordingly. This saves configuration time. The MXL audio mixer
already works this way; how it reports this in NMOS is unknown (`TODO_`: check in the AMX
implementation and adopt).

| Channels | Format |
|---|---|
| 1 | Mono |
| 2 | Stereo |
| 3 | 3.0 |
| 4 | 4.0 Quadro |
| 6 | 5.1 |
| 8 | 7.1 |
| 10 | 5.1.4 |
| 12 | 7.1.4 |
| other N | block "N ch" without surround meaning (channels are single, mono files) |

- Ambisonics is never detected; it can only be chosen by hand.
- Not connected: the slot is empty and the track shows "nothing connected".
- The UI shows three states per track (in the prototype as a dot in the track header): "nothing connected" (IS-05 not active),
  "connected" (sender known), and separately "signal" or "connected, but no signal" (level
  below a threshold for some time; threshold and duration `TODO_`). An armed track without a
  connection is clearly marked, and *Arm all* reports the number of unconnected tracks.
  Recording is never blocked by this. Name of the metric and API state per track: `TODO_`.
- The name is taken from the label of the connected sender (or flow), only as long as the
  user has not set a name. Channel names from the flow: `TODO_`.
- The connection can only be changed in edit mode and only while the track is neither
  armed nor recording. It is locked in show mode.
- If the source disappears during a recording, the recording goes on; the gap (silence) is
  counted and reported, never guessed.
- The track format follows the current connection; clips keep their own format
  (proposal). Manual format choice and the CSV column *format* apply to unconnected slots
  only.
- The sum of all connected channels is at most 64 (this limit is not a limit on the number of slots); a connection beyond that is rejected
  (details `TODO_`).
- Slot IDs derive from `NMOS_SEED`, are created once when the track is created and never depend on the position. How a receiver is added or removed at runtime in IS-04 and whether connections are released cleanly: `TODO_`. The receiver label scheme is
  `TODO_` (proposal `<Recorder> Input N`). The platform connects by label, so a new scheme is
  a breaking change.

## Takes and clips

- A **take** is one recording run. After stopping, the take dialog offers keep, bad take
  or delete (delete asks for confirmation). The name is pre-filled from the last take, with
  the number at the end counted up. A note, if given, becomes the marker text.
- A **clip** is a piece of a take on one track in the timeline. Editing is
  **non-destructive**: cut, move, trim, gain and fades are entries in an edit list. The
  source data is never changed.
- Every clip has a status **good** or **bad**. The take status is the default, the clip
  status overrides it. A take whose clips differ shows "mixed (3 of 18 good)" in the
  library. "Hide bad takes" hides only takes whose clips are all bad.
- Undo and redo apply to editing only, never to recordings.

## Library

The library lists takes, sorted by recording time, with a filter by group and good/bad
status. A take removed from the timeline stays in the library and can be brought back with
undo. A take can be put on the timeline by dragging it or at the cursor position. Deleting
from the library is final (with confirmation); there is no trash.

## Markers

Markers can be set, renamed and deleted. They are also the boundaries for export
(marker to marker). In show mode, setting markers stays possible but deleting is locked.

## Edit mode and show mode

| | Edit mode | Show mode |
|---|---|---|
| Purpose | Prepare, cut, configure. Default (proposal) | Live operation |
| Record, stop, play | yes | yes |
| Arm, monitoring, set markers, pass-through | yes | yes |
| Editing (cut, move, gain), export, format change, CSV format import, changing an input connection | yes | locked |
| Ring recording, delete markers, learn and assign functions | yes | locked |
| Editing while recording | yes, with a separate cut cursor | locked |

The current mode is exposed as the metric `mxl_recorder_mode`. The full list of locks in
show mode is still open (`TODO_` in specification section 10).

## Ring recording

An optional mode (off by default, locked in show mode) in which the recording keeps only
the last window. The limit is a time or an amount of storage; the other value is computed
live from the armed channels, sample rate and bit depth. Data is written in segments of
about 10 minutes and the oldest whole segment is deleted first. Takes marked good can be
protected from overwriting (separate switch, default on, proposal). The UI must show
clearly that ring recording runs and how much time is left.

## Monitoring and downmix

**Monitoring** (German UI: "Mithören", with a headphone symbol) lets you listen in the
browser over WebRTC. It is only a listening path. It is not used for recording, a virtual
sound check, level display or control.

- One monitor mix **per session**, with channel selection only (headphone button on a
  channel, block or track). There is no level and no pan per channel; that is done by the
  audio mixer.
- Several selected single channels go as a mono sum to both ears (power sum, proposal).
- From 3.0 upwards a block is mixed down to stereo for listening, following ITU-R BS.775:
  centre and surrounds -3 dB, height channels -6 dB, LFE omitted. A soft limiter acts on
  the listening branch only.
- The **recording stays discrete**. The downmix changes neither recording, files nor
  export. The meters show the channels, not the downmix.
- The downmix can be described as a preset in the format of the MXL audio mixer (format:
  `TODO_`), with gain per entry from -inf to +24 dB.

## Pass-through

On an **armed** track the input is passed through to the **sender of that track**
(default on). During playback the sender carries the recorded audio, not the input. It is
a per-track switch and can be operated in show mode. The pass-through path must not
disturb the recording.

## Display delay

Listening over WebRTC arrives roughly 80 to 150 ms later than what the UI shows. The
**display delay** lets the display (playback cursor, meters, clip LED) fall back by that
amount so that picture and sound match.

- Modes: **Automatic** (default; switches on while a headphone monitor is active),
  **On**, **Off**. Remembered per browser.
- The value is adjustable in ms; default 100 ms (proposal).
- It affects the **display only**, never recording, editing or outputs. Splitting and
  setting markers use the real position.
- When listening through the MXL mixer, no headphone is active in the recorder, so the
  display runs without delay.
- This is different from the per-channel delay compensation in specification section 3.5,
  which is only a proposal and not implemented or shown in the UI.

## Timecode

The recorder has a timecode receiver. LTC is implemented first (milestone 9); other
sources and frame rate handling are `TODO_`. The **clock** is the sample index on the
platform clock; positions of clips, markers and timecode refer to it.
