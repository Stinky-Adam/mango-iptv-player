import { AfterViewInit, Component, ElementRef, NgZone, OnDestroy, ViewChild } from "@angular/core";
import { getPage } from "../utils";
import { placeCard, Rect } from "./place";
import { TOUR, TourService } from "./tour.service";

/** Around what is explained. */
const MARGIN = 6;
/** For what isn't on the page after this long, such as a button that was left out. */
const GIVE_UP_AFTER_MS = 4000;

/** Makes everything darker except what is explained, with a box of text next to it. */
@Component({
  selector: "app-tour",
  templateUrl: "./tour.component.html",
  styleUrl: "./tour.component.css",
})
export class TourComponent implements AfterViewInit, OnDestroy {
  @ViewChild("light") light!: ElementRef<HTMLElement>;
  @ViewChild("card") card!: ElementRef<HTMLElement>;
  @ViewChild("nextButton") nextButton!: ElementRef<HTMLElement>;
  readonly steps = TOUR;
  private frame = 0;
  /** The step that is on the screen, and since when it's looked for. */
  private shown?: number;
  private looking?: number;
  private since = 0;
  private placed = "";

  constructor(
    public tour: TourService,
    private zone: NgZone,
  ) {}

  get isLast(): boolean {
    return this.tour.index === TOUR.length - 1;
  }

  ngAfterViewInit() {
    getPage().inert = true;
    window.addEventListener("keydown", this.onKeyDown, true);
    this.zone.runOutsideAngular(() => this.follow());
  }

  ngOnDestroy() {
    getPage().inert = false;
    // In a low window the menu was moved to show what is at the bottom of it.
    document.querySelector("app-sidebar")?.scrollTo({ top: 0 });
    window.removeEventListener("keydown", this.onKeyDown, true);
    cancelAnimationFrame(this.frame);
  }

  /** The page is still loading below it, so what is explained can move. */
  private follow = () => {
    this.frame = requestAnimationFrame(this.follow);
    const { step, index } = this.tour;
    if (!step) return;
    if (this.looking !== index) {
      this.looking = index;
      this.since = performance.now();
      this.find(step.target)[0]?.scrollIntoView({ block: "nearest" });
    }
    const target = this.measure(step.target);
    if (!target) {
      if (performance.now() - this.since > GIVE_UP_AFTER_MS) this.zone.run(() => this.tour.next());
      return;
    }
    this.place(target);
    if (this.shown === index) return;
    this.shown = index;
    this.nextButton.nativeElement.focus({ preventScroll: true });
  };

  private find(target: string): HTMLElement[] {
    return Array.from(document.querySelectorAll<HTMLElement>(`[data-tour="${target}"]`)).filter((x) => x.offsetParent !== null);
  }

  /** Around all of them together. */
  private measure(target: string): Rect | undefined {
    const boxes = this.find(target).map((x) => x.getBoundingClientRect());
    if (boxes.length === 0) return undefined;
    const left = Math.max(2, Math.min(...boxes.map((x) => x.left)) - MARGIN);
    const top = Math.max(2, Math.min(...boxes.map((x) => x.top)) - MARGIN);
    const right = Math.min(innerWidth - 2, Math.max(...boxes.map((x) => x.right)) + MARGIN);
    const bottom = Math.min(innerHeight - 2, Math.max(...boxes.map((x) => x.bottom)) + MARGIN);
    return { left, top, width: right - left, height: bottom - top };
  }

  private place(target: Rect) {
    const light = this.light.nativeElement;
    const card = this.card.nativeElement;
    const size = { width: card.offsetWidth, height: card.offsetHeight };
    const place = placeCard(target, size, { width: innerWidth, height: innerHeight });
    const placed = JSON.stringify([target, place]);
    if (placed === this.placed) return;
    this.placed = placed;
    for (const side of ["left", "top", "width", "height"] as const) light.style[side] = `${target[side]}px`;
    card.style.left = `${place.left}px`;
    card.style.top = `${place.top}px`;
    // From the next frame on it moves smoothly.
    if (!card.classList.contains("placed")) requestAnimationFrame(() => [light, card].forEach((x) => x.classList.add("placed")));
  }

  /** Before the page and the player hear about it. */
  private onKeyDown = (event: KeyboardEvent) => {
    event.stopImmediatePropagation();
    // These still work on the buttons.
    if (event.key === "Tab" || event.key === "Enter" || event.key === " ") return;
    event.preventDefault();
    if (event.repeat) return;
    this.zone.run(() => {
      if (event.key === "Escape") this.tour.finish();
      else if (event.key === "ArrowRight") this.tour.next();
      else if (event.key === "ArrowLeft") this.tour.back();
    });
  };
}
