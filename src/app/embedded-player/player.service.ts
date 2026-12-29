import { Injectable, NgZone } from "@angular/core";
import { NgbModal } from "@ng-bootstrap/ng-bootstrap";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Subject } from "rxjs";
import { save } from "@tauri-apps/plugin-dialog";
import { ConfirmService } from "../confirm.service";
import { ErrorService } from "../error.service";
import { MemoryService } from "../memory.service";
import { Channel } from "../models/channel";
import { MediaType } from "../models/mediaType";
import type { SavedFile } from "../saved/saved.service";
import { RECORD_EXTENSION } from "../models/extensions";
import { getDateFormatted, sanitizeFileName } from "../utils";
import {
  Area,
  BESIDE_GUIDE,
  EVEN,
  fitLayout,
  followPointer,
  FULL,
  getAreas,
  getHole,
  getMiniArea,
  getMiniRoom,
  getMiniWidth,
  Layout,
  LAYOUTS,
  MOST,
  TV_SHAPE,
  within,
} from "./layout";
import {
  DEFAULT_OPTIONS,
  getChanges,
  PlayerOptions,
  PlayerSetting,
  savedMuted,
  savedOptions,
  savedVolume,
  saveOptions,
  saveMiniWidth,
  savedMiniWidth,
  saveSound,
} from "./player-settings";

import { Speaker, SpeakerService } from "./speaker.service";
import { YoutubeModalComponent } from "./youtube-modal.component";

/** What the player says when a video has closed. Matches `ENDED` in src-tauri/src/embedded.rs */
const ENDED = "Nothing is playing";

/** Something playing inside the app window. */
export interface PlayerSession {
  id: number;
  /** Which square of Multiview it's in, from 0. */
  place: number;
  channel: Channel;
  /** True once the video shows. */
  ready: boolean;
  /** Where it is being recorded to, if it is. */
  recording?: string;
  /** True while a recording that was stopped is being finished. */
  saving?: boolean;
  /** True once the user started or stopped a recording, as the player's own news lags behind. */
  recordingChanged?: boolean;
  muted: boolean;
  /** Undefined until the player has told its own. */
  volume?: number;
  options: PlayerOptions;
  /** The id of a YouTube video. The page shows it itself, everything else is played by mpv. */
  youtube?: string;
  /** Where YouTube's player for it is. */
  youtubeAddress?: string;
  /** The recording that is being trimmed. */
  trim?: SavedFile;
  onResult?: (works: boolean) => void;
}

/** Matches `Video` in src-tauri/src/youtube.rs */
export interface YoutubeVideo {
  id: string;
  title: string;
  address: string;
}

/** Matches `Version` in src-tauri/src/versions.rs */
export interface ChannelVersion {
  channel: Channel;
  category: string | null;
  /** Made for another part of the country. */
  regional: boolean;
}

/** Which of the videos stay when another one opens, and where that goes. */
interface Room {
  kept: PlayerSession[];
  replaced?: PlayerSession;
  place: number;
}

/** What the next thing to play is for: a square of Multiview, or the place of something else. */
export interface Choosing {
  replace?: PlayerSession;
  place?: number;
}

export interface PlayOptions {
  record?: boolean;
  recordPath?: string;
  safeMode?: boolean;
  trim?: SavedFile;
  /** Not where it was left the last time. */
  fromStart?: boolean;
  /** Called once it plays, or with false when it doesn't start. Then there is no message about that. */
  onResult?: (works: boolean) => void;
}

/** What the small window of Picture in Picture shows. Matches `update` in src/assets/pip.html */
export interface PipState {
  title: string;
  ready: boolean;
  paused: boolean;
  muted: boolean;
  recording: boolean;
  canGoBack: boolean;
  canGoForward: boolean;
  message?: string;
}

/** Its buttons, as far as the player itself has to do something. */
export type PipAction = "play" | "pause" | "mute" | "unmute" | "rewind" | "forward";

const LIST = new Intl.ListFormat("en-GB");
/** Less than this part of the window is a click. */
const DRAG_AFTER = 0.02;

/** How the messages from `check_room` (utils.rs) and embedded.rs begin. */
const STREAM_LIMITS = ["A programme is being recorded", "This source is set to"];

/** Plays channels inside the app window or, if chosen in the settings, in a separate mpv window. */
@Injectable({
  providedIn: "root",
})
export class PlayerService {
  /** One, or up to four in Multiview. */
  sessions: PlayerSession[] = [];
  /** How many squares the window is split into. More than one is Multiview, and not all have to be filled. */
  squares = 1;
  /** The one that gets the keyboard shortcuts. In Multiview both have sound. */
  active?: PlayerSession;
  /** True while the video is small in the corner, with the rest of the app usable. */
  mini = false;
  /** Picture in Picture: true while the video is in a small window of its own, with the whole app usable. */
  pip = false;
  pipActions = new Subject<PipAction>();
  /** In pixels, as far as the video fills it already. */
  miniWidth: number;
  fullscreen = false;
  /** True while the window stays in front of other programs. */
  onTop = false;
  /** True while the TV guide of the channel is next to it. Not in Multiview. */
  guide = false;
  /** Set while the user picks a channel for Multiview. */
  choosing?: Choosing;
  layout: Layout = EVEN;
  /** While one is dragged to another square: which, and where it is now. */
  dragging?: { from: number; over?: number };
  /** The path of a recording that was just finished. */
  recordingSaved = new Subject<string>();

  /** Where the pictures belong. The page follows a moment later, or goes first. */
  private miniVideos = false;
  private wantedMiniWidth: number;
  private chosenMiniWidth = savedMiniWidth();
  /** It came by itself when the app was minimised, and goes away again with that. */
  private pipByItself = false;
  private pipStates = new Map<number, PipState>();
  private pipShown = "";
  /** One after the other. */
  private pipChange: Promise<void> = Promise.resolve();
  private guideVideos = false;
  private placing = false;
  private placeAgain = false;
  /** The versions of a channel that didn't start, until one does. */
  private failed = new Set<number>();

  constructor(
    private memory: MemoryService,
    private error: ErrorService,
    private zone: NgZone,
    private modal: NgbModal,
    private speakers: SpeakerService,
    private confirm: ConfirmService,
  ) {
    // Otherwise the sound would carry on without any controls after a reload.
    window.addEventListener("pagehide", () => this.sessions.forEach((x) => this.stop(x)));
    // The small ones keep their shape, so they don't simply scale along with the window.
    window.addEventListener("resize", () => {
      this.miniWidth = this.wantedMiniWidth = getMiniWidth(this.chosenMiniWidth);
      this.keepRoom();
      this.placeVideos();
    });
    this.miniWidth = this.wantedMiniWidth = getMiniWidth(this.chosenMiniWidth);
    this.keepRoom();
    listen<string>("pip-action", ({ payload }) => this.zone.run(() => this.usePip(payload)));
    listen<boolean>("main-minimised", ({ payload }) => this.zone.run(() => this.followWindow(payload)));
    // Left behind by a reload.
    invoke("close_pip", { areas: [] }).catch(() => undefined);
  }

  /** Skipping intros, and the next episode at the credits. */
  get offersSkips(): boolean {
    return this.memory.Settings.skip_buttons;
  }

  get multiview(): boolean {
    return this.squares > 1;
  }

  /** The numbers of the empty ones. */
  get emptySquares(): number[] {
    return Array.from({ length: this.squares }, (_, i) => i).filter((i) => !this.sessions.some((x) => x.place === i));
  }

  /** Whether there is a square for another one, or could be. */
  get hasRoom(): boolean {
    return this.sessions.length > 0 && this.sessions.length < MOST && !this.sessions.some((x) => x.trim);
  }

  find(channel?: Channel): PlayerSession | undefined {
    return this.sessions.find(
      (x) => x.channel.id === channel?.id && x.channel.media_type === channel?.media_type,
    );
  }

  /** Resolves when playback has ended. Returns false if nothing was played. */
  async play(channel: Channel, options: PlayOptions = {}): Promise<boolean> {
    if (this.memory.Settings.embedded_player || this.choosing || options.trim) return await this.playInside(channel, options);
    try {
      await invoke("play", {
        channel,
        record: options.record ?? false,
        recordPath: options.recordPath,
        safeMode: options.safeMode ?? false,
      });
    } catch (e) {
      if (this.explain(e)) return false;
      if (options.onResult) options.onResult(false);
      else this.error.handleError(e);
    }
    return true;
  }

  /** Whether it's about the number of streams. That is in plain words already. */
  private explain(problem: unknown): boolean {
    const message = String(problem).split("\n")[0];
    if (!STREAM_LIMITS.some((x) => message.startsWith(x))) return false;
    this.error.info(message);
    return true;
  }

  private async playInside(channel: Channel, options: PlayOptions): Promise<boolean> {
    // Clicked while Multiview waits in the corner with an empty square.
    if (this.multiview && this.mini && !options.trim && this.emptySquares.length > 0) this.choosing ??= {};
    if (await this.isLimitReached(channel)) return false;
    const room = await this.makeRoom();
    if (!room) return false;
    const session = this.createSession(channel, room);
    session.trim = options.trim;
    session.onResult = options.onResult;
    this.show(session, room);
    try {
      await invoke("play_embedded", {
        channel,
        request: {
          session: session.id,
          alongside: room.kept.filter((x) => !x.youtube).map((x) => x.id),
          area: this.getArea(session, false),
          initial: [...this.getSound(session), ...getChanges(DEFAULT_OPTIONS, session.options)],
          record: options.record ?? false,
          record_path: options.recordPath,
          safe_mode: options.safeMode ?? false,
          from_start: options.fromStart ?? false,
          trimming: !!options.trim,
        },
      });
    } catch (e) {
      // Not when it was stopped on purpose.
      if (this.sessions.includes(session) && !this.explain(e)) {
        if (!session.ready && options.onResult) options.onResult(false);
        else await this.reportProblem(session, e);
      }
    }
    this.zone.run(() => {
      this.reportRecording(session);
      this.remove(session);
    });
    return true;
  }

  /** Tells it before anything closes. The provider is only asked when it matters, as every one allows two in practice or says no itself. */
  private async isLimitReached({ source_id }: Channel): Promise<boolean> {
    if (!this.choosing || source_id === undefined) return false;
    const { replace } = this.choosing;
    const busy = this.sessions.filter((x) => x !== replace && !x.youtube && x.channel.source_id === source_id).length;
    if (busy === 0) return false;
    const own = this.memory.Sources.get(source_id)?.max_streams;
    const limit = own ?? (busy > 1 ? await invoke<number | null>("get_stream_limit", { sourceId: source_id }).catch(() => null) : null);
    if (!limit || busy < limit) return false;
    const streams = limit === 1 ? "1 stream" : `${limit} streams`;
    const who = own ? `This playlist is set to ${streams} at a time in the settings` : `Your provider allows ${streams} at a time`;
    this.error.problemWithButton(`${who}, and ${limit === 1 ? "that one is" : "those are"} in use`, "Use YouTube video", () => this.askYoutube());
    return true;
  }

  private async reportProblem(session: PlayerSession, problem: unknown) {
    const { channel, ready } = session;
    const message = ready ? `Lost the connection to "${channel.name}"` : `"${channel.name}" didn't start. It may be offline`;
    this.failed.add(channel.id!);
    const version = await this.findNextVersion(channel);
    if (!version) {
      this.error.handleError(problem, message);
      return;
    }
    const inMultiview = this.multiview;
    this.error.problemWithButton(message, "Try another version", () => {
      // Takes an empty square, next to what still plays.
      if (inMultiview && this.hasRoom) this.choosing = {};
      this.play(version.channel);
    });
  }

  // Other versions of the same channel

  /** The ones with the same name first. */
  async findVersions(channel: Channel): Promise<ChannelVersion[]> {
    if (channel.media_type !== MediaType.livestream || channel.id === undefined || channel.id < 0) return [];
    try {
      const versions = await invoke<ChannelVersion[]>("get_channel_versions", { channel });
      return versions.filter((x) => !this.find(x.channel));
    } catch (e) {
      console.error(e);
      return [];
    }
  }

  /** One that hasn't failed yet. */
  private async findNextVersion(channel: Channel): Promise<ChannelVersion | undefined> {
    return (await this.findVersions(channel)).find((x) => !this.failed.has(x.channel.id!));
  }

  /** Plays it in the same place. */
  async switchTo(session: PlayerSession, { channel }: ChannelVersion) {
    if (this.multiview) this.choosing = { replace: session };
    await this.play(channel);
  }

  /** When this one doesn't come through. */
  async tryAnother(session: PlayerSession) {
    this.failed.add(session.channel.id!);
    const version = await this.findNextVersion(session.channel);
    if (version) await this.switchTo(session, version);
    else {
      this.failed.clear();
      this.error.info("That was the last version of this channel");
    }
  }

  /** Asks for the link of a YouTube video, to watch next to a channel. */
  askYoutube(place?: number) {
    const modal = this.modal.open(YoutubeModalComponent, { keyboard: false });
    modal.componentInstance.name = "YoutubeModal";
    modal.componentInstance.place = place;
    this.memory.addModal(modal);
  }

  /** Shows a YouTube video, in Multiview when something else is playing. */
  async playYoutube(video: YoutubeVideo, place?: number) {
    if (place !== undefined) this.choosing = { place };
    const room = await this.makeRoom();
    if (!room) return;
    // Isn't in any playlist.
    const channel: Channel = { id: -1, name: video.title, media_type: MediaType.livestream, favorite: false };
    const session = { ...this.createSession(channel, room), youtube: video.id, youtubeAddress: video.address, ready: true, muted: room.kept.length > 1 };
    const stopped = this.sessions.filter((x) => !room.kept.includes(x));
    this.show(session, room);
    await Promise.all(stopped.map((x) => this.stop(x)));
  }

  /** Nothing when the user would rather keep a recording going. */
  private async makeRoom(): Promise<Room | undefined> {
    const { choosing } = this;
    const replaced = choosing?.replace;
    const kept = choosing ? this.sessions.filter((x) => x !== replaced) : [];
    for (const stopped of this.sessions.filter((x) => !kept.includes(x))) {
      if (stopped.recording && !(await this.confirmStopRecording(stopped))) return undefined;
    }
    if (kept.length === 0 && !(this.multiview && choosing)) return { kept, replaced, place: 0 };
    const free = this.emptySquares;
    const wanted = replaced?.place ?? choosing?.place;
    // The next number is a square of its own.
    const place = wanted !== undefined && (replaced || free.includes(wanted)) ? wanted : (free[0] ?? this.squares);
    return place < MOST ? { kept, replaced, place } : undefined;
  }

  private createSession(channel: Channel, room: Room): PlayerSession {
    return {
      id: crypto.getRandomValues(new Uint32Array(1))[0],
      place: room.place,
      channel,
      ready: false,
      options: { ...savedOptions(), shape: this.memory.Settings.picture_shape },
      ...this.getFirstSound(room),
    };
  }

  private show(session: PlayerSession, { kept, place }: Room) {
    this.sessions = [...kept, session];
    if (kept.length === 0 && !this.choosing) this.setSquares(1);
    else if (place >= this.squares) this.setSquares(place + 1);
    // Whoever had the keyboard shortcuts keeps them.
    if (!this.active || !kept.includes(this.active)) this.active = session;
    this.choosing = undefined;
    this.guide = this.guideVideos = false;
    this.showVideos();
    this.setMini(false);
  }

  /** Closes one video. In Multiview the others carry on. */
  async close(session: PlayerSession) {
    // The page goes first: it covers the video, and shutting that down can take a moment.
    await this.remove(session);
    await this.stop(session);
  }

  private async stop(session: PlayerSession) {
    if (session.youtube) return;
    try {
      await invoke("stop_embedded", { session: session.id });
    } catch (e) {
      this.error.handleError(e);
    }
  }

  private async remove(session: PlayerSession) {
    if (!this.sessions.includes(session)) return;
    this.sessions = this.sessions.filter((x) => x !== session);
    // The last one gets the whole window. When this one never started, its square waits for another.
    if (this.squares === 2 && session.ready) this.removeSquare(session.place);
    if (this.active === session) this.active = this.sessions[0];
    if (this.choosing?.replace === session) this.choosing = { place: this.multiview ? session.place : undefined };
    this.pipStates.delete(session.id);
    if (this.sessions.length === 0) {
      if (this.pip) this.setPip(false);
      this.choosing = undefined;
      this.setSquares(1);
      this.mini = this.miniVideos = false;
      this.guide = this.guideVideos = false;
      if (this.fullscreen) this.setFullscreen(false);
    }
    await this.placeVideos();
    this.showVideos();
  }

  /** Call when the first picture of a session is there. */
  async becomeReady(session: PlayerSession) {
    session.ready = true;
    session.onResult?.(true);
    this.failed.clear();
    // Things may have changed while it was opening.
    await this.placeVideos();
    // Closed in the meantime.
    if (!this.sessions.includes(session)) return;
    this.applySound(session);
    this.showVideos();
    const { open_fullscreen } = this.memory.Settings;
    if (open_fullscreen && !this.fullscreen && !this.mini && !this.pip && !this.multiview) await this.setFullscreen(true);
  }

  /** Lets the videos behind the page show through. */
  private showVideos() {
    const ready = !this.pip && this.sessions.some((x) => x.ready && !x.youtube);
    document.documentElement.classList.toggle("video-visible", ready);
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

  async setOnTop(on: boolean) {
    try {
      await invoke("set_always_on_top", { on });
      this.onTop = on;
    } catch (e) {
      this.error.handleError(e);
    }
  }

  async setMini(mini: boolean) {
    if (!mini) this.choosing = undefined;
    if (this.pip) {
      // It's out of the way already.
      if (mini) return;
      this.mini = this.miniVideos = false;
      await this.setPip(false);
      return;
    }
    if (mini === this.miniVideos) {
      await this.placeVideos();
      return;
    }
    if (mini && this.fullscreen) await this.setFullscreen(false);
    this.miniVideos = mini;
    // The page always covers what the videos don't, so the desktop never shows through.
    if (mini) this.mini = true;
    await this.placeVideos();
    this.mini = this.miniVideos;
  }

  /** Makes the mini player this wide, or as wide as it normally is. */
  async resizeMini(width?: number) {
    this.wantedMiniWidth = getMiniWidth(width);
    this.chosenMiniWidth = width === undefined ? undefined : this.wantedMiniWidth;
    saveMiniWidth(this.chosenMiniWidth);
    // The page always covers what the video doesn't: it goes first when that shrinks, and follows when it grows.
    this.miniWidth = Math.min(this.miniWidth, this.wantedMiniWidth);
    this.keepRoom();
    await this.placeVideos();
  }

  /** So the end of a list can be scrolled clear of the mini player. */
  private keepRoom() {
    const { style } = document.documentElement;
    style.setProperty("--mini-width", this.wantedMiniWidth + "px");
    style.setProperty("--mini-height", getMiniRoom(this.wantedMiniWidth) + "px");
  }

  // Picture in Picture

  /** YouTube's player is part of the page, and can't leave it. */
  get canPip(): boolean {
    return this.sessions.length > 0 && this.sessions.every((x) => !x.youtube && !x.trim);
  }

  /** Moves what plays to a small window that stays in front of other programs, or back into the app. */
  setPip(pip: boolean, byItself = false): Promise<void> {
    this.pipChange = this.pipChange.then(() => this.changePip(pip, byItself));
    return this.pipChange;
  }

  private async changePip(pip: boolean, byItself: boolean) {
    if (pip === this.pip || (pip && !this.canPip)) return;
    if (pip) {
      this.choosing = undefined;
      if (this.fullscreen && !byItself) await this.setFullscreen(false);
      this.pipByItself = byItself;
      this.pipShown = "";
      // The page goes first, as it covers the place that the video leaves.
      this.pip = true;
      this.showVideos();
      try {
        await invoke("open_pip", { areas: this.getAreas() });
      } catch (e) {
        this.pip = false;
        this.showVideos();
        this.error.handleError(e, "Picture in Picture didn't open");
      }
      return;
    }
    this.miniVideos = this.mini;
    try {
      await invoke("close_pip", { areas: this.getAreas(false) });
    } catch (e) {
      this.error.handleError(e);
    }
    this.pip = false;
    this.showVideos();
  }

  /** Shows this in the small window. In Multiview, its buttons are for all of them. */
  tellPip(session: PlayerSession, state: PipState) {
    this.pipStates.set(session.id, state);
    const states = this.sessions.map((x) => this.pipStates.get(x.id)).filter((x): x is PipState => !!x);
    const all: PipState =
      states.length === 1
        ? states[0]
        : {
            title: LIST.format(states.map((x) => x.title)),
            ready: states.some((x) => x.ready),
            paused: states.every((x) => x.paused),
            muted: states.every((x) => x.muted),
            recording: states.some((x) => x.recording),
            canGoBack: false,
            canGoForward: false,
          };
    const shown = JSON.stringify(all);
    if (shown === this.pipShown) return;
    this.pipShown = shown;
    invoke("update_pip", { state: all }).catch((e) => console.error(e));
  }

  private usePip(action: string) {
    if (!this.pip) return;
    if (action === "back") this.setMini(false);
    else if (action === "close") this.sessions.forEach((x) => this.close(x));
    else this.pipActions.next(action as PipAction);
  }

  /** The app was minimised, or came back. */
  private followWindow(minimised: boolean) {
    if (!minimised) {
      if (this.pip && this.pipByItself) this.setPip(false);
      return;
    }
    const wanted = this.memory.Settings.pip_on_minimise && this.sessions.some((x) => x.ready);
    if (wanted && !this.pip) this.setPip(true, true);
  }

  /** Makes room for the TV guide on the right. */
  async setGuide(guide: boolean) {
    this.guideVideos = guide;
    // As with the mini player, the page has to cover what the video leaves.
    if (guide) this.guide = true;
    await this.placeVideos();
    this.guide = this.guideVideos;
  }

  // Multiview

  /** Splits the window into this many. What plays goes to the first ones, and the user fills the rest. */
  async split(count: number) {
    if (this.sessions.length > count || count > MOST) return;
    if (this.guide) await this.setGuide(false);
    this.setSquares(count);
    await this.placeVideos();
  }

  private setSquares(count: number) {
    if (count === this.squares) return;
    this.squares = count;
    this.layout = count > 1 ? LAYOUTS[count][0].layout : EVEN;
    // Those that were in a square that is gone.
    for (const session of this.sessions.filter((x) => x.place >= count)) session.place = this.emptySquares[0] ?? 0;
  }

  /** The others move up. */
  removeSquare(place: number) {
    for (const session of this.sessions) if (session.place > place) session.place--;
    this.squares--;
    this.layout = fitLayout(this.layout, this.squares);
    this.placeVideos();
  }

  /** Shows the channel list, to pick one for an empty square or one to swap in. */
  async startChoosing(choosing: Choosing) {
    this.choosing = choosing;
    await this.setMini(true);
  }

  /** Trades places, also with an empty square. */
  swap(from: number, to: number) {
    for (const session of this.sessions) {
      if (session.place === from) session.place = to;
      else if (session.place === to) session.place = from;
    }
    this.placeVideos();
  }

  /** Dragging a video onto another square. `onMove` is called once it really moves. */
  drag(event: PointerEvent, session: PlayerSession, onMove?: () => void) {
    const from = session.place;
    const [x, y] = [event.clientX / innerWidth, event.clientY / innerHeight];
    const areas = getAreas(this.layout, this.squares);
    followPointer(
      event,
      (dx, dy) => {
        if (!this.dragging && Math.abs(dx) + Math.abs(dy) < DRAG_AFTER) return;
        onMove?.();
        const over = areas.findIndex((a) => x + dx >= a.x && x + dx < a.x + a.width && y + dy >= a.y && y + dy < a.y + a.height);
        this.zone.run(() => (this.dragging = { from, over: over < 0 || over === from ? undefined : over }));
      },
      () => {
        const over = this.dragging?.over;
        if (over !== undefined) this.zone.run(() => this.swap(from, over));
      },
      () => this.zone.run(() => (this.dragging = undefined)),
    );
  }

  setLayout(layout: Layout) {
    this.layout = layout;
    this.placeVideos();
  }

  /** Where all videos belong, in the app or in the small window. */
  private getAreas(pip = this.pip): [number, Area][] {
    const outer = pip
      ? FULL
      : this.miniVideos
        ? getMiniArea(this.wantedMiniWidth)
        : this.guideVideos && !this.multiview
          ? BESIDE_GUIDE
          : FULL;
    return this.sessions.filter((x) => !x.youtube).map((x) => [x.id, this.getPart(x, outer, pip || this.miniVideos)]);
  }

  /** The app's window can have any shape, but the small ones have that of a TV. */
  private getPart(session: PlayerSession, outer: Area, small: boolean): Area {
    if (!small) return this.multiview ? within(outer, getAreas(this.layout, this.squares)[session.place]) : outer;
    // Without the empty squares.
    const count = this.sessions.length;
    if (count < 2) return outer;
    const place = this.sessions.filter((x) => x.place < session.place).length;
    return within(outer, getAreas(this.smallLayout, count, TV_SHAPE)[place]);
  }

  /** In the corner, and in Picture in Picture. */
  private get smallLayout(): Layout {
    return fitLayout(this.layout, this.sessions.length);
  }

  getArea(session: PlayerSession, mini = this.mini, guide = this.guide): Area {
    const outer = mini ? getMiniArea(this.miniWidth) : guide && !this.multiview ? BESIDE_GUIDE : FULL;
    return this.getPart(session, outer, mini);
  }

  /** Where the buttons of a video go when two share the mini player: never under the small one that lies on top of the other. */
  getMiniCorner(session: PlayerSession): string {
    const layout = this.smallLayout;
    if (layout.kind !== "inset" || this.getArea(session).front) return "at-top at-right";
    const [, { x, y, width, height }] = getAreas(layout, 2);
    return `${y + height / 2 > 0.5 ? "at-top" : "at-bottom"} ${x + width / 2 > 0.5 ? "at-left" : "at-right"}`;
  }

  /** The hole in the page for the mini player. */
  get hole(): string | null {
    return this.mini && !this.pip ? getHole(getMiniArea(this.miniWidth)) : null;
  }

  /** The hole in a YouTube video for a small channel on top of it, as those are drawn behind the page. */
  getHoleIn(session: PlayerSession): string | null {
    const other = this.sessions.find((x) => x !== session);
    if (!other || other.youtube || this.layout.kind !== "inset") return null;
    const area = this.getArea(other);
    return area.front ? getHole(area, this.getArea(session)) : null;
  }

  /** Moves the pictures to where the page has room for them. */
  private async placeVideos() {
    // While dragging, only the newest position matters.
    if (this.placing) {
      this.placeAgain = true;
      return;
    }
    this.placing = true;
    try {
      do {
        this.placeAgain = false;
        const areas = this.getAreas();
        const width = this.wantedMiniWidth;
        if (areas.length > 0) await invoke("place_embedded", { areas });
        this.miniWidth = Math.min(width, this.wantedMiniWidth);
      } while (this.placeAgain);
    } catch (e) {
      this.error.handleError(e);
    } finally {
      this.placing = false;
    }
  }

  /** Makes the keyboard shortcuts work on this one. */
  select(session: PlayerSession) {
    this.active = session;
  }

  setMuted(session: PlayerSession, muted: boolean) {
    if (this.speakers.getFor(session)) {
      this.speakers.setMuted(muted);
      return;
    }
    session.muted = muted;
    this.changeSound(session);
  }

  /** Only for now, so the next channel can be heard again. */
  silence(session: PlayerSession) {
    session.muted = true;
    if (this.speakers.getFor(session)) this.speakers.stop();
    else this.applySound(session);
  }

  /** While the microphone listens. It isn't remembered as muted. */
  hush(quiet: boolean) {
    for (const session of this.sessions) {
      if (session.youtube || this.speakers.getFor(session)) continue;
      if (quiet) this.set(session, { name: "mute", value: true });
      else this.applySound(session);
    }
  }

  /** Of the speaker, when the sound is there. */
  setVolume(session: PlayerSession, volume: number) {
    if (this.speakers.getFor(session)) {
      this.speakers.setVolume(volume);
      return;
    }
    session.volume = Math.max(0, Math.min(100, volume));
    if (session.volume > 0) session.muted = false;
    this.changeSound(session);
  }

  /** Plays the sound on a speaker instead of this PC, until that ends. */
  async castSound(session: PlayerSession, speaker: Speaker, title: string) {
    await this.speakers.cast(session, speaker, title);
    if (!this.sessions.includes(session) || this.speakers.getFor(session)) return;
    this.applySound(session);
    this.set(session, { name: "speed", value: session.options.speed });
  }

  /** A second channel can be heard straight away, as loud as the first. A third not. */
  private getFirstSound({ replaced, kept }: Room): Pick<PlayerSession, "muted" | "volume"> {
    // YouTube's player has its own sound.
    if (replaced && !replaced.youtube) return { muted: replaced.muted, volume: replaced.volume };
    // Three at once is only noise, so the next ones wait until someone turns them on.
    const other = kept.find((x) => !x.youtube);
    if (kept.length > 1) return { muted: true, volume: other?.volume };
    if (other) return { muted: false, volume: other.volume };
    const chosen = this.memory.Settings.start_volume;
    return chosen === null ? { muted: savedMuted(), volume: savedVolume() } : { muted: false, volume: chosen };
  }

  private getSound(session: PlayerSession): PlayerSetting[] {
    const settings: PlayerSetting[] = [{ name: "mute", value: session.muted }];
    if (session.volume !== undefined) settings.push({ name: "volume", value: session.volume });
    return settings;
  }

  private applySound(session: PlayerSession) {
    this.getSound(session).forEach((setting) => this.set(session, setting));
  }

  private changeSound(session: PlayerSession) {
    this.applySound(session);
    // How two channels are balanced says nothing about the next one on its own.
    if (!this.multiview && session.volume !== undefined) saveSound(session.volume, session.muted);
  }

  /** Changes something in the settings menu. */
  setOptions(session: PlayerSession, changes: Partial<PlayerOptions>) {
    const before = session.options;
    session.options = { ...before, ...changes };
    getChanges(before, session.options).forEach((setting) => this.set(session, setting));
    if (!this.multiview) saveOptions(session.options);
  }

  async set(session: PlayerSession, setting: PlayerSetting) {
    // Nothing to change until the stream has opened.
    if (session.ready && !session.youtube) await this.send("set_embedded", session, { setting });
  }

  async send(command: string, session: PlayerSession, args?: Record<string, unknown>) {
    try {
      await invoke(command, { session: session.id, ...args });
    } catch (e) {
      // It may have ended just before.
      if (this.sessions.includes(session) && !String(e).startsWith(ENDED)) this.error.handleError(e);
    }
  }

  async toggleRecording(session: PlayerSession) {
    if (session.saving) return;
    try {
      if (session.recording) {
        await this.finishRecording(session, session.recording);
        return;
      }
      const path = await this.chooseRecordPath(session.channel);
      if (path === null) return;
      session.recordingChanged = true;
      session.recording = await invoke("record_embedded", { session: session.id, on: true, path });
    } catch (e) {
      this.error.handleError(e, "Failed to change the recording");
    }
  }

  private async finishRecording(session: PlayerSession, path: string) {
    session.saving = session.recordingChanged = true;
    session.recording = undefined;
    try {
      // Only resolves once the file is finished, which can take several seconds.
      await invoke("record_embedded", { session: session.id, on: false });
      this.recordingSaved.next(path);
    } catch (e) {
      // Says in plain words what happened, such as that it was too short.
      this.error.info(String(e).split("\n")[0]);
    } finally {
      session.saving = false;
    }
  }

  /** Undefined uses the recordings folder. Null means the user cancelled. */
  async chooseRecordPath(channel: Channel): Promise<string | undefined | null> {
    if (!this.memory.IsContainer && !this.memory.Settings.always_ask_save) return undefined;
    return await save({
      canCreateDirectories: true,
      title: "Select where to save recording",
      defaultPath: `${sanitizeFileName(channel.name!)}_${getDateFormatted()}${RECORD_EXTENSION}`,
    });
  }

  private async confirmStopRecording(session: PlayerSession): Promise<boolean> {
    return await this.confirm.ask({
      title: "Stop recording?",
      text: `"${session.channel.name}" is being recorded, and playing something else stops that. What has been recorded so far is kept.`,
      ok: "Stop recording",
      cancel: "Keep recording",
      icon: "record",
    });
  }

  private reportRecording(session: PlayerSession) {
    if (!session.recording) return;
    this.recordingSaved.next(session.recording);
    session.recording = undefined;
  }
}
