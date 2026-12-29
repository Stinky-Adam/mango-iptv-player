import { Injectable, NgZone } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { ErrorService } from "../error.service";
import { Channel } from "../models/channel";
import { Programme } from "../models/library";
import { SavedService } from "../saved/saved.service";
import { formatClock, formatDay } from "./guide.service";
import { ON_MAC } from "../platform";

const LEAVE_ON = ON_MAC
  ? "Leave this Mac on with its lid open, and Mango IPTV Player running"
  : "Leave this PC on and Mango IPTV Player running";

/** Matches `Scheduled` in src-tauri/src/scheduled.rs */
export interface Scheduled {
  id: number;
  source_id: number;
  channel_name: string;
  image: string | null;
  title: string;
  start: number;
  stop: number;
  problem: string | null;
  /** Where it's being recorded to. */
  path: string | null;
  /** It should be recording, but the channel hasn't opened yet. */
  opening: boolean;
}

const getKey = (sourceId: number | undefined, name: string | undefined, start: number) => `${sourceId}|${name}|${start}`;

/** Programmes that are recorded when they're on. */
@Injectable({ providedIn: "root" })
export class ScheduleService {
  items: Scheduled[] = [];
  private byKey = new Map<string, Scheduled>();
  private busy = false;

  constructor(
    private error: ErrorService,
    private saved: SavedService,
    zone: NgZone,
  ) {
    listen("scheduled", () => zone.run(() => this.load()));
    listen<{ title: string }>("scheduled-soon", ({ payload }) => zone.run(() => this.warn(payload.title)));
    listen<{ title: string; path: string | null; problem: string | null }>("scheduled-finished", ({ payload }) =>
      zone.run(() => this.tell(payload)),
    );
    this.load();
  }

  async load() {
    try {
      this.items = await invoke<Scheduled[]>("get_scheduled");
      const waiting = this.items.filter((x) => !x.problem);
      this.byKey = new Map(waiting.map((x) => [getKey(x.source_id, x.channel_name, x.start), x]));
    } catch (e) {
      this.error.handleError(e, "Your scheduled recordings can't be listed");
    }
  }

  find(channel: Channel, programme: Programme): Scheduled | undefined {
    return this.byKey.get(getKey(channel.source_id, channel.real_name ?? channel.name, programme.start));
  }

  getHint(channel: Channel, programme: Programme): string {
    const item = this.find(channel, programme);
    if (item?.path) return "Stop recording. What there is so far is kept";
    return item ? "Don't record this" : "Record this";
  }

  async toggle(channel: Channel, programme: Programme) {
    const item = this.find(channel, programme);
    if (item) await this.cancel(item);
    else await this.add(channel, programme);
  }

  private async add(channel: Channel, programme: Programme) {
    if (this.busy) return;
    this.busy = true;
    try {
      await invoke("add_scheduled", { channel, programme });
      await this.load();
      const day = formatDay(programme.start);
      const time = `${day === "Today" || day === "Tomorrow" ? day.toLowerCase() : `on ${day}`} at ${formatClock(programme.start)}`;
      const when = programme.start * 1000 <= Date.now() ? "now" : time;
      this.error.successWithButton(
        `"${programme.title}" will be recorded ${when}. ${LEAVE_ON}`,
        "Open Recordings",
        () => this.saved.open("recordings"),
      );
    } catch (e) {
      // Says in plain words why it can't.
      this.error.info(String(e));
    } finally {
      this.busy = false;
    }
  }

  /** Or takes one that went wrong off the list. */
  async cancel(item: Scheduled) {
    try {
      await invoke("cancel_scheduled", { id: item.id });
      await this.load();
      if (!item.problem && !item.path) this.error.success(`"${item.title}" won't be recorded`);
    } catch (e) {
      this.error.handleError(e, "The recording couldn't be cancelled");
    }
  }

  private warn(title: string) {
    this.error.info(`"${title}" starts recording in a minute. Your provider has no stream to spare, so a video that plays closes then`);
  }

  private async tell({ title, path, problem }: { title: string; path: string | null; problem: string | null }) {
    await this.saved.load();
    const what = path ? `Recorded "${title}"` : `"${title}" wasn't recorded`;
    this.error.successWithButton(problem ? `${what}. ${problem}` : what, "Open Recordings", () =>
      this.saved.open("recordings", path ?? undefined),
    );
  }
}
