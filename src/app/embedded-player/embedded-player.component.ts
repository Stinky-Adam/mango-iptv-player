import { Component, DoCheck, ElementRef, Input, NgZone, OnDestroy, OnInit } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";
import { Subscription } from "rxjs";
import { ChannelActionsService } from "../channel-actions.service";
import { Channel } from "../models/channel";
import { MediaType } from "../models/mediaType";
import { ChannelVersion, PipAction, PlayerService, PlayerSession } from "./player.service";
import { CatchUpService } from "../guide/catch-up.service";
import { GuideService } from "../guide/guide.service";
import { ChannelName, describeChannel, getEpisodeTitle, splitYear } from "../names";
import { followPointer, moveInset } from "./layout";
import { Casting, SpeakerService } from "./speaker.service";
import { formatTime, PlayerState, Skips, Track, trackLabel } from "./player-settings";

/** Matches `EpisodeOf` in src-tauri/src/saved.rs */
interface EpisodeOf {
  show: string;
  season: number;
  episode: number | null;
}

const HIDE_CONTROLS_AFTER_MS = 3000;
/** One notch of a mouse wheel. Touchpads send many smaller steps. */
const WHEEL_NOTCH = 100;
const SHOW_VOLUME_MS = 2000;
const DOUBLE_CLICK_MS = 500;
const SKIP_SECONDS = 10;
const VOLUME_STEP = 5;
/** Streams arrive in bursts up to about 10 seconds apart. How much is ready is lowest just before one. */
const BURST_SECONDS = 10;
/** Two bursts, as some come later than others. */
const REMEMBER_SECONDS = 2 * BURST_SECONDS;
/** A stream opens with a burst of its own, which says nothing about the later ones. */
const OPENING_SECONDS = 3;
/** What has to stay ready then, so that playback stays smooth. */
const RESERVE_SECONDS = 5;
/** Going forward by less isn't worth a button. */
const MIN_CATCH_UP_SECONDS = 4;
/** After "Go live", being this much later than it left off counts as behind again. */
const DRIFT_SECONDS = 3;
/** How long a skip takes to show in what the player reports. */
const SETTLE_MS = 2500;
/** The clock of a stream jumps when the channel restarts it. */
const CLOCK_JUMP_SECONDS = 60;
/** Most channels open sooner. */
const SLOW_MS = 6000;
/** How long starting over is offered, after going on where it was left. */
const OFFER_START_MS = 6000;
/** Right after the next episode has begun, the player can still give the length of the last one. */
const SETTLE_EPISODE_MS = 2000;
/** Skipping the last bit of an intro isn't worth it. */
const MIN_SKIP_SECONDS = 2;
/** The next episode is offered this long before the end when nobody knows when the credits start. */
const CREDITS_SECONDS = 40;
const CREDITS_SHARE = 0.025;

type Menu = "audio" | "sub" | "options" | "speakers" | "multiview";

/** Sits over the video that mpv draws behind the page. */
@Component({
  selector: "app-embedded-player",
  templateUrl: "./embedded-player.component.html",
  styleUrl: "./embedded-player.component.css",
})
export class EmbeddedPlayerComponent implements OnInit, DoCheck, OnDestroy {
  session!: PlayerSession;
  name!: ChannelName;
  logo?: string;
  stopping = false;
  controlsVisible = true;
  paused = false;
  audioTracks: Track[] = [];
  subtitleTracks: Track[] = [];
  openMenu?: Menu;
  detailsOpen = false;
  /** The same channel in other qualities, once that was asked for. */
  versions: ChannelVersion[] = [];
  /** It takes long to open. */
  private slow = false;
  private slowTimer?: ReturnType<typeof setTimeout>;
  trackLabel = trackLabel;
  formatTime = formatTime;
  skipSeconds = SKIP_SECONDS;
  rewindable = 0;
  /** Seconds of video that are ready ahead of what is playing. */
  behind = 0;
  /** Seconds that can be skipped to get closer to live. */
  catchUp = 0;
  live = true;
  buffering = false;
  reconnecting = false;
  position = 0;
  duration = 0;
  /** Of an episode: what it says until there is a picture. */
  opening?: { show: string; title: string };
  seekable = false;
  episode = 0;
  episodes = 1;
  /** What was opened. Its next episodes follow by themselves. */
  private opened!: Channel;
  private nextOnes?: Promise<Channel[]>;
  private started = false;
  /** Where the intro and the credits of this episode are. */
  private skips?: Skips;
  /** What `skips` belongs to. */
  private skipsFor?: number;
  private episodeSince = 0;
  /** Where the last skip went, as the player tells a moment later. */
  private skippedTo = 0;
  /** Set for a moment after it went on from here. */
  resumedAt?: number;
  private resumeTimer?: ReturnType<typeof setTimeout>;

  /** How far the received video was ahead of the PC's clock lately. Pausing and skipping don't change that. */
  private readings: { at: number; ahead: number }[] = [];
  private lastAhead?: number;
  private measuringSince = 0;
  /** How late playback was after "Go live", compared to the PC's clock. */
  private liveDelay?: number;
  private settledAt = 0;
  /** The new volume, in the corner of the video for a moment. */
  volumeShown = false;
  private volumeTimer?: ReturnType<typeof setTimeout>;
  private wheel = 0;
  private destroyed = false;
  private draggingTimeline = false;
  private expandedAt = 0;
  private moved = false;
  private unlisten?: UnlistenFn;
  private pipActions?: Subscription;
  private hideTimer?: ReturnType<typeof setTimeout>;

  constructor(
    private zone: NgZone,
    private el: ElementRef<HTMLElement>,
    public player: PlayerService,
    private guide: GuideService,
    private actions: ChannelActionsService,
    public speakers: SpeakerService,
    private catchUps: CatchUpService,
  ) {}

  /** Set while a speaker has the sound. */
  get casting(): Casting | undefined {
    return this.speakers.getFor(this.session);
  }

  /** Of the speaker, when the sound is there. */
  get volume(): number | undefined {
    return this.casting ? (this.casting.news?.volume ?? undefined) : this.session.volume;
  }

  get muted(): boolean {
    return this.casting ? !!this.casting.news?.muted : this.session.muted;
  }

  @Input({ required: true, alias: "session" }) set setSession(session: PlayerSession) {
    this.session = session;
    this.opened = session.channel;
    this.describe();
    this.slowTimer = setTimeout(() => {
      this.slow = true;
      if (!this.ready) this.findVersions();
    }, SLOW_MS);
  }

  private describe() {
    const { channel } = this.session;
    this.showName(channel);
    // Films have a poster instead, which is too tall for here.
    this.logo = ((channel.media_type === MediaType.livestream || channel.catchUp) && channel.image) || undefined;
  }

  /** Something else to try when the channel doesn't come through. */
  get offersVersion(): boolean {
    return this.versions.length > 0 && !this.player.mini && (this.ready ? this.reconnecting : this.slow);
  }

  private async findVersions() {
    this.versions = await this.player.findVersions(this.session.channel);
  }

  async ngOnInit() {
    // Captured first, so the hidden channel list doesn't react to shortcuts.
    window.addEventListener("keydown", this.onKeyDown, true);
    // Outside Angular: the mouse moves far too often to refresh the page each time.
    this.zone.runOutsideAngular(() => {
      this.el.nativeElement.addEventListener("pointermove", this.showControls);
      this.el.nativeElement.addEventListener("pointerdown", this.showControls);
      this.el.nativeElement.addEventListener("wheel", this.onWheel, { passive: false });
      document.documentElement.addEventListener("mouseleave", this.onMouseLeave);
    });
    this.showControls();
    this.pipActions = this.player.pipActions.subscribe((x) => this.usePip(x));
    // With "Edit info", while it plays in the corner.
    this.pipActions.add(
      this.actions.edited.subscribe((channel) => {
        if (channel.id !== this.session.channel.id) return;
        Object.assign(this.session.channel, channel);
        this.describe();
      }),
    );
    const unlisten = await listen<PlayerState>("embedded-video-state", ({ payload }) => {
      if (payload.session === this.session.id) this.zone.run(() => this.update(payload));
    });
    if (this.destroyed) unlisten();
    else this.unlisten = unlisten;
  }

  ngDoCheck() {
    if (!this.player.pip) return;
    const { ready, reconnecting, buffering, casting } = this;
    const message = !ready ? "Loading" : reconnecting ? "Reconnecting" : buffering && !casting ? "Buffering" : undefined;
    this.player.tellPip(this.session, {
      title: this.name.title,
      ready,
      paused: this.paused,
      muted: this.muted,
      recording: !!this.session.recording,
      canGoBack: this.canGoBack,
      canGoForward: !this.live || this.canCatchUp,
      message,
    });
  }

  /** In Multiview this comes to all of them. */
  private usePip(action: PipAction) {
    if (!this.ready) return;
    if (action === "rewind" || action === "forward") this.skip(action === "rewind" ? -SKIP_SECONDS : SKIP_SECONDS);
    else if (action === "play" || action === "pause") {
      if (this.paused !== (action === "pause")) this.togglePause();
    } else if (this.muted !== (action === "mute")) this.player.setMuted(this.session, action === "mute");
  }

  ngOnDestroy() {
    this.destroyed = true;
    this.pipActions?.unsubscribe();
    this.unlisten?.();
    clearTimeout(this.hideTimer);
    clearTimeout(this.volumeTimer);
    clearTimeout(this.resumeTimer);
    clearTimeout(this.slowTimer);
    window.removeEventListener("keydown", this.onKeyDown, true);
    document.documentElement.removeEventListener("mouseleave", this.onMouseLeave);
  }

  async stop() {
    this.stopping = true;
    await this.player.close(this.session);
  }

  async shrink() {
    this.openMenu = undefined;
    await this.player.setMini(true);
  }

  async popOut() {
    this.openMenu = undefined;
    await this.player.setPip(true);
  }

  /** In Multiview, a video can be dragged onto another one. A small one on top of it can be anywhere. */
  onSurfacePointerDown(event: PointerEvent) {
    this.moved = false;
    if (this.player.mini || !this.player.multiview || event.button !== 0) return;
    if (this.player.layout.kind !== "inset") {
      this.player.drag(event, this.session, () => (this.moved = true));
      return;
    }
    if (!this.isInset) return;
    const start = this.player.layout;
    followPointer(event, (dx, dy) => {
      if (Math.abs(dx) + Math.abs(dy) > 0.01) this.moved = true;
      if (this.moved) this.zone.run(() => this.player.setLayout(moveInset(start, dx, dy)));
    });
  }

  get isInset() {
    return this.player.multiview && this.player.layout.kind === "inset" && this.area.front;
  }

  get area() {
    return this.player.getArea(this.session);
  }

  onSurfaceClick() {
    if (this.moved) return;
    if (this.player.mini) {
      this.expandedAt = Date.now();
      this.player.setMini(false);
      return;
    }
    if (this.openMenu) this.closeMenu();
    else this.player.select(this.session);
  }

  onSurfaceDoubleClick() {
    // A double-click on the mini player only makes it large again.
    if (Date.now() - this.expandedAt > DOUBLE_CLICK_MS) this.toggleFullscreen();
  }

  toggleFullscreen() {
    this.player.setFullscreen(!this.player.fullscreen);
  }

  async skip(seconds: number) {
    if (this.live) await this.skipLive(seconds);
    else if (this.ready) {
      this.showControls();
      await this.player.send("skip_embedded", this.session, { seconds, live: false });
    }
  }

  onTimelineInput(event: Event) {
    this.draggingTimeline = true;
    this.position = (event.target as HTMLInputElement).valueAsNumber;
    this.showControls();
  }

  async onTimelineChange() {
    await this.player.send("seek_embedded", this.session, { seconds: this.position });
    this.draggingTimeline = false;
  }

  async nextEpisode() {
    await this.player.send("next_embedded", this.session);
  }

  // Intros, credits and going on where it was left

  /** The part that is playing now and can be skipped. */
  get skippable(): { name: string; end: number } | undefined {
    if (!this.skips || this.draggingTimeline) return undefined;
    const { intro, recap } = this.skips;
    const position = Math.max(this.position, this.skippedTo);
    const playing = (x: typeof intro) => !!x && position >= Math.floor(x.start) && position < x.end - MIN_SKIP_SECONDS;
    if (playing(intro)) return { name: "Skip intro", end: intro!.end };
    return playing(recap) ? { name: "Skip recap", end: recap!.end } : undefined;
  }

  async skipPart(end: number) {
    this.skippedTo = end;
    setTimeout(() => (this.skippedTo = 0), SETTLE_MS);
    await this.player.send("seek_embedded", this.session, { seconds: end });
  }

  get atCredits(): boolean {
    if (!this.hasNext || !this.player.offersSkips || this.duration <= 0) return false;
    const guess = this.duration - Math.min(CREDITS_SECONDS, this.duration * CREDITS_SHARE);
    return this.position >= (this.skips?.credits ?? guess) && Date.now() - this.episodeSince > SETTLE_EPISODE_MS;
  }

  get hasNext(): boolean {
    return this.episode + 1 < this.episodes;
  }

  async startOver() {
    this.resumedAt = undefined;
    await this.player.send("seek_embedded", this.session, { seconds: 0 });
  }

  private async findSkips() {
    const { id } = this.session.channel;
    if (this.skipsFor === id || Date.now() - this.episodeSince < SETTLE_EPISODE_MS) return;
    this.skipsFor = id;
    this.skips = undefined;
    try {
      const { channel } = this.session;
      const skips = await invoke<Skips>("get_skips", { session: this.session.id, channel, duration: this.duration });
      if (this.skipsFor === id) this.skips = skips;
    } catch (e) {
      // Closed in the meantime, for example.
      console.error(e);
    }
  }

  private async skipLive(seconds: number) {
    if (!this.ready) return;
    this.showControls();
    // Going further would use up what keeps playback smooth.
    seconds = Math.max(-this.rewindable, Math.min(seconds, this.catchUp));
    if (seconds > -1 && seconds < 1) return;
    this.catchUp -= seconds;
    this.settledAt = Date.now() + SETTLE_MS;
    // Filled in by `update`, once it's known where this ended up.
    this.liveDelay = this.canCatchUp ? undefined : Infinity;
    await this.player.send("skip_embedded", this.session, { seconds, live: true });
  }

  async backToLive() {
    if (this.paused) this.togglePause();
    await this.skipLive(this.catchUp);
  }

  togglePause() {
    this.paused = !this.paused;
    this.player.set(this.session, { name: "pause", value: this.paused });
    this.showControls();
  }

  toggleMute() {
    this.player.select(this.session);
    this.player.setMuted(this.session, !this.muted);
  }

  private changeVolume(step: number) {
    if (this.volume === undefined) return;
    this.player.setVolume(this.session, this.volume + step);
    this.showVolume();
  }

  private showVolume() {
    clearTimeout(this.volumeTimer);
    this.volumeShown = true;
    this.volumeTimer = setTimeout(() => (this.volumeShown = false), SHOW_VOLUME_MS);
  }

  onVolumeSlider(event: Event) {
    this.player.select(this.session);
    this.player.setVolume(this.session, (event.target as HTMLInputElement).valueAsNumber);
  }

  toggleMenu(menu: Menu) {
    this.openMenu = this.openMenu === menu ? undefined : menu;
    if (this.openMenu === "options") this.findVersions();
    this.showControls();
  }

  showDetails(open: boolean) {
    this.detailsOpen = open;
    this.closeMenu();
  }

  async toggleGuide() {
    this.closeMenu();
    // It begins with what comes next.
    this.catchUps.shown = undefined;
    await this.player.setGuide(!this.player.guide);
  }

  chooseAudio(track: Track) {
    this.player.set(this.session, { name: "audio", value: track.id });
    this.closeMenu();
  }

  chooseSubtitle(track?: Track) {
    this.player.set(this.session, { name: "subtitle", value: track?.id ?? null });
    this.closeMenu();
  }

  closeMenu() {
    this.openMenu = undefined;
    this.showControls();
  }

  /** What is on, or for films nothing. */
  get programme(): string | undefined {
    const { channel } = this.session;
    return channel.catchUp?.about ?? this.guide.get(channel)?.now?.title ?? this.name.event;
  }

  get canGoBack() {
    return this.rewindable >= 2 || (!this.live && this.seekable);
  }

  get canCatchUp() {
    return this.catchUp >= MIN_CATCH_UP_SECONDS;
  }

  get ready() {
    return this.session.ready;
  }

  get subtitlesOn() {
    return this.subtitleTracks.some((track) => track.selected);
  }

  /**
   * What can be skipped so that enough stays ready, also just before the next burst. Nothing until that is
   * known, and nothing after "Go live" until playback has fallen behind again.
   */
  private getCatchUp(received: number): number {
    const at = Date.now();
    const now = at / 1000;
    const ahead = received - now;
    if (this.lastAhead === undefined || Math.abs(ahead - this.lastAhead) > CLOCK_JUMP_SECONDS) {
      this.readings = [];
      this.measuringSince = at + OPENING_SECONDS * 1000;
      this.liveDelay = undefined;
    }
    this.lastAhead = ahead;
    if (at >= this.measuringSince) this.readings.push({ at, ahead });
    this.readings = this.readings.filter((x) => at - x.at <= REMEMBER_SECONDS * 1000);

    const delay = now - (received - this.behind);
    if (at < this.settledAt) {
      if (this.liveDelay !== undefined) this.liveDelay = delay;
      return this.catchUp;
    }
    if (at - this.measuringSince < BURST_SECONDS * 1000) return 0;
    if (this.liveDelay !== undefined && delay - this.liveDelay < DRIFT_SECONDS) return 0;
    const lowest = Math.min(...this.readings.map((x) => x.ahead));
    return Math.max(0, lowest + delay - RESERVE_SECONDS);
  }

  private update(state: PlayerState) {
    if (state.ready && !this.ready) {
      this.player.becomeReady(this.session);
      if (state.live) this.actions.markWatched(this.session.channel);
      this.showControls();
      if (state.resumed > 0 && state.episode === 0) {
        this.resumedAt = state.resumed;
        this.resumeTimer = setTimeout(() => (this.resumedAt = undefined), OFFER_START_MS);
      }
    }
    if (state.reconnecting) this.lastAhead = undefined;
    this.live = state.live;
    this.buffering = state.buffering;
    if (state.reconnecting && !this.reconnecting) this.findVersions();
    this.reconnecting = state.reconnecting;
    if (!this.session.recordingChanged) this.session.recording = state.recording ?? undefined;
    if (state.episode !== this.episode) {
      this.episode = state.episode;
      this.episodeSince = Date.now();
      this.skips = this.resumedAt = undefined;
      this.followEpisode(state.episode);
    }
    if (state.started && !this.started) this.actions.markWatched(this.session.channel);
    this.started = state.started;
    this.episodes = state.episodes;
    this.duration = state.duration;
    this.seekable = state.seekable;
    if (!this.draggingTimeline) this.position = state.position;
    if (state.ready && !state.live && state.duration > 0 && !this.session.trim && !this.session.channel.catchUp) this.findSkips();
    this.paused = state.paused;
    this.rewindable = state.rewindable;
    this.behind = state.behind;
    // With a speaker, every skip starts the sound again, which takes as long as it would win.
    if (!state.live || state.reconnecting || this.casting) this.catchUp = 0;
    else if (state.received !== null) this.catchUp = this.getCatchUp(state.received);
    this.session.volume ??= Math.min(100, Math.round(state.volume));
    this.audioTracks = state.tracks.filter((track) => track.kind === "audio");
    this.subtitleTracks = state.tracks.filter((track) => track.kind === "sub");
  }

  /** Of an episode, such as "Friends - S1 E2 - The One with the Sonogram at the End". */
  private async showName(channel: Channel) {
    this.name = describeChannel(channel.name);
    this.opening = undefined;
    if (channel.catchUp) this.name = { title: channel.catchUp.title, idle: false, tags: [] };
    if (!channel.series_id) return;
    const title = getEpisodeTitle(channel.name);
    // Not half of it until the rest is known, which takes a moment.
    this.name = { ...this.name, title: "" };
    const known = await invoke<EpisodeOf | null>("get_episode_of", { channel }).catch(() => null);
    if (this.session.channel !== channel) return;
    const code = known && (known.episode === null ? `S${known.season}` : `S${known.season} E${known.episode}`);
    if (known) {
      const place = known.episode === null ? `Season ${known.season}` : `Season ${known.season} - Episode ${known.episode}`;
      this.opening = { show: `${splitYear(known.show).title} (${place})`, title };
    }
    const parts = known ? [splitYear(known.show).title, code, title] : [title || channel.name];
    this.name = { ...this.name, title: parts.filter((x) => x).join(" - ") };
  }

  /** Shows and remembers the episode that is really playing. */
  private async followEpisode(place: number) {
    try {
      this.nextOnes ??= invoke<Channel[]>("get_episodes_after", { channel: this.opened });
      const channel = place > 0 ? (await this.nextOnes)[place - 1] : this.opened;
      if (!channel || place !== this.episode) return;
      this.session.channel = channel;
      this.showName(channel);
    } catch (e) {
      console.error(e);
    }
  }

  private showControls = () => {
    clearTimeout(this.hideTimer);
    if (!this.controlsVisible) this.zone.run(() => (this.controlsVisible = true));
    this.zone.runOutsideAngular(() => {
      this.hideTimer = setTimeout(() => {
        if (!this.ready || this.paused || this.openMenu || this.session.trim) return;
        // Not while choosing a moment. It starts again with the next move.
        if (this.el.nativeElement.querySelector(".timeline:hover")) return;
        this.zone.run(() => (this.controlsVisible = false));
      }, HIDE_CONTROLS_AFTER_MS);
    });
  };

  /** Straight away, instead of after a while. */
  private onMouseLeave = (event: MouseEvent) => {
    // Not while dragging a slider, which may go past the edge.
    if (event.buttons !== 0 || !this.ready || this.openMenu || this.session.trim || !this.controlsVisible) return;
    clearTimeout(this.hideTimer);
    this.zone.run(() => (this.controlsVisible = false));
  };

  /** Changes the volume of the video under the mouse. */
  private onWheel = (event: WheelEvent) => {
    // The lists behind the mini player scroll, and so do long menus.
    const inMenu = event.target instanceof Element && event.target.closest(".menu");
    if (this.player.mini || inMenu || event.ctrlKey || !this.ready) return;
    event.preventDefault();
    this.showControls();
    // With a Mac's "natural" scrolling, everything goes the other way. Up should still be louder.
    const inverted = (event as { webkitDirectionInvertedFromDevice?: boolean }).webkitDirectionInvertedFromDevice;
    const delta = inverted ? -event.deltaY : event.deltaY;
    if (Math.sign(delta) !== Math.sign(this.wheel)) this.wheel = 0;
    this.wheel += delta;
    const notches = Math.trunc(this.wheel / WHEEL_NOTCH);
    if (notches === 0) return;
    this.wheel -= notches * WHEEL_NOTCH;
    // Turning it down shouldn't bring back the sound.
    const staysMuted = notches > 0 && this.muted;
    this.zone.run(() => (staysMuted ? this.showVolume() : this.changeVolume(-notches * VOLUME_STEP)));
  };

  private onKeyDown = (event: KeyboardEvent) => {
    // The rest of the app is in use while the player is small. In Multiview, only one responds.
    if (this.player.mini || this.player.pip || this.player.active !== this.session) return;
    // A question on top of the video.
    if (document.body.classList.contains("modal-open")) return;
    // The menu of a reminder, in the guide next to the video.
    if (event.target instanceof Element && event.target.closest(".mat-mdc-menu-panel")) return;
    event.stopPropagation();
    const typing = event.target instanceof HTMLInputElement && event.target.type === "text";
    if (typing && event.key !== "Escape") return;
    if (event.key === "Escape") {
      event.preventDefault();
      if (this.openMenu) this.closeMenu();
      else if (this.player.guide) this.player.setGuide(false);
      else if (this.player.fullscreen) this.player.setFullscreen(false);
      return;
    }
    const plain = !event.ctrlKey && !event.altKey && !event.metaKey && !event.repeat;
    if (event.key.toLowerCase() === "f" && plain) {
      event.preventDefault();
      this.toggleFullscreen();
      return;
    }
    if (event.key === " " && plain) {
      // Prevented so it doesn't also press the button that was used last.
      event.preventDefault();
      if (this.ready) this.togglePause();
    }
    // The arrows move the sliders in the settings menu, and where a recording is trimmed.
    const inOptions = event.target instanceof Element && event.target.closest("app-player-options, app-trim-bar");
    if (inOptions && event.key.startsWith("Arrow")) return;
    if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
      // Prevented so the volume slider doesn't move too when it was used last.
      event.preventDefault();
      this.skip(event.key === "ArrowLeft" ? -SKIP_SECONDS : SKIP_SECONDS);
    }
    if (event.key === "ArrowUp" || event.key === "ArrowDown") {
      event.preventDefault();
      this.changeVolume(event.key === "ArrowUp" ? VOLUME_STEP : -VOLUME_STEP);
    }
    this.showControls();
  };
}
