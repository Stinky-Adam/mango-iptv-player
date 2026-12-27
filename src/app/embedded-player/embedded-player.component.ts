import { Component, ElementRef, Input, NgZone, OnDestroy, OnInit } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";
import { ErrorService } from "../error.service";
import { Channel } from "../models/channel";
import {
  formatDelay,
  PlayerSetting,
  PlayerState,
  savedMuted,
  savedVolume,
  saveSound,
  Track,
  trackLabel,
} from "./player-settings";

const HIDE_CONTROLS_AFTER_MS = 3000;
const SKIP_SECONDS = 10;
const VOLUME_STEP = 5;
/** Shorter delays are just the stream's normal buffer. */
const LIVE_TOLERANCE_SECONDS = 3;

type TrackMenu = "audio" | "sub";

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
  fullscreen = false;
  controlsVisible = true;
  paused = false;
  muted = savedMuted();
  volume = savedVolume();
  audioTracks: Track[] = [];
  subtitleTracks: Track[] = [];
  openMenu?: TrackMenu;
  trackLabel = trackLabel;
  formatDelay = formatDelay;
  skipSeconds = SKIP_SECONDS;
  rewindable = 0;
  /** Seconds behind live because of pausing or rewinding. */
  delay = 0;

  /** The stream's normal buffer, kept when going back to live so playback stays smooth. */
  private liveBuffer = 0;
  private behind = 0;
  private leftLive = false;
  private destroyed = false;
  private unlisten: UnlistenFn[] = [];
  private hideTimer?: ReturnType<typeof setTimeout>;

  constructor(
    private error: ErrorService,
    private zone: NgZone,
    private el: ElementRef<HTMLElement>,
  ) {}

  async ngOnInit() {
    // Captured first, so the hidden channel list doesn't react to shortcuts.
    window.addEventListener("keydown", this.onKeyDown, true);
    // Outside Angular: the mouse moves far too often to refresh the page each time.
    this.zone.runOutsideAngular(() => {
      this.el.nativeElement.addEventListener("pointermove", this.showControls);
      this.el.nativeElement.addEventListener("pointerdown", this.showControls);
    });
    this.showControls();
    // Registered together, so a fast stream can't report in before both are listening.
    await Promise.all([
      this.on<void>("embedded-video-ready", () => {
        this.ready = true;
        document.documentElement.classList.add("video-visible");
        this.showControls();
      }),
      this.on<PlayerState>("embedded-video-state", (state) => this.update(state)),
    ]);
  }

  ngOnDestroy() {
    this.destroyed = true;
    this.unlisten.forEach((unlisten) => unlisten());
    clearTimeout(this.hideTimer);
    window.removeEventListener("keydown", this.onKeyDown, true);
    document.documentElement.classList.remove("video-visible");
    if (this.fullscreen) this.setFullscreen(false);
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

  async setFullscreen(fullscreen: boolean) {
    const before = this.fullscreen;
    this.fullscreen = fullscreen;
    try {
      await invoke("set_fullscreen", { fullscreen });
    } catch (e) {
      this.fullscreen = before;
      this.error.handleError(e);
    }
  }

  async skip(seconds: number) {
    if (!this.ready || (seconds > 0 && !this.leftLive)) return;
    if (seconds < 0) this.leaveLive();
    // Going further would use up the buffer that keeps live playback smooth.
    else seconds = Math.min(seconds, this.behind - this.liveBuffer);
    if (seconds > -1 && seconds < 1) return;
    this.showControls();
    try {
      await invoke("skip_embedded", { seconds });
    } catch (e) {
      this.error.handleError(e);
    }
  }

  async backToLive() {
    if (this.paused) this.togglePause();
    await this.skip(this.behind - this.liveBuffer);
    this.leftLive = false;
    this.delay = 0;
  }

  togglePause() {
    this.paused = !this.paused;
    if (this.paused) this.leaveLive();
    this.set({ name: "pause", value: this.paused });
    this.showControls();
  }

  toggleMute() {
    this.muted = !this.muted;
    this.set({ name: "mute", value: this.muted });
    this.rememberSound();
  }

  onVolumeSlider(event: Event) {
    this.setVolume((event.target as HTMLInputElement).valueAsNumber);
  }

  private setVolume(volume: number) {
    this.volume = Math.max(0, Math.min(100, volume));
    this.set({ name: "volume", value: this.volume });
    if (this.muted && this.volume > 0) this.toggleMute();
    this.rememberSound();
  }

  toggleMenu(menu: TrackMenu) {
    this.openMenu = this.openMenu === menu ? undefined : menu;
    this.showControls();
  }

  chooseAudio(track: Track) {
    this.set({ name: "audio", value: track.id });
    this.closeMenu();
  }

  chooseSubtitle(track?: Track) {
    this.set({ name: "subtitle", value: track?.id ?? null });
    this.closeMenu();
  }

  closeMenu() {
    this.openMenu = undefined;
    this.showControls();
  }

  get subtitlesOn() {
    return this.subtitleTracks.some((track) => track.selected);
  }

  private async set(setting: PlayerSetting) {
    // Nothing to change until the stream has opened.
    if (!this.ready) return;
    try {
      await invoke("set_embedded", { setting });
    } catch (e) {
      this.error.handleError(e);
    }
  }

  private leaveLive() {
    if (this.leftLive) return;
    this.leftLive = true;
    this.liveBuffer = Math.max(LIVE_TOLERANCE_SECONDS, this.behind);
  }

  private update(state: PlayerState) {
    this.paused = state.paused;
    this.rewindable = state.rewindable;
    this.behind = state.behind;
    const delay = this.leftLive ? state.behind - this.liveBuffer : 0;
    this.delay = delay > LIVE_TOLERANCE_SECONDS ? delay : 0;
    this.volume ??= Math.min(100, Math.round(state.volume));
    this.audioTracks = state.tracks.filter((track) => track.kind === "audio");
    this.subtitleTracks = state.tracks.filter((track) => track.kind === "sub");
  }

  private rememberSound() {
    if (this.volume !== undefined) saveSound(this.volume, this.muted);
  }

  private showControls = () => {
    clearTimeout(this.hideTimer);
    if (!this.controlsVisible) this.zone.run(() => (this.controlsVisible = true));
    this.zone.runOutsideAngular(() => {
      this.hideTimer = setTimeout(() => {
        if (!this.ready || this.paused || this.openMenu) return;
        this.zone.run(() => (this.controlsVisible = false));
      }, HIDE_CONTROLS_AFTER_MS);
    });
  };

  private onKeyDown = (event: KeyboardEvent) => {
    event.stopPropagation();
    if (event.key === "Escape") {
      event.preventDefault();
      if (this.openMenu) this.closeMenu();
      else if (this.fullscreen) this.setFullscreen(false);
      return;
    }
    const plain = !event.ctrlKey && !event.altKey && !event.metaKey && !event.repeat;
    if (event.key.toLowerCase() === "f" && plain) {
      event.preventDefault();
      this.setFullscreen(!this.fullscreen);
      return;
    }
    if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
      // Prevented so the volume slider doesn't move too when it was used last.
      event.preventDefault();
      this.skip(event.key === "ArrowLeft" ? -SKIP_SECONDS : SKIP_SECONDS);
    }
    if (event.key === "ArrowUp" || event.key === "ArrowDown") {
      event.preventDefault();
      const step = event.key === "ArrowUp" ? VOLUME_STEP : -VOLUME_STEP;
      if (this.volume !== undefined) this.setVolume(this.volume + step);
    }
    this.showControls();
  };

  private async on<T>(name: string, handler: (payload: T) => void) {
    const unlisten = await listen<T>(name, (event) => this.zone.run(() => handler(event.payload)));
    if (this.destroyed) unlisten();
    else this.unlisten.push(unlisten);
  }
}
