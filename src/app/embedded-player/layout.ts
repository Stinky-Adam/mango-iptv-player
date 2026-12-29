/** Fractions of the window. Matches `Area` in src-tauri/src/video_area.rs */
export interface Area {
  x: number;
  y: number;
  width: number;
  height: number;
  /** Lies on top of the other video. */
  front: boolean;
}

/** How the videos of Multiview share the window. */
export type Layout =
  /** Two of them. */
  | { kind: "columns" | "rows"; split: number }
  /** The second video is small and lies on top of the first. `size` is its width. */
  | { kind: "inset"; x: number; y: number; size: number }
  /** Three or four: the first is large, at this side. `split` is its share. */
  | { kind: "main"; side: Side; split: number }
  /** Four, with the middle at this spot. */
  | { kind: "grid"; x: number; y: number };

type Side = "left" | "right" | "top" | "bottom";

export interface NamedLayout {
  name: string;
  layout: Layout;
}

export const FULL: Area = { x: 0, y: 0, width: 1, height: 1, front: true };

/** What the TV guide leaves. Matches `.beside-video` in guide-panel.component.css */
export const BESIDE_GUIDE: Area = { ...FULL, width: 0.76 };

/** Width divided by height of TV pictures, so small videos need no black bars. */
export const TV_SHAPE = 16 / 9;
const MINI_GAP = 20;
const MINI_WIDTHS = { min: 240, max: 460, share: 0.3 };
/** How much of the window it can fill when the user makes it larger, so there is still something to browse. */
const MINI_MOST = { width: 0.7, height: 0.6 };

const MIN_SPLIT = 0.15;
const MIN_INSET = 0.15;
const MAX_INSET = 0.7;
const INSET = 0.32;
/** Keeps the small video clear of the large one's buttons. */
const LOW = 0.13;
const HIGH = 1 - INSET - LOW;
const NEAR = 0.02;
const FAR = 1 - INSET - NEAR;

/** How many can be open at once. */
export const MOST = 4;

const BESIDE: { name: string; side: Side }[] = [
  { name: "Big one on the left", side: "left" },
  { name: "Big one on the right", side: "right" },
  { name: "Big one at the top", side: "top" },
  { name: "Big one at the bottom", side: "bottom" },
];
const withMain = (split: number): NamedLayout[] =>
  BESIDE.map(({ name, side }) => ({ name, layout: { kind: "main", side, split } }));

const FOR_TWO: NamedLayout[] = [
  { name: "Side by side", layout: { kind: "columns", split: 0.5 } },
  { name: "Left one bigger", layout: { kind: "columns", split: 0.7 } },
  { name: "Right one bigger", layout: { kind: "columns", split: 0.3 } },
  { name: "One above the other", layout: { kind: "rows", split: 0.5 } },
  { name: "Top one bigger", layout: { kind: "rows", split: 0.7 } },
  { name: "Bottom one bigger", layout: { kind: "rows", split: 0.3 } },
  { name: "Small one bottom right", layout: { kind: "inset", x: FAR, y: HIGH, size: INSET } },
  { name: "Small one bottom left", layout: { kind: "inset", x: NEAR, y: HIGH, size: INSET } },
  { name: "Small one top right", layout: { kind: "inset", x: FAR, y: LOW, size: INSET } },
  { name: "Small one top left", layout: { kind: "inset", x: NEAR, y: LOW, size: INSET } },
];

/** For this many videos. Each starts with the first one. */
export const LAYOUTS: Record<number, NamedLayout[]> = {
  2: FOR_TWO,
  3: withMain(2 / 3),
  4: [{ name: "All the same size", layout: { kind: "grid", x: 0.5, y: 0.5 } }, ...withMain(0.75)],
};

/** Without Multiview, and what that starts with. */
export const EVEN = FOR_TWO[0].layout;

/** The one that looks most like it for this many. */
export function fitLayout(layout: Layout, count: number): Layout {
  if (count < 2) return EVEN;
  const { kind } = layout;
  const forTwo = kind === "columns" || kind === "rows" || kind === "inset";
  if (count > 2) return forTwo || (kind === "grid" && count !== 4) ? LAYOUTS[count][0].layout : layout;
  if (kind !== "main") return forTwo ? layout : EVEN;
  const first = layout.side === "left" || layout.side === "top";
  const across = layout.side === "left" || layout.side === "right";
  return { kind: across ? "columns" : "rows", split: first ? layout.split : 1 - layout.split };
}

const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value));

/** In pixels, from what the user chose, if anything. */
export function getMiniWidth(chosen?: number): number {
  const { min, max, share } = MINI_WIDTHS;
  const most = Math.min(innerWidth * MINI_MOST.width, innerHeight * MINI_MOST.height * TV_SHAPE);
  return Math.round(clamp(chosen ?? clamp(innerWidth * share, min, max), min, Math.max(min, most)));
}

/** What the page keeps free for it at the bottom. */
export function getMiniRoom(width: number): number {
  return Math.round(width / TV_SHAPE) + 2 * MINI_GAP;
}

/** The mini player: in the bottom right corner, in the shape of a TV. */
export function getMiniArea(width: number): Area {
  const height = width / TV_SHAPE;
  return {
    x: (innerWidth - width - MINI_GAP) / innerWidth,
    y: (innerHeight - height - MINI_GAP) / innerHeight,
    width: width / innerWidth,
    height: height / innerHeight,
    front: true,
  };
}

/** Height of a TV shaped video as a fraction of the window, from its width as one. */
function getHeight(width: number, windowShape = innerWidth / innerHeight): number {
  return (width * windowShape) / TV_SHAPE;
}

/** Where each of them goes. */
export function getAreas(layout: Layout, count: number, windowShape?: number): Area[] {
  const whole = { ...FULL, front: false };
  switch (layout.kind) {
    case "inset": {
      const { x, y, size } = layout;
      const height = getHeight(size, windowShape);
      const top = Math.max(0, Math.min(y, 1 - height));
      return [whole, { x, y: top, width: size, height, front: true }];
    }
    case "columns":
      return [{ ...whole, width: layout.split }, { ...whole, x: layout.split, width: 1 - layout.split }];
    case "rows":
      return [{ ...whole, height: layout.split }, { ...whole, y: layout.split, height: 1 - layout.split }];
    case "grid": {
      const { x, y } = layout;
      const [left, right] = [{ x: 0, width: x }, { x, width: 1 - x }];
      const [top, bottom] = [{ y: 0, height: y }, { y, height: 1 - y }];
      return [{ ...left, ...top }, { ...right, ...top }, { ...left, ...bottom }, { ...right, ...bottom }].map((area) => ({ ...whole, ...area }));
    }
    case "main": {
      const { side, split } = layout;
      const first = side === "left" || side === "top";
      const across = side === "left" || side === "right";
      const small = 1 / (count - 1);
      const place = (start: number, size: number, from: number, length: number): Area =>
        across ? { ...whole, x: start, width: size, y: from, height: length } : { ...whole, y: start, height: size, x: from, width: length };
      const others = Array.from({ length: count - 1 }, (_, i) => place(first ? split : 0, 1 - split, i * small, small));
      return [place(first ? 0 : 1 - split, split, 0, 1), ...others];
    }
  }
}

/** The same, but for a small drawing of the layout. */
export function getPreview({ layout }: NamedLayout, count: number): Area[] {
  return getAreas(layout, count, TV_SHAPE);
}

/** A line between videos, that can be dragged. */
export interface Line {
  /** Upright, between what is left and right of it. */
  upright: boolean;
  /** How far from the left or the top. */
  at: number;
}

export function getLines(layout: Layout): Line[] {
  switch (layout.kind) {
    case "inset":
      return [];
    case "grid":
      return [{ upright: true, at: layout.x }, { upright: false, at: layout.y }];
    case "main": {
      const first = layout.side === "left" || layout.side === "top";
      return [{ upright: layout.side === "left" || layout.side === "right", at: first ? layout.split : 1 - layout.split }];
    }
    default:
      return [{ upright: layout.kind === "columns", at: layout.split }];
  }
}

export function moveLine(layout: Layout, { upright }: Line, to: number): Layout {
  const at = clamp(to, MIN_SPLIT, 1 - MIN_SPLIT);
  switch (layout.kind) {
    case "inset":
      return layout;
    case "grid":
      return upright ? { ...layout, x: at } : { ...layout, y: at };
    case "main":
      return { ...layout, split: layout.side === "left" || layout.side === "top" ? at : 1 - at };
    default:
      return { ...layout, split: at };
  }
}

/** Where `inner` ends up when the whole layout is shrunk into `outer`. */
export function within(outer: Area, inner: Area): Area {
  return {
    x: outer.x + inner.x * outer.width,
    y: outer.y + inner.y * outer.height,
    width: inner.width * outer.width,
    height: inner.height * outer.height,
    front: inner.front,
  };
}

/** A clip-path that leaves out `inner`, for something that fills `outer`. */
export function getHole(inner: Area, outer: Area = FULL): string {
  const left = (inner.x - outer.x) / outer.width;
  const top = (inner.y - outer.y) / outer.height;
  const right = left + inner.width / outer.width;
  const bottom = top + inner.height / outer.height;
  const [l, t, r, b] = [left, top, right, bottom].map((v) => `${v * 100}%`);
  return `polygon(evenodd, 0 0, 100% 0, 100% 100%, 0 100%, 0 0, ${l} ${t}, ${r} ${t}, ${r} ${b}, ${l} ${b}, ${l} ${t})`;
}

/** Moves the small video by fractions of the window. */
export function moveInset(layout: Layout, dx: number, dy: number): Layout {
  if (layout.kind !== "inset") return layout;
  const [, { y, width, height }] = getAreas(layout, 2);
  return {
    ...layout,
    x: clamp(layout.x + dx, 0, 1 - width),
    y: clamp(y + dy, 0, Math.max(0, 1 - height)),
  };
}

/** Resizes the small video by one of its corners. The opposite corner stays where it is. */
export function resizeInset(layout: Layout, corner: Corner, dx: number, dy: number): Layout {
  if (layout.kind !== "inset") return layout;
  const [, { x, y, width, height }] = getAreas(layout, 2);
  /** How much width goes with a bit of height. */
  const slope = 1 / getHeight(1);
  const wider = corner.right ? dx : -dx;
  const taller = (corner.bottom ? dy : -dy) * slope;
  const room = Math.min(
    corner.right ? 1 - x : x + width,
    (corner.bottom ? 1 - y : y + height) * slope,
  );
  const grown = width + (Math.abs(wider) > Math.abs(taller) ? wider : taller);
  const size = clamp(grown, MIN_INSET, Math.min(MAX_INSET, room));
  return {
    kind: "inset",
    size,
    x: corner.right ? x : x + width - size,
    y: corner.bottom ? y : y + height - getHeight(size),
  };
}

export interface Corner {
  right: boolean;
  bottom: boolean;
}

export const CORNERS: Corner[] = [
  { right: false, bottom: false },
  { right: true, bottom: false },
  { right: false, bottom: true },
  { right: true, bottom: true },
];

/** How much wider the mini player gets when its top left corner moves this much, in fractions of the window. */
export function getMiniGrowth(dx: number, dy: number): number {
  const wider = -dx * innerWidth;
  const taller = -dy * innerHeight * TV_SHAPE;
  return Math.abs(wider) > Math.abs(taller) ? wider : taller;
}

/** Follows the pointer until it is let go. Movement is in fractions of the window. */
export function followPointer(
  event: PointerEvent,
  onMove: (dx: number, dy: number) => void,
  /** Not when something else took the pointer away. */
  onDrop?: () => void,
  onEnd?: () => void,
) {
  const target = event.currentTarget as HTMLElement;
  const move = (e: PointerEvent) =>
    onMove((e.clientX - event.clientX) / innerWidth, (e.clientY - event.clientY) / innerHeight);
  const end = (e: PointerEvent) => {
    if (e.type === "pointerup") onDrop?.();
    onEnd?.();
    target.removeEventListener("pointermove", move);
    target.removeEventListener("pointerup", end);
    target.removeEventListener("pointercancel", end);
  };
  target.setPointerCapture(event.pointerId);
  target.addEventListener("pointermove", move);
  target.addEventListener("pointerup", end);
  target.addEventListener("pointercancel", end);
}
