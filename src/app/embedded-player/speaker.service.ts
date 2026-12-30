import { Injectable, NgZone } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { ErrorService } from "../error.service";
import { forThisComputer } from "../platform";
import type { PlayerSession } from "./player.service";

const SHIFTS_KEY = "speakerShifts";
const ADDED_KEY = "speakersAdded";
const SHIFT_STEP = 0.1;
const MAX_SHIFT = 5;

/** A Chromecast, or something that works like one. Matches `Speaker` in src-tauri/src/speaker/find.rs */
export interface Speaker {
  id: string;
  name: string;
  model: string;
  host: string;
  port: number;
  tv: boolean;
}

/** Matches `News` in src-tauri/src/speaker/keeper.rs */
interface SpeakerNews {
  session: number;
  phase: "starting" | "blocked" | "playing";
  volume: number | null;
  muted: boolean;
  fixed: boolean;
}

/** Matches `Command` in src-tauri/src/speaker/mod.rs */
type SpeakerChange = { name: "volume" | "shift"; value: number } | { name: "mute"; value: boolean };

/** The sound of one video, on a speaker. */
export interface Casting {
  session: PlayerSession;
  speaker: Speaker;
  /** Undefined until the speaker has answered. */
  news?: SpeakerNews;
  /** Seconds that the sound is later than the picture. */
  shift: number;
}

/** Plays the sound of a video on a Chromecast. */
@Injectable({
  providedIn: "root",
})
export class SpeakerService {
  speakers: Speaker[] = load<Speaker[]>(ADDED_KEY, []);
  searching = false;
  /** True once a search has ended. */
  searched = false;
  casting?: Casting;

  constructor(
    private error: ErrorService,
    zone: NgZone,
  ) {
    listen<SpeakerNews>("speaker-news", ({ payload }) => {
      zone.run(() => {
        if (this.casting?.session.id === payload.session) this.casting.news = payload;
      });
    });
  }

  getFor(session: PlayerSession): Casting | undefined {
    return this.casting?.session === session ? this.casting : undefined;
  }

  async search() {
    if (this.searching) return;
    this.searching = true;
    try {
      const found = await invoke<Speaker[]>("find_speakers");
      const added = load<Speaker[]>(ADDED_KEY, []).filter((x) => !found.some((y) => y.host === x.host && y.port === x.port));
      this.speakers = [...found, ...added];
    } catch (e) {
      this.error.handleError(e, "Couldn't look for speakers");
    } finally {
      this.searching = false;
      this.searched = true;
    }
  }

  /** Returns what is wrong with the address, if anything. */
  async add(address: string): Promise<string | undefined> {
    try {
      const speaker = await invoke<Speaker>("add_speaker", { address });
      if (this.speakers.some((x) => x.host === speaker.host && x.port === speaker.port)) return undefined;
      this.speakers = [...this.speakers, speaker];
      localStorage.setItem(ADDED_KEY, JSON.stringify([...load<Speaker[]>(ADDED_KEY, []), speaker]));
      return undefined;
    } catch (e) {
      return forThisComputer(String(e));
    }
  }

  /** Resolves when the sound is back on this PC. */
  async cast(session: PlayerSession, speaker: Speaker, title: string) {
    const shift = load<Record<string, number>>(SHIFTS_KEY, {})[speaker.id] ?? 0;
    const casting: Casting = { session, speaker, shift };
    this.casting = casting;
    try {
      await invoke("cast_sound", { session: session.id, speaker, title, shift });
    } catch (e) {
      // Says in plain words what happened.
      if (this.casting === casting) this.error.info(forThisComputer(String(e)));
    } finally {
      if (this.casting === casting) this.casting = undefined;
    }
  }

  async stop() {
    this.casting = undefined;
    await invoke("stop_casting");
  }

  setVolume(volume: number) {
    const { news } = this.casting ?? {};
    if (!news || news.fixed) return;
    news.volume = Math.max(0, Math.min(100, Math.round(volume)));
    if (news.muted) this.setMuted(false);
    this.change({ name: "volume", value: news.volume });
  }

  setMuted(muted: boolean) {
    if (!this.casting?.news) return;
    this.casting.news.muted = muted;
    this.change({ name: "mute", value: muted });
  }

  /** Remembered for this speaker, as each has a delay of its own. */
  moveSound(direction: number) {
    if (!this.casting) return;
    const moved = Math.round((this.casting.shift + direction * SHIFT_STEP) * 10) / 10;
    const shift = Math.max(-MAX_SHIFT, Math.min(MAX_SHIFT, moved));
    this.casting.shift = shift;
    const shifts = { ...load<Record<string, number>>(SHIFTS_KEY, {}), [this.casting.speaker.id]: shift };
    localStorage.setItem(SHIFTS_KEY, JSON.stringify(shifts));
    this.change({ name: "shift", value: shift });
  }

  async openFirewall() {
    try {
      await invoke("open_firewall");
    } catch (e) {
      this.error.handleError(e);
    }
  }

  private change(change: SpeakerChange) {
    invoke("change_speaker", { session: this.casting?.session.id, change });
  }
}

function load<T>(key: string, otherwise: T): T {
  try {
    return JSON.parse(localStorage.getItem(key) ?? "null") ?? otherwise;
  } catch {
    return otherwise;
  }
}
