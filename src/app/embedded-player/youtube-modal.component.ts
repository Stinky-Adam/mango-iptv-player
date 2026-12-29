import { Component } from "@angular/core";
import { NgbActiveModal } from "@ng-bootstrap/ng-bootstrap";
import { invoke } from "@tauri-apps/api/core";
import { VpnService } from "../vpn/vpn.service";
import { PlayerService, YoutubeVideo } from "./player.service";

/** Asks for the link of a YouTube video to watch in Multiview. */
@Component({
  selector: "app-youtube-modal",
  templateUrl: "./youtube-modal.component.html",
  styleUrl: "./youtube-modal.component.css",
})
export class YoutubeModalComponent {
  /** The square of Multiview that it's for. */
  place?: number;
  link = "";
  busy = false;
  problem?: string;
  private closed = false;

  constructor(
    public activeModal: NgbActiveModal,
    public vpn: VpnService,
    private player: PlayerService,
  ) {}

  async play() {
    if (this.busy || !this.link.trim()) return;
    this.busy = true;
    this.problem = undefined;
    try {
      const video = await invoke<YoutubeVideo>("find_youtube", { link: this.link });
      // Closed in the meantime.
      if (this.closed) return;
      this.close();
      await this.player.playYoutube(video, this.place);
    } catch (e) {
      this.problem = String(e).split("\n")[0];
    } finally {
      this.busy = false;
    }
  }

  close() {
    this.closed = true;
    this.activeModal.close("close");
  }
}
