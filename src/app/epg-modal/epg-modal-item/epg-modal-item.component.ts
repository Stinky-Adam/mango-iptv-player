import { Component, Input } from "@angular/core";
import { EPG } from "../../models/epg";
import { MemoryService } from "../../memory.service";
import { invoke } from "@tauri-apps/api/core";
import { EPGNotify } from "../../models/epgNotify";
import { ErrorService } from "../../error.service";
import { Channel } from "../../models/channel";
import { MediaType } from "../../models/mediaType";
import { SavedFile, SavedService } from "../../saved/saved.service";
import { save } from "@tauri-apps/plugin-dialog";
import { PlayerService } from "../../embedded-player/player.service";
import { getDateFormatted, getExtension, sanitizeFileName } from "../../utils";

@Component({
  selector: "app-epg-modal-item",
  templateUrl: "./epg-modal-item.component.html",
  styleUrl: "./epg-modal-item.component.css",
})
export class EpgModalItemComponent {
  constructor(
    public memory: MemoryService,
    private error: ErrorService,
    private saved: SavedService,
    private player: PlayerService,
  ) { }
  @Input()
  epg?: EPG;
  @Input()
  name?: string;
  @Input()
  sourceId?: number;
  @Input()
  channelId?: number;
  playing: boolean = false;

  notificationOn(): boolean {
    return this.memory.Watched_epgs.has(this.epg!.epg_id);
  }

  async toggleNotification() {
    if (this.memory.LoadingNotification || !this.memory.Settings.enable_tray_icon) return;
    this.memory.LoadingNotification = true;
    if (!this.notificationOn()) {
      try {
        await invoke("add_epg", { epg: this.epg_to_epgNotify(this.epg!) });
        this.error.success("Added notification successfully");
      } catch (e) {
        this.error.handleError(e);
      }
    } else {
      try {
        await invoke("remove_epg", { epgId: this.epg?.epg_id });
        this.error.success("Removed notification successfully");
      } catch (e) {
        this.error.handleError(e);
      }
    }
    await this.memory.get_epg_ids();
    this.memory.LoadingNotification = false;
  }

  epg_to_epgNotify(epg: EPG): EPGNotify {
    return {
      channel_name: this.name!,
      epg_id: epg.epg_id,
      start_timestamp: epg.start_timestamp,
      title: epg.title,
    };
  }

  async timeshift() {
    if (this.playing) return;
    this.playing = true;
    let channel: Channel = {
      id: -1,
      url: this.epg?.timeshift_url,
      name: this.epg?.title,
      media_type: MediaType.movie,

      favorite: false,
      source_id: this.sourceId,
    };
    // The guide would cover the video.
    if (this.memory.Settings.embedded_player) this.memory.ModalRef?.close("close");
    await this.player.play(channel);
    this.playing = false;
  }

  downloading() {
    return !!this.file && this.saved.isUnfinished(this.file);
  }

  getDownloadId() {
    return `${this.channelId}-${this.epg?.epg_id}`;
  }

  async downloadTimeshift() {
    let file = undefined;
    if (this.memory.IsContainer || this.memory.Settings.always_ask_save) {
      file = await save({
        canCreateDirectories: true,
        title: "Select where to save catchback",
        defaultPath: `${sanitizeFileName(this.epg?.title!)}_${getDateFormatted()}.${getExtension(this.epg?.timeshift_url!)}`,
      });
      if (!file) {
        return;
      }
    }
    if (this.downloading()) return;
    let channel: Channel = {
      id: this.channelId,
      url: this.epg?.timeshift_url,
      name: this.epg?.title,
      media_type: MediaType.movie,
      favorite: false,
      source_id: this.sourceId,
    };
    await this.saved.add([{ channel, key: this.getDownloadId(), path: file }]);
  }

  private get file(): SavedFile | undefined {
    return this.saved.find({}, this.getDownloadId());
  }

  get progress(): number {
    return this.saved.getPercent(this.file) ?? 0;
  }

  async cancelTimeshiftDownload() {
    if (this.file) await this.saved.cancel([this.file]);
  }

}
