import { Injectable } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { Channel } from "./models/channel";
import { Artwork, Rating } from "./models/library";
import { trimLogo } from "./trim-logo";

/** Enough to fill a page quickly without asking for everything at once. */
const AT_ONCE = 6;

/** Finds what covers need: ratings, and posters for shows, as playlists only have pictures of their episodes. */
@Injectable({ providedIn: "root" })
export class PosterService {
  private found = new Map<string, Promise<unknown>>();
  private logos = new Map<string, Promise<string | undefined>>();
  private waiting: (() => void)[] = [];
  private busy = 0;

  /** Undefined when there is none. */
  get(show: Channel): Promise<string | undefined> {
    return this.find("get_poster", show);
  }

  getRating(channel: Channel): Promise<Rating | undefined> {
    return this.find("get_rating", channel);
  }

  getArtwork(channel: Channel): Promise<Artwork | undefined> {
    const { media_type: mediaType, tmdb: number } = channel;
    return this.find("get_artwork", channel, { mediaType, number });
  }

  /** After another source was chosen for it. */
  forgetArtwork() {
    for (const key of this.found.keys()) if (key.startsWith("get_artwork ")) this.found.delete(key);
  }

  /** Without the empty space around it. */
  getLogo(url: string): Promise<string | undefined> {
    let logo = this.logos.get(url);
    if (!logo) {
      logo = trimLogo(url).catch(() => {
        // Tried again the next time.
        this.logos.delete(url);
        return undefined;
      });
      this.logos.set(url, logo);
    }
    return logo;
  }

  /** After the user chose another title for it. */
  forget(channel: Channel) {
    for (const key of this.found.keys()) {
      const [, kind, ...name] = key.split(" ");
      if (kind === String(channel.media_type) && [channel.name, channel.real_name].includes(name.join(" "))) this.found.delete(key);
    }
  }

  private find<T>(command: string, channel: Channel, question: object = { channel }): Promise<T | undefined> {
    const key = `${command} ${channel.media_type} ${channel.name}`;
    let result = this.found.get(key) as Promise<T | undefined> | undefined;
    if (!result) {
      result = this.ask<T>(command, question, key);
      this.found.set(key, result);
    }
    return result;
  }

  private async ask<T>(command: string, question: object, key: string): Promise<T | undefined> {
    if (this.busy >= AT_ONCE) await new Promise<void>((resolve) => this.waiting.push(resolve));
    this.busy++;
    try {
      return (await invoke<T | null>(command, { ...question })) ?? undefined;
    } catch {
      // Without internet, for example. Tried again the next time.
      this.found.delete(key);
      return undefined;
    } finally {
      this.busy--;
      this.waiting.pop()?.();
    }
  }
}
