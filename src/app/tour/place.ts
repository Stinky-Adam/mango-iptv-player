interface Size {
  width: number;
  height: number;
}

export interface Rect extends Size {
  left: number;
  top: number;
}

/** Between the box of text and what it explains, and the edge of the window. */
const GAP = 14;
const EDGE = 12;

/** Next to it if that fits, or else below or above it. Always inside the window. */
export function placeCard(target: Rect, card: Size, window: Size): { left: number; top: number } {
  const clamp = (value: number, size: number, room: number) => Math.max(EDGE, Math.min(value, room - size - EDGE));
  const right = target.left + target.width + GAP;
  const below = target.top + target.height + GAP;
  // The menu is at the left. What is at the top of the page has more room below it.
  const inMenu = target.left + target.width / 2 < window.width / 4;
  if (inMenu && right + card.width + EDGE <= window.width) {
    return { left: right, top: clamp(target.top, card.height, window.height) };
  }
  const left = clamp(target.left + target.width / 2 - card.width / 2, card.width, window.width);
  if (below + card.height + EDGE <= window.height) return { left, top: below };
  return { left, top: clamp(target.top - GAP - card.height, card.height, window.height) };
}
