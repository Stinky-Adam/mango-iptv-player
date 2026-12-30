import { Injectable } from "@angular/core";
import { NgbModal } from "@ng-bootstrap/ng-bootstrap";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { interval } from "rxjs";
import { PlayerService } from "../embedded-player/player.service";
import { MemoryService } from "../memory.service";
import { Source } from "../models/source";
import { SourceType } from "../models/sourceType";
import { TourService } from "../tour/tour.service";
import { RefreshModalComponent } from "./refresh-modal.component";

const CHECK_MS = 5 * 60_000;
const RETRY_MS = 60 * 60_000;

/** Gets the newest version of the playlists. The pop-up asks first and shows how far it is. */
@Injectable({ providedIn: "root" })
export class RefreshService {
  /** When the next automatic one may start. */
  private next = 0;

  constructor(
    private memory: MemoryService,
    private modal: NgbModal,
    private player: PlayerService,
    private tour: TourService,
  ) {
    // On every page, and also while only the icon next to the clock is there.
    interval(CHECK_MS).subscribe(() => this.startIfDue());
  }

  /** How often is chosen in the settings. Waits while something plays. */
  async startIfDue() {
    const hours = this.memory.Settings.refresh_hours;
    const busy = () => this.player.sessions.length > 0 || this.memory.Playing.size > 0 || this.memory.Loading || this.tour.step;
    if (hours === null || busy() || Date.now() < this.next) return;
    const oldest = Date.now() / 1000 - hours * 3600;
    const isOld = (source: Source) =>
      (source.source_type === SourceType.M3ULink || source.source_type === SourceType.Xtream) &&
      source.enabled &&
      (source.last_updated ?? 0) <= oldest;
    if (hours === 0 ? this.next > 0 : !(await invoke<Source[]>("get_sources")).some(isOld)) return;
    if (this.memory.ModalRef) {
      // One that was left open would otherwise stop it for as long as the app is in the background.
      const app = getCurrentWindow();
      if ((await app.isVisible()) && !(await app.isMinimized())) return;
      this.modal.dismissAll();
    }
    if (busy()) return;
    // Also when it fails, so a provider that is down doesn't give an error every few minutes.
    this.next = Date.now() + RETRY_MS;
    await this.startByItself();
  }

  /** All playlists, or only one. */
  ask(source?: Source) {
    this.open(source);
  }

  /** For when the user chose in the settings that it happens by itself. Resolves when it's done. */
  private async startByItself() {
    const modal = this.open();
    modal.componentInstance.byItself = true;
    await modal.componentInstance.start();
  }

  private open(source?: Source) {
    const modal = this.modal.open(RefreshModalComponent, { backdrop: "static", keyboard: false });
    modal.componentInstance.name = "RefreshModal";
    modal.componentInstance.source = source;
    this.memory.addModal(modal);
    return modal;
  }
}
