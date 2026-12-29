import { Injectable, NgZone } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Subject } from "rxjs";
import { formatLength } from "./guide/guide.service";
import { Channel } from "./models/channel";
import { MediaType } from "./models/mediaType";

/** Matches `Progress` in src-tauri/src/progress.rs. In whole seconds. */
export interface Progress {
  position: number;
  duration: number;
  finished: boolean;
  /** Since 1970. */
  updated: number;
}

/** From 0 to 100. Always enough to see. */
export function getPercent({ position, duration, finished }: Progress): number {
  return finished ? 100 : Math.max(2, (position / duration) * 100);
}

/** Knows how far the films, episodes and recordings on the screen were watched. */
@Injectable({ providedIn: "root" })
export class ProgressService {
  /** Something was watched further. */
  changed = new Subject<void>();
  private known = new Map<number, Progress>();

  constructor(zone: NgZone) {
    listen<{ id: number; progress: Progress }>("progress", ({ payload }) =>
      zone.run(() => {
        this.known.set(payload.id, payload.progress);
        this.changed.next();
      }),
    );
  }

  /** So it starts from the beginning. Of a show, that is every episode. */
  async reset(channel: Channel) {
    const ids = await invoke<number[]>("reset_progress", { channel });
    ids.forEach((id) => this.known.delete(id));
    this.changed.next();
  }

  /** Whether anything of a show was watched. */
  async isStarted(show: Channel): Promise<boolean> {
    return invoke<boolean>("is_show_started", { show }).catch(() => false);
  }

  /** Call with everything that shows it. */
  async load(channels: Channel[]) {
    const wanted = channels.filter((x) => x.media_type === MediaType.movie && x.id !== undefined);
    if (wanted.length === 0) return;
    try {
      const found = await invoke<(Progress | null)[]>("get_progress", { channels: wanted });
      wanted.forEach(({ id }, place) => {
        const progress = found[place];
        if (progress) this.known.set(id!, progress);
        else this.known.delete(id!);
      });
    } catch (e) {
      // Everything can be played without.
      console.error(e);
    }
  }

  get(channel: Channel): Progress | undefined {
    return channel.media_type === MediaType.movie ? this.known.get(channel.id!) : undefined;
  }

  /** Only when it can go on from somewhere. */
  getUnfinished(channel: Channel): Progress | undefined {
    const progress = this.get(channel);
    return progress?.finished ? undefined : progress;
  }

  /** From 0 to 100. Nothing when it was never watched. */
  getPercent(channel: Channel): number | undefined {
    const progress = this.get(channel);
    return progress && getPercent(progress);
  }

  /** Such as "23 min left". */
  describe(channel: Channel): string {
    const progress = this.get(channel);
    if (!progress) return "";
    return progress.finished ? "Watched" : `${formatLength(progress.duration - progress.position)} left`;
  }
}
