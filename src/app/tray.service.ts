import { Injectable, NgZone } from "@angular/core";
import { Router } from "@angular/router";
import { NgbModal } from "@ng-bootstrap/ng-bootstrap";
import { listen } from "@tauri-apps/api/event";
import { Subject } from "rxjs";
import { PlayerService } from "./embedded-player/player.service";
import { SavedService } from "./saved/saved.service";

/** The same names as in `build_tray_icon` in src-tauri/src/lib.rs. "open" and "quit" never get here. */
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
  | "settings";

/** Does what was chosen in the menu of the icon next to the clock. */
@Injectable({ providedIn: "root" })
export class TrayService {
  /** There is something for the main page to do. */
  readonly asked = new Subject<void>();
  private waiting?: TrayChoice;

  constructor(
    private modal: NgbModal,
    private player: PlayerService,
    private router: Router,
    private saved: SavedService,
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
    if (choice === "recordings" || choice === "downloads") {
      this.saved.open(choice);
      return;
    }
    if (choice !== "last" && this.player.sessions.length > 0) this.player.setMini(true);
    if (choice === "settings") {
      this.router.navigateByUrl("settings");
      return;
    }
    this.waiting = choice;
    await this.router.navigateByUrl("/");
    this.asked.next();
  }
}
