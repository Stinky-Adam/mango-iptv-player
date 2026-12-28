import { Component, HostListener } from "@angular/core";
import { PlayerService, PlayerSession } from "./embedded-player/player.service";
import { SavedService } from "./saved/saved.service";
import { TrayService } from "./tray.service";

@Component({
  selector: "app-root",
  templateUrl: "./app.component.html",
  styleUrl: "./app.component.css",
})
export class AppComponent {
  title = "open-tv";

  constructor(
    private saved: SavedService,
    public player: PlayerService,
    // Listens from the start.
    _tray: TrayService,
  ) {}

  get videos(): PlayerSession[] {
    return this.player.sessions.filter((x) => !x.youtube);
  }

  /** Always in the same order: a YouTube video starts over when it's moved in the page, such as by swapping the two. */
  get youtubeVideos(): PlayerSession[] {
    return this.player.sessions.filter((x) => x.youtube).sort((a, b) => a.id - b.id);
  }

  @HostListener("document:contextmenu", ["$event"])
  onRightClick(event: MouseEvent) {
    const target = event.target as HTMLElement;
    if (this.isInsideMenuTrigger(target)) {
      return;
    }
    event.preventDefault();
  }

  private isInsideMenuTrigger(element: HTMLElement): boolean {
    return !!element.closest("[mat-menu-trigger-for], [matMenuTriggerFor]");
  }

  showDownloadManager() {
    return this.saved.unfinished.length > 0 && this.saved.page !== "downloads";
  }
}
