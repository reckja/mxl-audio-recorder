// Vendored from ouestlabs/audio-ui (https://github.com/ouestlabs/audio-ui), MIT License,
// Copyright (c) 2025 Ouest Labs. Registry item "timeline-react", file "reads.ts" (style ui-sdk-maia, clone of 2026-12-30, commit f6376bb).
// Copied unmodified unless a MODIFIED note follows. Full license text: THIRD_PARTY_LICENSES/audio-ui-LICENSE.txt
import { selects } from "@ui-sdk/core";
import type { TimelineApi, TimelineState } from "./core";

/** What a timeline holds many of, each with a controller of its own. */
type Held = "clip" | "mark" | "region" | "track";

/** The name the changes of one of them are counted under, in the state's `parts`. */
export const changesOf = (held: Held, name: string) => `${held} ${name}`;

/** What each step of a zoom and a scroll moves: written straight to the elements, so a part reads none of it. */
const VIEW_MOVES = { camera: [], frame: [], range: [], zoom: [] } as const;

/** What a part of one of them hears: the changes of its own, whatever else the timeline holds. */
export const readsIts = <Kind extends Held>(held: Kind) =>
  selects<TimelineState, TimelineApi, Record<Kind, string>>({
    ...VIEW_MOVES,
    parts: ({ props }) => [changesOf(held, props[held])],
  });

/** What a part of none of them hears: a clip dragged says nothing to a ruler. */
export const readsNone = selects<TimelineState, TimelineApi, object>({
  ...VIEW_MOVES,
  parts: [],
});

/** What a part that shows the window hears, as the scrollbar's: each step of a zoom and a scroll too. */
export const readsView = selects<TimelineState, TimelineApi, object>({
  parts: [],
});