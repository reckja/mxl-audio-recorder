// Vendored from ouestlabs/audio-ui (https://github.com/ouestlabs/audio-ui), MIT License,
// Copyright (c) 2025 Ouest Labs. Registry item "timeline-react", file "locators.ts" (style ui-sdk-maia, clone of 2026-12-30, commit f6376bb).
// Copied unmodified unless a MODIFIED note follows. Full license text: THIRD_PARTY_LICENSES/audio-ui-LICENSE.txt
export function adjacentPoint(
  points: readonly number[],
  from: number,
  direction: 1 | -1
): number | null {
  let found: number | null = null;
  for (const point of points) {
    if (
      (direction === 1 ? point > from : point < from) &&
      (found === null || (direction === 1 ? point < found : point > found))
    ) {
      found = point;
    }
  }
  return found;
}