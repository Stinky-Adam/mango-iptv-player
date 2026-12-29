import { Injectable } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { PlayerService } from "../embedded-player/player.service";
import { ErrorService } from "../error.service";
import { Channel } from "../models/channel";
import { Programme } from "../models/library";
import { MediaType } from "../models/mediaType";
import { describeChannel } from "../names";
import { SavedFile, SavedService } from "../saved/saved.service";
import { formatClock, formatDate, formatDay } from "./guide.service";

/** Matches `CatchUp` in src-tauri/src/catch_up.rs */
interface CatchUp {
  channel_id: number;
  /** The version of the channel that the provider keeps. */
  from_id: number;
  days: number;
}

/** What was learned about a playlist by playing something. */
interface Experience {
  /** Which way of asking works: a place in `WAYS` in catch_up.rs. */
  way?: number;
  refused?: boolean;
}

const EXPERIENCE = "catch-up";
const DAY = 24 * 60 * 60;
/** How the reason in catch_up.rs begins when the provider doesn't allow it. */
const REFUSED = "Your provider says it has catch-up";
const LONG_MESSAGE_MS = 12_000;

/** Watching what was on earlier, on channels of which the provider keeps that for some days. */
@Injectable({ providedIn: "root" })
export class CatchUpService {
  /** The channel whose earlier programmes are in the guide. */
  shown?: number;
  /** The newest first. */
  past: { name: string; programmes: Programme[] }[] = [];
  loading = false;
  private channels = new Map<number, CatchUp>();
  private experience: Record<number, Experience> = JSON.parse(localStorage.getItem(EXPERIENCE) ?? "{}");
  private busy = false;

  constructor(
    private player: PlayerService,
    private saved: SavedService,
    private error: ErrorService,
  ) {}

  /** Call when the playlists have changed. */
  async load() {
    try {
      const found = await invoke<CatchUp[]>("get_catch_up_channels");
      this.channels = new Map(found.map((x) => [x.channel_id, x]));
    } catch (e) {
      // Everything else works without it.
      console.error(e);
    }
  }

  find(channel?: Channel): CatchUp | undefined {
    return channel?.media_type === MediaType.livestream ? this.channels.get(channel.id!) : undefined;
  }

  /** The provider didn't allow it the last time. */
  isRefused(channel: Channel): boolean {
    return !!this.experience[channel.source_id!]?.refused;
  }

  getHint(channel: Channel): string {
    if (this.isRefused(channel)) return "Your provider lists catch-up for this channel, but refused to play it the last time";
    const days = this.find(channel)?.days;
    return `Catch-up: watch what was on in the last ${days === 1 ? "day" : `${days} days`}`;
  }

  /** The earliest moment that can still be watched. */
  getEarliest(channel: Channel): number | undefined {
    const found = this.find(channel);
    return found && Date.now() / 1000 - found.days * DAY;
  }

  /** Also while it's still on. */
  canPlay(channel: Channel, programme: Programme): boolean {
    const earliest = this.getEarliest(channel);
    return earliest !== undefined && programme.start >= earliest && programme.start < Date.now() / 1000;
  }

  /** Fills the list in the guide. */
  async show(channel: Channel) {
    this.shown = channel.id;
    this.past = [];
    this.loading = true;
    try {
      const programmes = await this.getPast(channel);
      if (this.shown !== channel.id) return;
      for (const programme of programmes.reverse()) {
        const name = formatDay(programme.start);
        if (this.past[this.past.length - 1]?.name !== name) this.past.push({ name, programmes: [] });
        this.past[this.past.length - 1].programmes.push(programme);
      }
    } catch (e) {
      this.error.handleError(e, "Failed to get the earlier programmes");
    } finally {
      if (this.shown === channel.id) this.loading = false;
    }
  }

  /** The oldest first. */
  async getPast(channel: Channel): Promise<Programme[]> {
    const found = this.find(channel);
    return found ? await invoke<Programme[]>("get_past_programmes", { id: found.from_id, shownOn: channel.id }) : [];
  }

  async play(channel: Channel, programme: Programme) {
    if (this.busy) return;
    this.busy = true;
    try {
      const way = this.experience[channel.source_id!]?.way ?? 0;
      if (await this.start(channel, programme, way)) return;
      const other = await this.findWay(channel, programme);
      if (other === way || !(await this.start(channel, programme, other))) {
        this.error.info(`"${programme.title}" didn't start. Try again in a moment`);
      }
    } catch (e) {
      // Says in plain words why it isn't possible.
      this.error.info(String(e).split("\n")[0], LONG_MESSAGE_MS);
    } finally {
      this.busy = false;
    }
  }

  /** Resolves when it plays, or with false when it doesn't. */
  private async start(channel: Channel, programme: Programme, way: number): Promise<boolean> {
    const played = await this.describe(channel, programme, way);
    return await new Promise((resolve) => {
      const onResult = (works: boolean) => {
        if (works) this.learn(channel, { way });
        resolve(works);
      };
      // Closed before it began, which isn't a problem.
      this.player.play(played, { onResult }).then(() => resolve(true));
    });
  }

  private async findWay(channel: Channel, { start, stop }: Programme): Promise<number> {
    try {
      return await invoke<number>("find_catch_up_way", { id: this.find(channel)!.from_id, start, stop });
    } catch (e) {
      if (String(e).startsWith(REFUSED)) this.learn(channel, { refused: true });
      throw e;
    }
  }

  private learn(channel: Channel, experience: Experience) {
    this.experience[channel.source_id!] = experience;
    localStorage.setItem(EXPERIENCE, JSON.stringify(this.experience));
  }

  /** Isn't in any playlist, so it's made up like this. */
  private async describe(channel: Channel, programme: Programme, way: number): Promise<Channel> {
    const { start, stop, title } = programme;
    const url = await invoke<string>("get_catch_up_address", { id: this.find(channel)!.from_id, start, stop, way });
    const name = describeChannel(channel.name).title;
    return {
      id: -1,
      url,
      // With the date, as how far it was watched is remembered by name.
      name: `${title} (${name}, ${formatDate(start)} ${formatClock(start)})`,
      media_type: MediaType.movie,
      favorite: false,
      source_id: channel.source_id,
      image: channel.image,
      catchUp: { title, about: `${formatDay(start)} at ${formatClock(start)} on ${name}` },
    };
  }

  // Downloads

  private getKey(channel: Channel, programme: Programme): string {
    return `catch-up|${channel.source_id}|${channel.name}|${programme.start}`;
  }

  getDownload(channel: Channel, programme: Programme): SavedFile | undefined {
    return this.saved.find({}, this.getKey(channel, programme));
  }

  async download(channel: Channel, programme: Programme) {
    if (this.busy) return;
    this.busy = true;
    try {
      const way = await this.findWay(channel, programme);
      const found = await this.describe(channel, programme, way);
      await this.saved.add([{ channel: found, key: this.getKey(channel, programme), title: found.name }]);
    } catch (e) {
      this.error.info(String(e).split("\n")[0], LONG_MESSAGE_MS);
    } finally {
      this.busy = false;
    }
  }
}
