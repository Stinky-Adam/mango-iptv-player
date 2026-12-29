import { Injectable, NgZone } from "@angular/core";
import { Router } from "@angular/router";
import { NgbModal } from "@ng-bootstrap/ng-bootstrap";
import { listen } from "@tauri-apps/api/event";
import { Subject } from "rxjs";
import { PlayerService } from "./embedded-player/player.service";
import { SavedService } from "./saved/saved.service";
import { TourService } from "./tour/tour.service";
import { UpdateService } from "./update.service";

/** The same names as in `TRAY_MENU` in src-tauri/src/lib.rs, and in src-tauri/src/mac/menu.rs. "open" and "quit" never get here. */
export type TrayChoice =
  | "home"
  | "live"
  | "movies"
  | "series"
  | "favourites"
  | "last"
  | "recordings"
  | "downloads"
  | "refresh"
  | "settings"
  | "search"
  // Only in the menu at the top of a Mac's screen, which catches Cmd + F before the page does.
  | "find"
  | "shortcuts"
  | "update";

/** Does what was chosen in the menu of the icon next to the clock. */
@Injectable({ providedIn: "root" })
export class TrayService {
  /** There is something for the main page to do. */
  readonly asked = new Subject<void>();
  /** Cmd + F on a Mac, in the settings: they have a search box of their own. */
  readonly findAsked = new Subject<void>();
  private waiting?: TrayChoice;

  constructor(
    private modal: NgbModal,
    private player: PlayerService,
    private router: Router,
    private saved: SavedService,
    private update: UpdateService,
    private tour: TourService,
    zone: NgZone,
  ) {
    listen<TrayChoice>("tray", ({ payload }) => zone.run(() => this.choose(payload)));
  }

  /** What the main page still has to do. Also when it wasn't open yet. */
  take(): TrayChoice | undefined {
    const choice = this.waiting;
    this.waiting = undefined;
    return choice;
  }

  private async choose(choice: TrayChoice) {
    // Something has to be finished or answered first.
    if (this.router.url.startsWith("/setup") || this.modal.hasOpenModals()) return;
    this.tour.stop();
    if (choice === "recordings" || choice === "downloads") {
      this.saved.open(choice);
      return;
    }
    if (choice !== "last" && this.player.sessions.length > 0) this.player.setMini(true);
    if (choice === "find") {
      if (this.router.url.startsWith("/settings")) {
        this.findAsked.next();
        return;
      }
      choice = "search";
    }
    if (choice === "update") this.update.check();
    if (choice === "settings" || choice === "update") {
      this.router.navigateByUrl("settings");
      return;
    }
    this.waiting = choice;
    await this.router.navigateByUrl("/");
    this.asked.next();
  }
}
