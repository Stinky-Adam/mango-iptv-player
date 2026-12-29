import { Component, OnInit } from "@angular/core";
import { NgbActiveModal } from "@ng-bootstrap/ng-bootstrap";
import { invoke } from "@tauri-apps/api/core";
import { ChannelActionsService } from "../channel-actions.service";
import { ErrorService } from "../error.service";
import { Channel } from "../models/channel";
import { MediaType } from "../models/mediaType";
import { Edit } from "./edit-info-modal.component";

interface Edited {
  /** Without an id when it's no longer in the playlist. */
  channel: Channel;
  edit: Edit;
}

/** Everything that was changed with "Edit info", to change it again or put it back. */
@Component({
  selector: "app-edited-modal",
  templateUrl: "./edited-modal.component.html",
  styleUrl: "./edited-modal.component.css",
})
export class EditedModalComponent implements OnInit {
  tabs = [
    { type: MediaType.livestream, name: "Channels", none: "channels" },
    { type: MediaType.movie, name: "Movies", none: "movies" },
    { type: MediaType.serie, name: "Series", none: "series" },
  ];
  tab = this.tabs[0];
  all?: Edited[];
  broken = new Set<string>();

  constructor(
    public activeModal: NgbActiveModal,
    private actions: ChannelActionsService,
    private error: ErrorService,
  ) {}

  async ngOnInit() {
    await this.load();
    // Opens where there is something.
    this.tab = this.tabs.find((x) => this.get(x.type).length > 0) ?? this.tab;
  }

  get(type: MediaType): Edited[] {
    return this.all?.filter((x) => x.channel.media_type === type) ?? [];
  }

  getKey({ channel }: Edited): string {
    return `${channel.source_id} ${channel.real_name ?? channel.name}`;
  }

  about({ channel, edit }: Edited): string {
    const live = channel.media_type === MediaType.livestream;
    const changed = [
      edit.name && "name",
      edit.imdb_id ? "title" : edit.image && (live ? "logo" : "cover"),
      edit.guide && `TV guide (${edit.guide.name})`,
    ].filter((x) => x);
    const text = `Changed: ${changed.join(", ")}`;
    if (!channel.id) return `${text}. No longer in your playlist`;
    return channel.real_name ? `${text}. In your playlist: ${channel.real_name}` : text;
  }

  async edit({ channel }: Edited) {
    await this.actions.editInfo(channel);
    await this.load();
  }

  async restore({ channel }: Edited) {
    if (await this.actions.restoreInfo(channel)) await this.load();
  }

  private async load() {
    try {
      this.all = await invoke<Edited[]>("get_edited");
    } catch (e) {
      this.all ??= [];
      this.error.handleError(e, "Failed to list what you edited");
    }
  }
}
