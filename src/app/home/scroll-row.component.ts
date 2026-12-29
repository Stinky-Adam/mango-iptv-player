import { AfterViewInit, Component, ElementRef, EventEmitter, Input, NgZone, OnDestroy, OnInit, Output, ViewChild } from "@angular/core";
import { Subject, Subscription } from "rxjs";
import { IconName } from "../icon/icon.component";
import { AutoRoll } from "./auto-roll";

/** Moving less than this is still a click, in pixels. */
const DRAG_FROM = 6;
/** How much of the row the buttons move. */
const STEP = 0.85;
/** How far it rolls on after letting go, in milliseconds at the last speed. */
const ROLL_MS = 220;
/** Holding still this long before letting go means it shouldn't roll on. */
const STILL_MS = 60;
/** The home page has a setting of its own, which is on at first. */
const AUTO_KEY = "auto-scroll";
const HOME_AUTO_KEY = "auto-scroll-home";
/** The home page has two rows with the same setting. */
const rollingChanged = new Subject<string>();

/** Things next to each other. There can be more than fit: drag it, or use the buttons. */
@Component({
  selector: "app-scroll-row",
  template: `
    <div class="heading">
      <h2>
        @if (icon) {
          <app-icon [name]="icon" [class.gold]="icon === 'starred'"></app-icon>
        }
        {{ name }}
      </h2>
      @if (link || !atStart || !atEnd) {
        <div class="arrows">
          @if (link) {
            <button type="button" class="link" [title]="link + ': ' + name" (click)="follow.emit()">{{ link }}</button>
          }
          @if (canRoll && hasSwitch && (!atStart || !atEnd)) {
            <label class="form-switch" title="Moves slowly by itself when you haven't touched anything for a few seconds">
              Auto-scroll
              <input #box class="form-check-input" type="checkbox" [checked]="rolling" (change)="setRolling(box.checked)" />
            </label>
          }
          @if (!atStart || !atEnd) {
            <button type="button" title="Back" [disabled]="atStart" (click)="step(-1)"><app-icon name="left"></app-icon></button>
            <button type="button" title="More" [disabled]="atEnd" (click)="step(1)"><app-icon name="right"></app-icon></button>
          }
        </div>
      }
    </div>
    <div class="strip" #strip><div class="belt" #belt><ng-content></ng-content></div></div>
  `,
  styleUrl: "./scroll-row.component.css",
})
export class ScrollRowComponent implements OnInit, AfterViewInit, OnDestroy {
  @Input({ required: true }) name = "";
  @Input() icon?: IconName;
  /** Such as "See all". */
  @Input() link?: string;
  @Output() follow = new EventEmitter<void>();
  /** Whether it can move by itself. */
  @Input() canRoll = false;
  /** Not for the second row in a box, which follows the first. */
  @Input() hasSwitch = true;
  @Input() atHome = false;
  @ViewChild("strip") private element!: ElementRef<HTMLElement>;
  @ViewChild("belt") private belt!: ElementRef<HTMLElement>;
  rolling = false;
  atStart = true;
  atEnd = true;
  private resized?: ResizeObserver;
  private changed?: MutationObserver;
  private roll?: AutoRoll;
  private subscription?: Subscription;
  private stop = new AbortController();
  private drag?: AbortController;

  constructor(private zone: NgZone) {}

  private get strip(): HTMLElement {
    return this.element.nativeElement;
  }

  private get autoKey(): string {
    return this.atHome ? HOME_AUTO_KEY : AUTO_KEY;
  }

  private isRolling(): boolean {
    return (localStorage.getItem(this.autoKey) ?? String(this.atHome)) === "true";
  }

  ngOnInit() {
    this.rolling = this.isRolling();
  }

  ngAfterViewInit() {
    this.updateRoll();
    this.subscription = rollingChanged.subscribe((key) => {
      if (key !== this.autoKey) return;
      this.rolling = this.isRolling();
      this.updateRoll();
    });
    // Outside Angular, as it would otherwise check the whole page with every step.
    this.zone.runOutsideAngular(() => {
      const { signal } = this.stop;
      this.resized = new ResizeObserver(() => this.check());
      this.changed = new MutationObserver(() => this.check());
      this.resized.observe(this.strip);
      this.changed.observe(this.belt.nativeElement, { childList: true });
      this.strip.addEventListener("scroll", () => this.check(), { signal, passive: true });
      this.strip.addEventListener("pointerdown", (event) => this.startDrag(event), { signal });
      this.strip.addEventListener("dragstart", (event) => event.preventDefault(), { signal });
    });
  }

  ngOnDestroy() {
    this.subscription?.unsubscribe();
    this.roll?.destroy();
    this.stop.abort();
    this.drag?.abort();
    this.resized?.disconnect();
    this.changed?.disconnect();
  }

  setRolling(rolling: boolean) {
    localStorage.setItem(this.autoKey, String(rolling));
    rollingChanged.next(this.autoKey);
  }

  private updateRoll() {
    this.roll?.destroy();
    this.roll = undefined;
    if (this.canRoll && this.rolling) {
      this.zone.runOutsideAngular(() => (this.roll = new AutoRoll(this.strip, this.belt.nativeElement)));
    }
  }

  step(direction: number) {
    this.strip.scrollBy({ left: direction * this.strip.clientWidth * STEP, behavior: "smooth" });
  }

  private check() {
    const { scrollLeft, scrollWidth, clientWidth } = this.strip;
    // Out of sight while something else is open.
    if (clientWidth === 0) return;
    const atStart = scrollLeft < 2;
    const atEnd = scrollLeft + clientWidth > scrollWidth - 2;
    if (atStart === this.atStart && atEnd === this.atEnd) return;
    this.zone.run(() => {
      this.atStart = atStart;
      this.atEnd = atEnd;
    });
  }

  private startDrag(down: PointerEvent) {
    // Touch already does this by itself.
    if (down.button !== 0 || down.pointerType !== "mouse") return;
    this.drag?.abort();
    this.drag = new AbortController();
    const { signal } = this.drag;
    const from = this.strip.scrollLeft;
    let dragging = false;
    let last = { x: down.clientX, time: down.timeStamp };
    let speed = 0;
    const move = (event: PointerEvent) => {
      // Let go where the page didn't see it, such as behind a menu. The row would otherwise ignore the mouse from then on.
      if (!(event.buttons & 1)) {
        end(event);
        return;
      }
      const moved = event.clientX - down.clientX;
      if (!dragging && Math.abs(moved) < DRAG_FROM) return;
      if (!dragging) {
        dragging = true;
        this.strip.classList.add("dragging");
      }
      this.strip.scrollTo({ left: from - moved, behavior: "instant" });
      const time = event.timeStamp - last.time;
      if (time > 0) speed = (event.clientX - last.x) / time;
      last = { x: event.clientX, time: event.timeStamp };
    };
    const end = (event: PointerEvent) => {
      this.drag?.abort();
      if (!dragging) return;
      this.strip.classList.remove("dragging");
      // Letting go isn't a click on what happens to be there.
      const swallow = new AbortController();
      window.addEventListener("click", (click) => click.stopPropagation(), { capture: true, signal: swallow.signal });
      setTimeout(() => swallow.abort());
      if (event.timeStamp - last.time < STILL_MS) {
        this.strip.scrollBy({ left: -speed * ROLL_MS, behavior: "smooth" });
      }
    };
    window.addEventListener("pointermove", move, { signal });
    window.addEventListener("pointerup", end, { signal });
    window.addEventListener("pointercancel", end, { signal });
  }
}
