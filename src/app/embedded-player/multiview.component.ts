import { Component, NgZone, OnDestroy, OnInit } from "@angular/core";
import {
  Area,
  Corner,
  CORNERS,
  followPointer,
  getAreas,
  getLines,
  getPreview,
  LAYOUTS,
  Line,
  moveLine,
  NamedLayout,
  resizeInset,
} from "./layout";
import { PlayerService, PlayerSession } from "./player.service";

const HIDE_AFTER_MS = 3000;
const DOUBLE_CLICK_MS = 500;

/** What the videos that share the window have in common: their layout, the empty squares and the window's buttons. */
@Component({
  selector: "app-multiview",
  templateUrl: "./multiview.component.html",
  styleUrl: "./multiview.component.css",
})
export class MultiviewComponent implements OnInit, OnDestroy {
  corners = CORNERS;
  getPreview = getPreview;
  visible = true;
  menuOpen = false;
  private hideTimer?: ReturnType<typeof setTimeout>;
  private appearedAt = Date.now();

  constructor(
    public player: PlayerService,
    private zone: NgZone,
  ) {}

  ngOnInit() {
    // Outside Angular: the mouse moves far too often to refresh the page each time.
    this.zone.runOutsideAngular(() => {
      window.addEventListener("pointermove", this.show);
      window.addEventListener("pointerdown", this.closeMenuOutside);
      document.documentElement.addEventListener("mouseleave", this.onMouseLeave);
      for (const name of ["click", "dblclick"]) window.addEventListener(name, this.ignoreSecondClick, true);
    });
    window.addEventListener("keydown", this.onKeyDown, true);
    this.show();
  }

  ngOnDestroy() {
    clearTimeout(this.hideTimer);
    window.removeEventListener("pointermove", this.show);
    window.removeEventListener("pointerdown", this.closeMenuOutside);
    document.documentElement.removeEventListener("mouseleave", this.onMouseLeave);
    for (const name of ["click", "dblclick"]) window.removeEventListener(name, this.ignoreSecondClick, true);
    window.removeEventListener("keydown", this.onKeyDown, true);
  }

  get inset() {
    return this.player.layout.kind === "inset" ? this.areas[1] : undefined;
  }

  get areas(): Area[] {
    return getAreas(this.player.layout, this.player.squares);
  }

  get lines(): Line[] {
    return getLines(this.player.layout);
  }

  get layouts(): NamedLayout[] {
    return LAYOUTS[this.player.squares];
  }

  /** In the order of the squares. */
  get sessions(): PlayerSession[] {
    return [...this.player.sessions].sort((a, b) => a.place - b.place);
  }

  toggleMenu() {
    this.menuOpen = !this.menuOpen;
    this.show();
  }

  chooseLayout({ layout }: NamedLayout) {
    this.player.setLayout(layout);
    this.toggleMenu();
  }

  swap() {
    this.player.swap(0, 1);
    this.toggleMenu();
  }

  dragLine(event: PointerEvent, line: Line) {
    const start = this.player.layout;
    const { at, upright } = line;
    followPointer(event, (dx, dy) => this.player.setLayout(moveLine(start, line, at + (upright ? dx : dy))));
  }

  makeEven() {
    const { layout } = this.player;
    if (layout.kind === "columns" || layout.kind === "rows") this.player.setLayout({ ...layout, split: 0.5 });
    else if (layout.kind === "grid") this.player.setLayout({ ...layout, x: 0.5, y: 0.5 });
    else if (layout.kind === "main") this.player.setLayout(this.layouts.find((x) => x.layout.kind === "main" && x.layout.side === layout.side)!.layout);
  }

  dragCorner(event: PointerEvent, corner: Corner) {
    const start = this.player.layout;
    followPointer(event, (dx, dy) => this.player.setLayout(resizeInset(start, corner, dx, dy)));
  }

  private show = () => {
    clearTimeout(this.hideTimer);
    if (!this.visible) this.zone.run(() => (this.visible = true));
    this.zone.runOutsideAngular(() => {
      this.hideTimer = setTimeout(() => {
        if (!this.menuOpen) this.zone.run(() => (this.visible = false));
      }, HIDE_AFTER_MS);
    });
  };

  /** One click makes the mini player large. The second of a double-click would press whatever has just appeared there. */
  private ignoreSecondClick = (event: Event) => {
    if (Date.now() - this.appearedAt < DOUBLE_CLICK_MS) event.stopPropagation();
  };

  private onMouseLeave = (event: MouseEvent) => {
    if (event.buttons !== 0 || this.menuOpen || !this.visible) return;
    clearTimeout(this.hideTimer);
    this.zone.run(() => (this.visible = false));
  };

  private closeMenuOutside = (event: PointerEvent) => {
    if (!this.menuOpen || (event.target as Element).closest(".shared")) return;
    this.zone.run(() => this.toggleMenu());
  };

  private onKeyDown = (event: KeyboardEvent) => {
    if (event.key !== "Escape" || !this.menuOpen) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    this.toggleMenu();
  };
}
