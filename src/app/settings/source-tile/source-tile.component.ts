import { Component, Input, OnDestroy, OnInit } from "@angular/core";
import { Subscription } from "rxjs";
import { ExtraGuideModalComponent } from "../../guide/extra-guide-modal.component";
import { GuideService } from "../../guide/guide.service";
import { GuideInfo } from "../../models/library";
import { Source, Login } from "../../models/source";
import { SourceType } from "../../models/sourceType";
import { invoke } from "@tauri-apps/api/core";
import { RefreshService } from "../../refresh/refresh.service";
import { MemoryService } from "../../memory.service";
import { EditChannelModalComponent } from "../../edit-channel-modal/edit-channel-modal.component";
import { ChannelActionsService } from "../../channel-actions.service";
import { IconName } from "../../icon/icon.component";
import { SECTIONS } from "../../sidebar/sidebar.component";
import { EditGroupModalComponent } from "../../edit-group-modal/edit-group-modal.component";
import { ImportModalComponent } from "../../import-modal/import-modal.component";
import { open, save } from "@tauri-apps/plugin-dialog";
import { ConfirmService } from "../../confirm.service";
import { CHANNEL_EXTENSION, FAVS_BACKUP, PLAYLIST_EXTENSION } from "../../models/extensions";
import { sanitizeFileName } from "../../utils";

const DAY_MS = 86_400_000;

@Component({
  selector: "app-source-tile",
  templateUrl: "./source-tile.component.html",
  styleUrl: "./source-tile.component.css",
})
export class SourceTileComponent implements OnInit, OnDestroy {
  @Input("source")
  source?: Source;
  /** What the provider says, once it has answered. */
  @Input() login?: Login;
  /** How many channels, films and shows it has. */
  counts: { name: string; total: number }[] = [];
  /** Where its channels get their TV guide. */
  guide?: GuideInfo;
  private subscription?: Subscription;
  /** Hidden at first. The address can contain the login too. */
  showLogin = false;
  typeNames: Record<number, string> = {
    [SourceType.M3U]: "Playlist file",
    [SourceType.M3ULink]: "Playlist link",
    [SourceType.Xtream]: "Xtream login",
    [SourceType.Custom]: "Your own channels",
  };
  sourceTypeEnum = SourceType;
  editing = false;
  editableSource: Source = {};
  defaultUserAgent = "MangoIPTV";

  constructor(
    public memory: MemoryService,
    private actions: ChannelActionsService,
    public refresher: RefreshService,
    private confirm: ConfirmService,
    private guides: GuideService,
  ) { }

  ngOnDestroy() {
    this.subscription?.unsubscribe();
  }

  async ngOnInit() {
    this.loadGuide();
    this.subscription = this.guides.updated.subscribe(() => this.loadGuide());
    try {
      const totals = await invoke<Record<number, number>>("get_totals", { sourceIds: [this.source!.id] });
      this.counts = SECTIONS.filter((x) => totals[x.type]).map((x) => ({ name: x.name, total: totals[x.type] }));
    } catch (e) {
      // The rest is just as useful without.
      console.error(e);
    }
  }

  private async loadGuide() {
    try {
      this.guide = await invoke<GuideInfo>("get_guide_info", { sourceId: this.source!.id });
    } catch (e) {
      console.error(e);
    }
  }

  /** Where the guide comes from. */
  get guideOrigin(): string {
    const { own, added, guides } = this.guide!;
    const yours = guides.length > 1 ? "your own guides" : "your own guide";
    if (added) return own ? `${added.toLocaleString("en-GB")} from ${yours}` : `From ${yours}`;
    if (guides.length) return `${yours[0].toUpperCase() + yours.slice(1)} ${guides.length > 1 ? "add" : "adds"} nothing now`;
    return own ? "From your provider" : "Your provider has none";
  }

  /** Adds one, or removes it. */
  changeGuide() {
    const modal = this.actions.openModal(ExtraGuideModalComponent, "ExtraGuideModal", { backdrop: "static", size: "md" });
    Object.assign(modal.componentInstance, { source: this.source, guides: this.guide?.guides ?? [] });
  }

  get icon(): IconName {
    const icons: Record<number, IconName> = {
      [SourceType.M3U]: "file",
      [SourceType.M3ULink]: "link",
      [SourceType.Xtream]: "user",
      [SourceType.Custom]: "edit",
    };
    return icons[this.source!.source_type!];
  }

  /** What is hidden at first. */
  get secret(): string {
    if (this.source?.source_type === SourceType.Xtream) return "address and login";
    return this.source?.source_type === SourceType.M3U ? "where the file is" : "address";
  }

  get daysLeft(): number {
    return Math.floor((this.login!.expires! * 1000 - Date.now()) / DAY_MS);
  }

  /** Such as "3 months left". */
  get timeLeft(): string {
    const days = this.daysLeft;
    if (days < 0) return "Expired";
    if (days === 0) return "Ends today";
    if (days < 60) return `${days} ${days === 1 ? "day" : "days"} left`;
    if (days < 730) return `${Math.floor(days / 30.4)} months left`;
    return `${Math.floor(days / 365)} years left`;
  }

  /** Such as "2 hours ago". */
  get refreshed(): string {
    if (!this.source?.last_updated) return "Not yet";
    const minutes = Math.floor((Date.now() - this.source.last_updated * 1000) / 60_000);
    const say = (count: number, what: string) => `${count} ${what}${count === 1 ? "" : "s"} ago`;
    if (minutes < 1) return "Just now";
    if (minutes < 60) return say(minutes, "minute");
    if (minutes < 48 * 60) return say(Math.floor(minutes / 60), "hour");
    return say(Math.floor(minutes / 1440), "day");
  }

  get custom() {
    return this.source?.source_type === SourceType.Custom;
  }

  async delete() {
    const sure = await this.confirm.ask({
      title: `Delete "${this.source?.name}"?`,
      text: "Its favourites and history go too. This can't be undone.",
      ok: "Delete this playlist",
      cancel: "Keep it",
    });
    if (!sure) return;
    await this.memory.tryIPC("The playlist is deleted", "The playlist couldn't be deleted", () =>
      invoke("delete_source", { id: this.source?.id }),
    );
    this.memory.RefreshSources.next(true);
  }

  async toggleEnabled() {
    const on = !this.source?.enabled;
    const name = this.source?.name;
    await this.memory.tryIPC(`"${name}" is turned ${on ? "on" : "off"}`, "That couldn't be changed", () =>
      invoke("toggle_source", { value: on, sourceId: this.source?.id }),
    );
    this.memory.RefreshSources.next(true);
  }

  addCustomChannel() {
    const modal = this.actions.openModal(EditChannelModalComponent, "EditCustomChannelModal");
    modal.componentInstance.channel.data.source_id = this.source?.id;
  }

  addCustomGroup() {
    const modal = this.actions.openModal(EditGroupModalComponent, "EditCustomGroupModal");
    modal.componentInstance.group.source_id = this.source?.id;
  }

  import() {
    const modal = this.actions.openModal(ImportModalComponent, "ImportModalComponent");
    modal.componentInstance.source_id = this.source?.id;
  }

  async share() {
    let file = await save({
      canCreateDirectories: true,
      title: "Choose where to save it",
      defaultPath: sanitizeFileName(this.source?.name!) + PLAYLIST_EXTENSION,
    });
    if (file) {
      await this.memory.tryIPC(
        `Saved to ${file}`,
        "That couldn't be saved",
        () => invoke("share_custom_source", { source: this.source, path: file }),
      );
    }
  }

  edit() {
    this.editableSource = { ...this.source };
    this.editing = true;
  }

  async save() {
    await this.memory.tryIPC("Your changes are saved", "Your changes couldn't be saved", async () => {
      this.editableSource.user_agent = this.editableSource.user_agent?.trim();
      this.editableSource.stream_user_agent = this.editableSource.stream_user_agent?.trim();
      if (this.editableSource.user_agent == "") this.editableSource.user_agent = undefined;
      if (this.editableSource.stream_user_agent == "")
        this.editableSource.stream_user_agent = undefined;
      await invoke("update_source", { source: this.editableSource });
      this.source = this.editableSource;
      this.editing = false;
      this.editableSource = {};
    });
  }

  async browse() {
    const file = await open({
      multiple: false,
      directory: false,
      title: "Choose the new playlist file",
      filters: [{ name: "Playlists", extensions: ["m3u", "m3u8"] }],
    });
    if (file) {
      this.editableSource.url = file;
    }
  }

  cancel() {
    this.editableSource = {};
    this.editing = false;
  }

  async backupFavs() {
    const file = await save({
      canCreateDirectories: true,
      title: "Choose where to save your favourites",
      defaultPath: `${sanitizeFileName(this.source?.name!)}_favourites${FAVS_BACKUP}`,
    });
    if (file) {
      await this.memory.tryIPC(
        "Your favourites are backed up",
        "Your favourites couldn't be backed up",
        async () => {
          await invoke("backup_favs", { id: this.source?.id, path: file });
        },
      );
    }
  }

  async restoreFavs() {
    const file = await open({
      canCreateDirectories: false,
      title: "Choose a backup of your favourites",
      directory: false,
      multiple: false,
      filters: [{ name: "Favourites", extensions: ["otvf"] }],
    });
    if (file) {
      await this.memory.tryIPC(
        "Your favourites are back",
        "Your favourites couldn't be put back",
        async () => {
          await invoke("restore_favs", { id: this.source?.id, path: file });
        },
      );
    }
  }
}
