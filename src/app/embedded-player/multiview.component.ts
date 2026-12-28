import { Component, NgZone, OnDestroy, OnInit } from "@angular/core";
import {
  Corner,
  CORNERS,
  followPointer,
  getAreas,
  getPreview,
  LAYOUTS,
  moveLayout,
  NamedLayout,
  resizeInset,
} from "./layout";
import { PlayerService } from "./player.service";

const HIDE_AFTER_MS = 3000;

/** What two videos that share the window have in common: their layout and the window's buttons. */
@Component({
  selector: "app-multiview",
  templateUrl: "./multiview.component.html",
  styleUrl: "./multiview.component.css",
})
export class MultiviewComponent implements OnInit, OnDestroy {
  corners = CORNERS;
  layouts = LAYOUTS;
  getPreview = getPreview;
  visible = true;
  menuOpen = false;
  private hideTimer?: ReturnType<typeof setTimeout>;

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
    });
    window.addEventListener("keydown", this.onKeyDown, true);
    this.show();
  }

  ngOnDestroy() {
    clearTimeout(this.hideTimer);
    window.removeEventListener("pointermove", this.show);
    window.removeEventListener("pointerdown", this.closeMenuOutside);
    document.documentElement.removeEventListener("mouseleave", this.onMouseLeave);
    window.removeEventListener("keydown", this.onKeyDown, true);
  }

  get inset() {
    return this.player.layout.kind === "inset" ? getAreas(this.player.layout)[1] : undefined;
  }

  get split() {
    return this.player.layout.kind === "inset" ? undefined : this.player.layout;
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
    this.player.swap();
    this.toggleMenu();
  }

  dragDivider(event: PointerEvent) {
    const start = this.player.layout;
    followPointer(event, (dx, dy) => this.player.setLayout(moveLayout(start, dx, dy)));
  }

  makeEven() {
    if (!this.split) return;
    this.player.setLayout({ ...this.split, split: 0.5 });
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
