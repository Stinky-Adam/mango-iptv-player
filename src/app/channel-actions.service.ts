import { Injectable } from "@angular/core";
import { MatMenuTrigger } from "@angular/material/menu";
import { Router } from "@angular/router";
import { NgbModal, NgbModalOptions, NgbModalRef } from "@ng-bootstrap/ng-bootstrap";
import { invoke } from "@tauri-apps/api/core";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { save } from "@tauri-apps/plugin-dialog";
import { ActiveToast, ToastrService } from "ngx-toastr";
import { Subject } from "rxjs";
import { ConfirmService } from "./confirm.service";
import { DeleteGroupModalComponent } from "./delete-group-modal/delete-group-modal.component";
import { EditChannelModalComponent } from "./edit-channel-modal/edit-channel-modal.component";
import { EditGroupModalComponent } from "./edit-group-modal/edit-group-modal.component";
import { PlayerService } from "./embedded-player/player.service";
import { EditInfoModalComponent, EditResult, getRestoreQuestion } from "./edit-info/edit-info-modal.component";
import { PosterService } from "./poster.service";
import { ErrorService, PROBLEM_MS } from "./error.service";
import { MemoryService } from "./memory.service";
import { Channel } from "./models/channel";
import { CHANNEL_EXTENSION, GROUP_EXTENSION } from "./models/extensions";
import { MediaType } from "./models/mediaType";
import { splitYear } from "./names";
import { NewModalComponent } from "./new-modal/new-modal.component";
import { Part, ProgressService } from "./progress.service";
import { getSeasonName, ResetModalComponent } from "./reset-modal/reset-modal.component";
import { DownloadModalComponent, DownloadSeason } from "./saved/download-modal.component";
import { formatEpisode, NewDownload, SavedService } from "./saved/saved.service";
import { sanitizeFileName } from "./utils";

/** Everything that can be done with a channel, film, show or category. */
@Injectable({ providedIn: "root" })
export class ChannelActionsService {
  /** Something started playing, also when it's the next episode. */
  watched = new Subject<Channel>();
  /** It became a favourite, or no longer is. */
  starred = new Subject<Channel>();
  /** Its name, picture or title was changed. */
  edited = new Subject<Channel>();
  /** The main page has to open it, whatever is on it now. */
  readonly chosen = new Subject<Channel>();

  constructor(
    private memory: MemoryService,
    private toastr: ToastrService,
    private error: ErrorService,
    private modal: NgbModal,
    private saved: SavedService,
    private player: PlayerService,
    private progress: ProgressService,
    private confirm: ConfirmService,
    private posters: PosterService,
    private router: Router,
  ) {}

  isPlaying(channel: Channel): boolean {
    return this.memory.Playing.has(this.getPlayingKey(channel)) || !!this.player.find(channel);
  }

  /** Whether the next thing to play is for Multiview. */
  isChoosing(): boolean {
    return !!this.player.choosing;
  }

  async play(channel: Channel, { record = false, safeMode = false, fromStart = false } = {}) {
    const playing = this.player.find(channel);
    if (playing && this.player.choosing) {
      this.toastr.info("That one is already playing. Pick another channel");
      return;
    }
    if (playing && !safeMode) {
      await this.player.setMini(false);
      if (record && !playing.recording) await this.player.toggleRecording(playing);
      if (fromStart) await this.player.send("seek_embedded", playing, { seconds: 0 });
      return;
    }
    const key = this.getPlayingKey(channel);
    if (this.memory.Playing.has(key)) {
      await this.cancelPlay(channel);
      return;
    }
    const recordPath = record ? await this.player.chooseRecordPath(channel) : undefined;
    if (recordPath === null) return;
    // The player itself knows what is playing inside the app.
    const separate = !this.memory.Settings.embedded_player && !this.player.choosing;
    if (separate) this.memory.Playing.add(key);
    const played = await this.player.play(channel, { record, recordPath, safeMode, fromStart });
    if (separate) this.memory.Playing.delete(key);
    // The player inside the app does this itself as soon as there is a picture.
    if (played && separate) this.markWatched(channel);
  }

  markWatched(channel: Channel) {
    if (channel.id === undefined || channel.id < 0) return;
    this.watched.next(channel);
    invoke("add_last_watched", { id: channel.id }).catch((e) => this.error.handleError(e));
  }

  canAddToMultiview(channel: Channel): boolean {
    return (
      this.player.hasRoom &&
      !this.player.find(channel) &&
      (channel.media_type === MediaType.livestream || channel.media_type === MediaType.movie)
    );
  }

  async addToMultiview(channel: Channel) {
    this.player.choosing = {};
    await this.play(channel);
  }

  async toggleFavorite(channel: Channel) {
    const favorite = !channel.favorite;
    try {
      await invoke(favorite ? "favorite_channel" : "unfavorite_channel", { channelId: channel.id });
      channel.favorite = favorite;
      this.starred.next(channel);
      this.toastr.success(
        `${favorite ? "Added" : "Removed"} "${channel.name}" ${favorite ? "to" : "from"} favourites`,
      );
    } catch (e) {
      this.error.handleError(e, `Failed to change "${channel.name}"`);
    }
  }

  /** A category is only hidden for one section: it can also hold films. */
  async toggleHidden(channel: Channel, section: MediaType) {
    const hidden = !channel.hidden;
    const group = channel.media_type === MediaType.group;
    try {
      if (group) await this.hideGroup(channel.id!, hidden, section);
      else await invoke("hide_channel", { id: channel.id, hidden });
      channel.hidden = hidden;
      this.toastr.success(
        hidden ? `"${channel.name}" is hidden. You can find it in the settings, under "Hidden"` : `"${channel.name}" is back in the list`,
      );
      this.memory.Refresh.next(false);
    } catch (e) {
      this.error.handleError(e, `Failed to change "${channel.name}"`);
    }
  }

  async hideGroup(id: number, hidden: boolean, section: MediaType) {
    await invoke("hide_group", { id, hidden, mediaType: section });
  }

  /** Always asks first. Of a show, or one of its episodes, also what: that episode, the season or everything. */
  async resetProgress(channel: Channel, season?: number) {
    let { title } = splitYear(channel.name);
    try {
      const resettable = await this.progress.getResettable(channel, season);
      let part: Part | undefined;
      if (resettable) {
        const modal = this.openModal(ResetModalComponent, "ResetModal", { centered: true, size: "md" });
        modal.componentInstance.resettable = resettable;
        part = await modal.result.catch(() => undefined);
        if (!part) return;
        title = splitYear(resettable.show.name).title;
      } else {
        const text = `This forgets how far you got in "${title}". It can't be undone.`;
        if (!(await this.confirm.ask({ title: "Reset progress?", text, ok: "Reset", icon: "history" }))) return;
      }
      await this.progress.reset(channel, part);
      const what = !part || part.season === undefined ? "" : part.episode === undefined ? getSeasonName(part.season) : formatEpisode(part.season, part.episode);
      this.toastr.success(`${what ? what + " of " : ""}"${title}" starts from the beginning again`);
    } catch (e) {
      this.error.handleError(e, `Failed to reset "${title}"`);
    }
  }

  async removeFromHistory(channel: Channel) {
    try {
      await invoke("remove_from_history", { id: channel.id });
      this.memory.Refresh.next(false);
      this.toastr.success(`Removed "${channel.name}" from history`);
    } catch (e) {
      this.error.handleError(e, `Failed to remove "${channel.name}" from history`);
    }
  }

  async copyUrl(channel: Channel) {
    try {
      await writeText(channel.url ?? "");
      this.error.success("Copied the address");
    } catch (e) {
      this.error.handleError(e);
    }
  }

  /** From 0 to 100. Nothing when it isn't downloading. */
  getProgress(channel: Channel): number | undefined {
    return this.saved.getPercent(this.saved.find(channel));
  }

  /** Asks where it goes first. */
  download(items: NewDownload[], what: string, inside?: string) {
    const modal = this.openModal(DownloadModalComponent, "DownloadModal", { backdrop: true, size: "md" });
    Object.assign(modal.componentInstance, { items, what, inside });
  }

  /** Asks which episodes too. */
  chooseDownloads(seasons: DownloadSeason[], what: string, inside: string) {
    const modal = this.openModal(DownloadModalComponent, "DownloadModal", { backdrop: true, size: "md", scrollable: true });
    Object.assign(modal.componentInstance, { seasons, what, inside });
  }

  async cancelDownload(channel: Channel) {
    const file = this.saved.find(channel);
    if (file) await this.saved.cancel([file]);
  }

  /** A list of what was added to the playlists. True when one was chosen, which then opens. */
  async showNew(channels: Channel[]): Promise<boolean> {
    const modal = this.openModal(NewModalComponent, "NewModal", { backdrop: true, scrollable: true });
    modal.componentInstance.setChannels(channels);
    const channel: Channel | undefined = await modal.result.catch(() => undefined);
    if (!channel) return false;
    // It may have been opened in the settings.
    await this.router.navigateByUrl("/");
    this.chosen.next(channel);
    return true;
  }

  isCustom(channel: Channel): boolean {
    return this.memory.CustomSourceIds.has(channel.source_id!);
  }

  /** Not for episodes, categories and what the user made themself, which has its own "Edit". */
  canEditInfo(channel: Channel): boolean {
    return channel.media_type !== MediaType.group && !channel.series_id && (channel.id ?? 0) > 0 && !this.isCustom(channel);
  }

  async editInfo(channel: Channel) {
    const modal = this.openModal(EditInfoModalComponent, "EditInfoModal", { size: "lg", scrollable: true });
    modal.componentInstance.channel = channel;
    const result: EditResult | undefined = await modal.result.catch(() => undefined);
    if (result) this.applyEdit(channel, result);
  }

  /** As the playlist has it. Says whether it was done, as it asks first. */
  async restoreInfo(channel: Channel): Promise<boolean> {
    if (!(await this.confirm.ask(getRestoreQuestion(channel)))) return false;
    try {
      const changed = await invoke<Channel>("save_edit", { channel, edit: {} });
      this.applyEdit(channel, { channel: changed, guide: channel.media_type === MediaType.livestream });
      return true;
    } catch (e) {
      this.error.handleError(e, `Failed to restore "${channel.name}"`);
      return false;
    }
  }

  private applyEdit(channel: Channel, { channel: changed, guide }: EditResult) {
    this.posters.forget(channel);
    Object.assign(channel, { edited: undefined, real_name: undefined, own_image: undefined }, changed);
    this.edited.next(channel);
    this.memory.Refresh.next(false);
    if (guide) this.useGuide(channel);
  }

  /** A part of an added guide that wasn't used yet has to be fetched first. */
  private async useGuide(channel: Channel) {
    let busy: ActiveToast<unknown> | undefined;
    const timer = setTimeout(() => {
      busy = this.toastr.info("This can take a minute", `Getting the TV guide of "${channel.name}"`, { disableTimeOut: true });
    }, 700);
    try {
      const works = await invoke<boolean>("use_chosen_guide", { channel });
      if (!works) this.toastr.warning("It has nothing for today or later. The channel keeps the guide it had", "That TV guide is empty", { timeOut: PROBLEM_MS });
      else if (busy) this.toastr.success(`"${channel.name}" has its TV guide`);
    } catch (e) {
      this.error.handleError(e, `Failed to get the TV guide of "${channel.name}"`);
    }
    clearTimeout(timer);
    if (busy) this.toastr.remove(busy.toastId);
  }

  edit(channel: Channel) {
    if (channel.media_type === MediaType.group) {
      const modal = this.openModal(EditGroupModalComponent, "EditCustomGroupModal");
      modal.componentInstance.editing = true;
      modal.componentInstance.group = {
        id: channel.id,
        name: channel.name,
        image: channel.image,
        source_id: channel.source_id,
      };
      modal.componentInstance.originalName = channel.name;
      return;
    }
    const modal = this.openModal(EditChannelModalComponent, "EditCustomChannelModal");
    modal.componentInstance.editing = true;
    modal.componentInstance.channel.data = { ...channel };
  }

  async share(channel: Channel) {
    const group = channel.media_type === MediaType.group;
    const path = await save({
      canCreateDirectories: true,
      title: `Select where to export ${group ? "group" : "channel"}`,
      defaultPath: sanitizeFileName(channel.name!) + (group ? GROUP_EXTENSION : CHANNEL_EXTENSION),
    });
    if (!path) return;
    await this.memory.tryIPC(
      `The ${group ? "category" : "channel"} has been saved to ${path}`,
      "It couldn't be saved",
      () =>
        group
          ? invoke("share_custom_group", { group: channel, path })
          : invoke("share_custom_channel", { channel, path }),
    );
  }

  async delete(channel: Channel) {
    if (channel.media_type !== MediaType.group) {
      await this.memory.tryIPC("The channel has been deleted", "The channel couldn't be deleted", () =>
        invoke("delete_custom_channel", { id: channel.id }),
      );
      this.memory.Refresh.next(true);
      return;
    }
    try {
      if (await invoke("group_not_empty", { id: channel.id })) {
        const modal = this.openModal(DeleteGroupModalComponent, "DeleteGroupModal");
        modal.componentInstance.group = { ...channel };
        return;
      }
      await invoke("delete_custom_group", { id: channel.id, doChannelsUpdate: false });
      this.memory.Refresh.next(true);
      this.error.success("The category has been deleted");
    } catch (e) {
      this.error.handleError(e);
    }
  }

  openModal(component: unknown, name: string, options?: NgbModalOptions): NgbModalRef {
    const modal = this.modal.open(component, { backdrop: "static", size: "xl", keyboard: false, ...options });
    modal.componentInstance.name = name;
    this.memory.addModal(modal);
    return modal;
  }

  /** Only one menu is open at a time. Esc closes it. */
  openMenu(trigger: MatMenuTrigger) {
    if (this.memory.currentContextMenu?.menuOpen) this.memory.currentContextMenu.closeMenu();
    this.memory.currentContextMenu = trigger;
    trigger.openMenu();
  }

  private getPlayingKey(channel: Channel) {
    return `${channel.media_type}-${channel.id}`;
  }

  private async cancelPlay(channel: Channel) {
    try {
      await invoke("cancel_play", { sourceId: channel.source_id, channelId: channel.id });
    } catch (e) {
      this.error.handleError(e);
    }
  }
}
