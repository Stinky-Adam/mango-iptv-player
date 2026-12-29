import { Injectable, NgZone } from "@angular/core";
import { NgbModal } from "@ng-bootstrap/ng-bootstrap";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Subject } from "rxjs";
import { ask, save } from "@tauri-apps/plugin-dialog";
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
  FULL,
  getAreas,
  getHole,
  getMiniArea,
  getMiniRoom,
  getMiniWidth,
  Layout,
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

/** Which of the videos stays when another one opens. */
interface Room {
  kept?: PlayerSession;
  replaced?: PlayerSession;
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

/** How the messages from `check_room` (utils.rs) and embedded.rs begin. */
const STREAM_LIMITS = ["A programme is being recorded", "This source is set to"];

/** Plays channels inside the app window or, if chosen in the settings, in a separate mpv window. */
@Injectable({
  providedIn: "root",
})
export class PlayerService {
  /** One, or two in Multiview. */
  sessions: PlayerSession[] = [];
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
  choosing?: { replace?: PlayerSession };
  layout: Layout = EVEN;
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
    return this.sessions.length === 2;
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
    const room = await this.makeRoom();
    if (!room) return false;
    const { kept } = room;
    const session = this.createSession(channel, room);
    session.trim = options.trim;
    session.onResult = options.onResult;
    this.show(session, room);
    try {
      await invoke("play_embedded", {
        channel,
        request: {
          session: session.id,
          alongside: kept?.youtube ? undefined : kept?.id,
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
      // Takes the empty place, next to the one that still plays.
      if (inMultiview && this.sessions.length === 1) this.choosing = {};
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

  /** Asks for the link of a YouTube video, to watch instead of a second channel. */
  askYoutube() {
    const modal = this.modal.open(YoutubeModalComponent, { keyboard: false });
    modal.componentInstance.name = "YoutubeModal";
    this.memory.ModalRef = modal;
    const forget = () => (this.memory.ModalRef = undefined);
    modal.result.then(forget, forget);
  }

  /** Shows a YouTube video, in Multiview when something else is playing. */
  async playYoutube(video: YoutubeVideo) {
    const room = await this.makeRoom();
    if (!room) return;
    // Isn't in any playlist.
    const channel: Channel = { id: -1, name: video.title, media_type: MediaType.livestream, favorite: false };
    const session = { ...this.createSession(channel, room), youtube: video.id, youtubeAddress: video.address, ready: true };
    const stopped = this.sessions.filter((x) => x !== room.kept);
    this.show(session, room);
    await Promise.all(stopped.map((x) => this.stop(x)));
  }

  /** Nothing when the user would rather keep a recording going. */
  private async makeRoom(): Promise<Room | undefined> {
    const replaced = this.choosing?.replace;
    const kept = this.choosing && this.sessions.find((x) => x !== replaced);
    for (const stopped of this.sessions.filter((x) => x !== kept)) {
      if (stopped.recording && !(await this.confirmStopRecording(stopped))) return undefined;
    }
    return { kept, replaced };
  }

  private createSession(channel: Channel, room: Room): PlayerSession {
    return {
      id: crypto.getRandomValues(new Uint32Array(1))[0],
      channel,
      ready: false,
      options: { ...savedOptions(), shape: this.memory.Settings.picture_shape },
      ...this.getFirstSound(room),
    };
  }

  private show(session: PlayerSession, { kept, replaced }: Room) {
    const first = !!kept && this.sessions.indexOf(kept) === 1;
    this.sessions = !kept ? [session] : first ? [session, kept] : [kept, session];
    if (kept && !replaced) this.layout = EVEN;
    // Whoever had the keyboard shortcuts keeps them.
    if (this.active !== kept || !kept) this.active = session;
    this.choosing = undefined;
    this.guide = this.guideVideos = false;
    this.showVideos();
    this.setMini(false);
  }

  /** Closes one video. In Multiview the other one carries on. */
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
    if (this.active === session) this.active = this.sessions[0];
    if (this.choosing?.replace === session) this.choosing = {};
    this.pipStates.delete(session.id);
    if (this.sessions.length === 0) {
      if (this.pip) this.setPip(false);
      this.choosing = undefined;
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

  /** Shows this in the small window. In Multiview, its buttons are for both. */
  tellPip(session: PlayerSession, state: PipState) {
    this.pipStates.set(session.id, state);
    const states = this.sessions.map((x) => this.pipStates.get(x.id)).filter((x): x is PipState => !!x);
    const all: PipState =
      states.length === 1
        ? states[0]
        : {
            title: states.map((x) => x.title).join(" and "),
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

  /** Shows the channel list, to pick a second channel or one to swap in. */
  async startChoosing(replace?: PlayerSession) {
    this.choosing = { replace };
    await this.setMini(true);
  }

  setLayout(layout: Layout) {
    this.layout = layout;
    this.placeVideos();
  }

  swap() {
    this.sessions = [...this.sessions].reverse();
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
    if (!this.multiview) return outer;
    return within(outer, getAreas(this.layout, small ? TV_SHAPE : undefined)[this.sessions.indexOf(session)]);
  }

  getArea(session: PlayerSession, mini = this.mini, guide = this.guide): Area {
    const outer = mini ? getMiniArea(this.miniWidth) : guide && !this.multiview ? BESIDE_GUIDE : FULL;
    return this.getPart(session, outer, mini);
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

  /** A second channel can be heard straight away, as loud as the first. */
  private getFirstSound({ replaced, kept }: Room): Pick<PlayerSession, "muted" | "volume"> {
    // YouTube's player has its own sound.
    if (replaced && !replaced.youtube) return { muted: replaced.muted, volume: replaced.volume };
    if (kept && !kept.youtube) return { muted: false, volume: kept.volume };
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
    return await ask(
      `"${session.channel.name}" is being recorded. Playing something else will stop the recording. What has been recorded so far is kept.`,
      { title: "Mango IPTV Player", kind: "warning", okLabel: "Stop recording", cancelLabel: "Keep recording" },
    );
  }

  private reportRecording(session: PlayerSession) {
    if (!session.recording) return;
    this.recordingSaved.next(session.recording);
    session.recording = undefined;
  }
}
