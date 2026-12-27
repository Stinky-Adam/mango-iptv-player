import { Component, Input, NgZone, OnDestroy, OnInit } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";
import { ErrorService } from "../error.service";
import { Channel } from "../models/channel";

/** Sits over the video that mpv draws behind the page. */
@Component({
  selector: "app-embedded-player",
  templateUrl: "./embedded-player.component.html",
  styleUrl: "./embedded-player.component.css",
})
export class EmbeddedPlayerComponent implements OnInit, OnDestroy {
  @Input() channel!: Channel;
  ready = false;
  stopping = false;
  private destroyed = false;
  private unlisten?: UnlistenFn;

  constructor(
    private error: ErrorService,
    private zone: NgZone,
  ) {}

  async ngOnInit() {
    // Stops the hidden channel list from reacting to shortcuts.
    window.addEventListener("keydown", this.blockShortcuts, true);
    const unlisten = await listen("embedded-video-ready", () =>
      this.zone.run(() => {
        this.ready = true;
        document.documentElement.classList.add("video-visible");
      }),
    );
    if (this.destroyed) unlisten();
    else this.unlisten = unlisten;
  }

  ngOnDestroy() {
    this.destroyed = true;
    this.unlisten?.();
    window.removeEventListener("keydown", this.blockShortcuts, true);
    document.documentElement.classList.remove("video-visible");
  }

  async stop() {
    this.stopping = true;
    try {
      await invoke("cancel_play", {
        sourceId: this.channel.source_id,
        channelId: this.channel.id,
      });
    } catch (e) {
      this.stopping = false;
      this.error.handleError(e);
    }
  }

  private blockShortcuts = (event: KeyboardEvent) => event.stopPropagation();
}
