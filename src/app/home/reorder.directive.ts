import { Directive, ElementRef, EventEmitter, Input, NgZone, OnDestroy, OnInit, Output } from "@angular/core";
import { getPage } from "../utils";

/** Further than this it's a drag, not a click. */
const STARTS_AFTER_PX = 6;
const SLIDE_MS = 190;
/** This close to the top or bottom, the page scrolls along. */
const SCROLL_ZONE_PX = 90;
const SCROLL_SPEED = 16;
/** What the EPG places its programmes with. The copy isn't inside it, so it needs them itself. */
const KEPT_STYLES = ["--view", "--line"];

interface Drag {
  item: HTMLElement;
  /** Follows the pointer. */
  copy: HTMLElement;
  startX: number;
  startY: number;
  x: number;
  y: number;
  moved: boolean;
  frame: number;
}

/**
 * Lets the children of a grid or list be dragged into another order, also in a pop-up. The rest makes room while dragging.
 * When a part of them has `data-grip`, they can only be dragged by that part.
 */
@Directive({ selector: "[appReorder]" })
export class ReorderDirective implements OnInit, OnDestroy {
  /** Whether it's allowed now. */
  @Input() appReorder = false;
  /** Has to move the item in the list straight away. */
  @Output() move = new EventEmitter<{ from: number; to: number }>();
  /** Let go in another place. */
  @Output() dropped = new EventEmitter<void>();
  /** Stopped with Esc, so everything has to go back. */
  @Output() cancelled = new EventEmitter<void>();
  private pressed?: { item: HTMLElement; x: number; y: number };
  private drag?: Drag;

  constructor(
    private element: ElementRef<HTMLElement>,
    private zone: NgZone,
  ) {}

  ngOnInit() {
    // The mouse moves far too often to refresh the page each time.
    this.zone.runOutsideAngular(() => this.element.nativeElement.addEventListener("pointerdown", this.onDown));
  }

  ngOnDestroy() {
    this.element.nativeElement.removeEventListener("pointerdown", this.onDown);
    this.finish();
  }

  private get items() {
    return Array.from(this.element.nativeElement.children) as HTMLElement[];
  }

  private onDown = (event: PointerEvent) => {
    const target = event.target as HTMLElement;
    if (!this.appReorder || event.button !== 0) return;
    const item = this.items.find((x) => x.contains(target));
    if (!item) return;
    const grip = item.querySelector("[data-grip]");
    if (grip ? !grip.contains(target) : target.closest("button")) return;
    this.pressed = { item, x: event.clientX, y: event.clientY };
    window.addEventListener("pointermove", this.onMove);
    window.addEventListener("pointerup", this.onUp);
    window.addEventListener("pointercancel", this.onCancel);
    window.addEventListener("blur", this.onCancel);
    window.addEventListener("keydown", this.onKey, true);
  };

  private onMove = (event: PointerEvent) => {
    const { pressed } = this;
    if (!pressed) return;
    // Let go where the page didn't see it
    if (!(event.buttons & 1)) {
      this.onUp();
      return;
    }
    if (!this.drag) {
      if (Math.hypot(event.clientX - pressed.x, event.clientY - pressed.y) < STARTS_AFTER_PX) return;
      this.start(pressed);
    }
    const drag = this.drag!;
    drag.x = event.clientX;
    drag.y = event.clientY;
    this.follow(drag);
  };

  private start({ item, x, y }: { item: HTMLElement; x: number; y: number }) {
    const { left, top, width, height } = item.getBoundingClientRect();
    const copy = item.cloneNode(true) as HTMLElement;
    copy.classList.add("reorder-copy");
    Object.assign(copy.style, { left: `${left}px`, top: `${top}px`, width: `${width}px`, height: `${height}px` });
    const style = getComputedStyle(item);
    KEPT_STYLES.forEach((x) => copy.style.setProperty(x, style.getPropertyValue(x)));
    document.body.append(copy);
    document.body.classList.add("reordering");
    item.classList.add("reorder-place");
    this.drag = { item, copy, startX: x, startY: y, x, y, moved: false, frame: 0 };
    this.scroll();
  }

  private follow(drag: Drag) {
    drag.copy.style.transform = `translate(${drag.x - drag.startX}px, ${drag.y - drag.startY}px) scale(1.03)`;
    const items = this.items;
    const from = items.indexOf(drag.item);
    const to = this.findPlace(items, drag);
    if (from === -1 || to === -1 || from === to) return;
    drag.moved = true;
    const before = new Map(items.map((x) => [x, [x.offsetLeft, x.offsetTop]]));
    this.zone.run(() => this.move.emit({ from, to }));
    this.slide(before);
  }

  /** Looks at where things belong, not at where they are while sliding. */
  private findPlace(items: HTMLElement[], { x, y }: Drag): number {
    const parent = items[0]?.offsetParent?.getBoundingClientRect();
    if (!parent) return -1;
    const [left, top] = [x - parent.left, y - parent.top];
    return items.findIndex(
      (item) =>
        left >= item.offsetLeft &&
        left <= item.offsetLeft + item.offsetWidth &&
        top >= item.offsetTop &&
        top <= item.offsetTop + item.offsetHeight,
    );
  }

  private slide(before: Map<HTMLElement, number[]>) {
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    for (const [item, [left, top]] of before) {
      const [dx, dy] = [left - item.offsetLeft, top - item.offsetTop];
      if (dx === 0 && dy === 0) continue;
      item.animate([{ transform: `translate(${dx}px, ${dy}px)` }, { transform: "none" }], {
        duration: SLIDE_MS,
        easing: "ease-out",
      });
    }
  }

  private scroll = () => {
    const { drag } = this;
    if (!drag) return;
    const page = this.element.nativeElement.closest<HTMLElement>(".modal-body") ?? getPage();
    const { top, bottom, height } = page.getBoundingClientRect();
    // Not all of a low pop-up.
    const zone = Math.min(SCROLL_ZONE_PX, height / 5);
    const above = top + zone - drag.y;
    const below = drag.y - (bottom - zone);
    const closeness = Math.min(1, Math.max(above, below, 0) / zone);
    if (closeness > 0) {
      const was = page.scrollTop;
      page.scrollTop += (above > 0 ? -1 : 1) * Math.ceil(closeness * SCROLL_SPEED);
      if (page.scrollTop !== was) this.follow(drag);
    }
    drag.frame = requestAnimationFrame(this.scroll);
  };

  private onUp = () => {
    const { drag } = this;
    this.finish();
    if (!drag) return;
    // Letting go also counts as a click, which would open the channel.
    const ignore = (event: Event) => event.stopPropagation();
    window.addEventListener("click", ignore, { capture: true, once: true });
    setTimeout(() => window.removeEventListener("click", ignore, true));
    if (drag.moved) this.zone.run(() => this.dropped.emit());
  };

  private onCancel = () => {
    const { drag } = this;
    this.finish();
    if (drag?.moved) this.zone.run(() => this.cancelled.emit());
  };

  private onKey = (event: KeyboardEvent) => {
    if (event.key !== "Escape" || !this.drag) return;
    event.preventDefault();
    event.stopPropagation();
    this.onCancel();
  };

  private finish() {
    window.removeEventListener("pointermove", this.onMove);
    window.removeEventListener("pointerup", this.onUp);
    window.removeEventListener("pointercancel", this.onCancel);
    window.removeEventListener("blur", this.onCancel);
    window.removeEventListener("keydown", this.onKey, true);
    if (this.drag) {
      cancelAnimationFrame(this.drag.frame);
      this.drag.copy.remove();
      this.drag.item.classList.remove("reorder-place");
      document.body.classList.remove("reordering");
    }
    this.pressed = this.drag = undefined;
  }
}
