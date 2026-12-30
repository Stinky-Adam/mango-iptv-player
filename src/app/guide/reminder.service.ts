import { Injectable } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { Subject } from "rxjs";
import { ErrorService } from "../error.service";
import { MemoryService } from "../memory.service";
import { Channel } from "../models/channel";
import { EPGNotify } from "../models/epgNotify";
import { Programme } from "../models/library";
import { describeChannel } from "../names";

/** In minutes before the start. */
const CHOICES = [0, 5, 15, 30];

export interface ReminderQuestion {
  channel: Channel;
  programme: Programme;
  /** Where the menu opens. */
  x: number;
  y: number;
}

/** Tells that a programme starts, or is about to. Needs the tray icon. */
@Injectable({ providedIn: "root" })
export class ReminderService {
  /** Opens the menu with the choices. */
  readonly asked = new Subject<ReminderQuestion>();

  constructor(
    private memory: MemoryService,
    private error: ErrorService,
  ) {}

  get possible(): boolean {
    return this.memory.Settings.enable_tray_icon;
  }

  load() {
    this.memory.loadReminders().catch((e) => console.error(e));
  }

  /** Stays the same when the playlist is refreshed, or the channel gets another name. */
  private getId(channel: Channel, programme: Programme): string {
    return `${channel.real_name ?? channel.name}|${programme.start}`;
  }

  /** How many minutes before the start. Nothing without a reminder. */
  get(channel: Channel, programme: Programme): number | undefined {
    return this.memory.reminders.get(this.getId(channel, programme));
  }

  has(channel: Channel, programme: Programme): boolean {
    return this.get(channel, programme) !== undefined;
  }

  /** Only moments that are still to come. */
  getChoices(programme: Programme): number[] {
    return CHOICES.filter((x) => x === 0 || programme.start - x * 60 > Date.now() / 1000);
  }

  /** How many minutes before the start there still are, for a number of their own. */
  getMost(programme: Programme): number {
    return Math.max(0, Math.ceil((programme.start - Date.now() / 1000) / 60) - 1);
  }

  /** The one that was set, if it isn't one of the choices. */
  getOwn(channel: Channel, programme: Programme): number | undefined {
    const minutes = this.get(channel, programme);
    return minutes === undefined || CHOICES.includes(minutes) ? undefined : minutes;
  }

  describe(minutes: number): string {
    return minutes === 0 ? "When it starts" : `${minutes} minute${minutes === 1 ? "" : "s"} before`;
  }

  getHint(channel: Channel, programme: Programme): string {
    if (!this.possible) return 'Turn on "Keep running when closed" in the settings to use reminders';
    const minutes = this.get(channel, programme);
    return minutes === undefined ? "Remind me" : `Reminder: ${this.describe(minutes).toLowerCase()}. Click to change it`;
  }

  /** Below the button that was pressed. */
  ask(event: Event, channel: Channel, programme: Programme) {
    event.stopPropagation();
    const { left, bottom } = (event.currentTarget as HTMLElement).getBoundingClientRect();
    this.asked.next({ channel, programme, x: left, y: bottom + 4 });
  }

  /** Also replaces the one there was. */
  async set(channel: Channel, programme: Programme, minutes: number) {
    const epg: EPGNotify = {
      epg_id: this.getId(channel, programme),
      title: programme.title,
      channel_name: describeChannel(channel.name).title,
      start_timestamp: programme.start,
      minutes_before: minutes,
    };
    const moment = minutes === 0 ? "when" : this.describe(minutes);
    await this.change(() => invoke("add_epg", { epg }), `You will be reminded ${moment} "${programme.title}" starts`);
  }

  async remove(channel: Channel, programme: Programme) {
    await this.change(() => invoke("remove_epg", { epgId: this.getId(channel, programme) }), "Reminder removed");
  }

  private async change(action: () => Promise<unknown>, done: string) {
    if (this.memory.LoadingNotification) return;
    this.memory.LoadingNotification = true;
    try {
      await action();
      this.error.success(done);
      await this.memory.loadReminders();
    } catch (e) {
      this.error.handleError(e);
    }
    this.memory.LoadingNotification = false;
  }
}
