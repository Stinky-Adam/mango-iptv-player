import { Component, ElementRef, Input, NgZone, OnDestroy, OnInit, ViewChild } from "@angular/core";
import { DomSanitizer, SafeResourceUrl } from "@angular/platform-browser";
import { followPointer, moveInset } from "./layout";
import { PlayerService, PlayerSession } from "./player.service";

const HIDE_AFTER_MS = 3000;

/** YouTube's own player, with its own buttons. Only the strip above it is ours. */
@Component({
  selector: "app-youtube-player",
  templateUrl: "./youtube-player.component.html",
  styleUrl: "./youtube-player.component.css",
})
export class YoutubePlayerComponent implements OnInit, OnDestroy {
  session!: PlayerSession;
  @ViewChild("frame") frame?: ElementRef<HTMLIFrameElement>;
  address?: SafeResourceUrl;
  visible = true;
  menuOpen = false;
  /** Fills the window, also in Multiview. Only used on a Mac, see src-tauri/src/mac/youtube_page.rs. */
  fills = false;
  private wasFullscreen = false;
  private hideTimer?: ReturnType<typeof setTimeout>;

  constructor(
    public player: PlayerService,
    private sanitizer: DomSanitizer,
    private zone: NgZone,
  ) {}

  @Input({ required: true, alias: "session" }) set setSession(session: PlayerSession) {
    this.session = session;
    const options = `autoplay=1&playsinline=1&rel=0${session.muted ? "&mute=1" : ""}`;
    this.address = this.sanitizer.bypassSecurityTrustResourceUrl(`${session.youtubeAddress}?${options}`);
  }

  ngOnInit() {
    window.addEventListener("keydown", this.onKeyDown, true);
    document.addEventListener("fullscreenchange", this.onFullscreenChange);
    this.zone.runOutsideAngular(() => {
      window.addEventListener("message", this.onMessage);
      window.addEventListener("pointermove", this.show);
    });
    this.show();
  }

  ngOnDestroy() {
    clearTimeout(this.hideTimer);
    window.removeEventListener("keydown", this.onKeyDown, true);
    document.removeEventListener("fullscreenchange", this.onFullscreenChange);
    window.removeEventListener("message", this.onMessage);
    window.removeEventListener("pointermove", this.show);
  }

  get area() {
    return this.player.getArea(this.session);
  }

  get isInset() {
    return this.player.multiview && !this.player.mini && this.player.layout.kind === "inset" && this.area.front;
  }

  close() {
    this.player.close(this.session);
  }

  /** By its strip, as YouTube gets the mouse in the rest of it. See `onSurfacePointerDown` in embedded-player.component. */
  drag(event: PointerEvent) {
    if (this.player.mini || !this.player.multiview || event.button !== 0 || (event.target as Element).closest("button")) return;
    if (this.player.layout.kind !== "inset") {
      this.player.drag(event, this.session);
      return;
    }
    if (!this.isInset) return;
    const start = this.player.layout;
    followPointer(event, (dx, dy) => this.zone.run(() => this.player.setLayout(moveInset(start, dx, dy))));
  }

  /** Its own full screen button only fills the window, so the window follows. */
  private onFullscreenChange = () => {
    if (document.fullscreenElement === this.frame?.nativeElement) {
      this.wasFullscreen = this.player.fullscreen;
      this.zone.run(() => this.player.setFullscreen(true));
    } else if (!document.fullscreenElement && !this.wasFullscreen) {
      this.zone.run(() => this.player.setFullscreen(false));
    }
  };

  private onMessage = (event: MessageEvent) => {
    const fills = event.data?.youtubeFills;
    if (event.source !== this.frame?.nativeElement.contentWindow || typeof fills !== "boolean" || fills === this.fills) return;
    this.zone.run(() => {
      this.fills = fills;
      if (fills) this.wasFullscreen = this.player.fullscreen;
      if (fills || !this.wasFullscreen) this.player.setFullscreen(fills);
    });
  };

  private show = () => {
    clearTimeout(this.hideTimer);
    if (!this.visible) this.zone.run(() => (this.visible = true));
    this.zone.runOutsideAngular(() => {
      this.hideTimer = setTimeout(() => this.menuOpen || this.zone.run(() => (this.visible = false)), HIDE_AFTER_MS);
    });
  };

  /** While YouTube's player isn't in use itself, as it then gets the keys. */
  private onKeyDown = (event: KeyboardEvent) => {
    if (event.key === "Escape" && this.fills) {
      event.stopPropagation();
      this.frame?.nativeElement.contentWindow?.postMessage("leave-full-screen", "*");
      return;
    }
    if (this.player.mini || this.player.active !== this.session) return;
    event.stopPropagation();
    const plain = !event.ctrlKey && !event.altKey && !event.metaKey && !event.repeat;
    if (event.key === "Escape" && this.player.fullscreen) this.player.setFullscreen(false);
    else if (event.key.toLowerCase() === "f" && plain) this.player.setFullscreen(!this.player.fullscreen);
  };
}
