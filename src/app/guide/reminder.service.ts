import { Injectable } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { ErrorService } from "../error.service";
import { MemoryService } from "../memory.service";
import { Channel } from "../models/channel";
import { EPGNotify } from "../models/epgNotify";
import { Programme } from "../models/library";
import { describeChannel } from "../names";

/** Tells when a programme starts. Needs the tray icon. */
@Injectable({ providedIn: "root" })
export class ReminderService {
  constructor(
    private memory: MemoryService,
    private error: ErrorService,
  ) {}

  get possible(): boolean {
    return this.memory.Settings.enable_tray_icon;
  }

  load() {
    this.memory.get_epg_ids().catch((e) => console.error(e));
  }

  /** Stays the same when the playlist is refreshed. */
  private getId(channel: Channel, programme: Programme): string {
    return `${channel.name}|${programme.start}`;
  }

  has(channel: Channel, programme: Programme): boolean {
    return this.memory.Watched_epgs.has(this.getId(channel, programme));
  }

  getHint(channel: Channel, programme: Programme): string {
    if (!this.possible) return 'Turn on "Keep running when closed" in the settings to use reminders';
    return this.has(channel, programme) ? "Remove the reminder" : "Remind me when it starts";
  }

  async toggle(channel: Channel, programme: Programme) {
    if (this.memory.LoadingNotification) return;
    this.memory.LoadingNotification = true;
    const id = this.getId(channel, programme);
    try {
      if (this.has(channel, programme)) {
        await invoke("remove_epg", { epgId: id });
        this.error.success("Reminder removed");
      } else {
        const epg: EPGNotify = {
          epg_id: id,
          title: programme.title,
          channel_name: describeChannel(channel.name).title,
          start_timestamp: programme.start,
        };
        await invoke("add_epg", { epg });
        this.error.success(`You will be reminded when "${programme.title}" starts`);
      }
      await this.memory.get_epg_ids();
    } catch (e) {
      this.error.handleError(e);
    }
    this.memory.LoadingNotification = false;
  }
}
