import { Injectable, NgZone } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Subject } from "rxjs";
import { Channel } from "../models/channel";
import { NowPlaying, Programme } from "../models/library";
import { MediaType } from "../models/mediaType";

const TICK_MS = 20_000;
const CHECK_FOR_NEW_GUIDE_MS = 60 * 60 * 1000;

/** Knows what is on now for the channels on the screen. */
@Injectable({ providedIn: "root" })
export class GuideService {
  /** Seconds since 1970, a bit behind. */
  time = Date.now() / 1000;
  /** There is a new guide. */
  updated = new Subject<void>();
  private playing = new Map<number, NowPlaying>();
  private shown: number[] = [];

  constructor(private zone: NgZone) {
    listen("guide-updated", () =>
      this.zone.run(() => {
        this.reload();
        this.updated.next();
      }),
    );
    setInterval(() => this.tick(), TICK_MS);
    setInterval(() => this.refresh(), CHECK_FOR_NEW_GUIDE_MS);
  }

  /** Downloads a new guide when the current one is old. */
  async refresh(force = false) {
    try {
      await invoke("refresh_guide", { force });
    } catch (e) {
      // The app works without a guide too.
      console.error(e);
    }
  }

  /** Whether there is a guide at all: not every playlist has one. */
  async isThere(): Promise<boolean> {
    try {
      return await invoke<boolean>("has_guide");
    } catch (e) {
      console.error(e);
      return false;
    }
  }

  /** Call with everything on the screen. Only looks up what is new. */
  async show(channels: Channel[]) {
    this.shown = channels
      .filter((x) => x.media_type === MediaType.livestream && x.id !== undefined && x.id > 0)
      .map((x) => x.id!);
    await this.look(this.shown.filter((id) => !this.playing.has(id)));
  }

  get(channel?: Channel): NowPlaying | undefined {
    return channel?.media_type === MediaType.livestream ? this.playing.get(channel.id!) : undefined;
  }

  getProgress(programme: Programme): number {
    const done = (this.time - programme.start) / (programme.stop - programme.start);
    return Math.min(1, Math.max(0, done)) * 100;
  }

  private tick() {
    this.time = Date.now() / 1000;
    const over = this.shown.filter((id) => {
      const { now, next } = this.playing.get(id) ?? {};
      return (now && now.stop <= this.time) || (!now && next && next.start <= this.time);
    });
    this.look(over);
  }

  /** After a refresh, as another channel can have the same number then. */
  forget() {
    this.playing.clear();
  }

  private reload() {
    this.playing.clear();
    this.look(this.shown);
  }

  private async look(ids: number[]) {
    if (ids.length === 0) return;
    try {
      const found = await invoke<NowPlaying[]>("get_now_playing", { channelIds: ids });
      ids.forEach((id) => this.playing.set(id, { channel_id: id }));
      found.forEach((x) => this.playing.set(x.channel_id, x));
    } catch (e) {
      console.error(e);
    }
  }
}

const TIME = new Intl.DateTimeFormat("en-GB", { hour: "2-digit", minute: "2-digit" });
const DAY = new Intl.DateTimeFormat("en-GB", { weekday: "long", day: "numeric", month: "long" });

/** Such as 28 December. */
const DATE = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "long" });

export const formatDate = (seconds: number) => DATE.format(seconds * 1000);

export const formatClock = (seconds: number) => TIME.format(seconds * 1000);

/** Such as 11am or 9:30pm. */
export function formatShortClock(seconds: number): string {
  const date = new Date(seconds * 1000);
  const minutes = date.getMinutes();
  const past = minutes ? `:${String(minutes).padStart(2, "0")}` : "";
  return `${date.getHours() % 12 || 12}${past}${date.getHours() < 12 ? "am" : "pm"}`;
}

/** Such as 45 min or 1 hr 30 min. */
export function formatLength(seconds: number): string {
  const minutes = Math.max(1, Math.round(seconds / 60));
  const days = Math.floor(minutes / 1440);
  const hours = Math.floor((minutes % 1440) / 60);
  const parts = [
    days ? `${days} day${days > 1 ? "s" : ""}` : "",
    hours ? `${hours} hr` : "",
    minutes % 60 && !days ? `${minutes % 60} min` : "",
  ];
  return parts.filter(Boolean).join(" ");
}

/** Such as Sat 26 Dec, for where little fits. */
export const SHORT_DAY = new Intl.DateTimeFormat("en-GB", { weekday: "short", day: "numeric", month: "short" });

export function formatDay(seconds: number, format = DAY): string {
  const day = new Date(seconds * 1000).toDateString();
  if (day === new Date().toDateString()) return "Today";
  if (day === new Date(Date.now() + 86_400_000).toDateString()) return "Tomorrow";
  if (day === new Date(Date.now() - 86_400_000).toDateString()) return "Yesterday";
  return format.format(seconds * 1000);
}
