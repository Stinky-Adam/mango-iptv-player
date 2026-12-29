import { Component, ElementRef, EventEmitter, Input, Output } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { ChannelActionsService } from "../channel-actions.service";
import { PlayerService } from "../embedded-player/player.service";
import { ErrorService } from "../error.service";
import { formatClock, formatDay, formatLength } from "../guide/guide.service";
import { Scheduled, ScheduleService } from "../guide/schedule.service";
import { Channel } from "../models/channel";
import { MediaType } from "../models/mediaType";
import { describeChannel, smallImage } from "../names";
import { ProgressService } from "../progress.service";
import { formatSize, SavedFile, SavedPage, SavedService } from "./saved.service";

interface Group {
  key: string;
  /** Of a season. A film or recording is a group of its own, without a title. */
  title?: string;
  files: SavedFile[];
}

/** The page with recordings or downloads. */
@Component({
  selector: "app-saved-files",
  templateUrl: "./saved-files.component.html",
  styleUrl: "./saved-files.component.css",
})
export class SavedFilesComponent {
  @Input({ required: true }) page!: SavedPage;
  /** The film or show of a download. */
  @Output() open = new EventEmitter<Channel>();
  folded = new Set<string>();
  /** The recording that gets another name. */
  renaming?: { id: number; name: string };
  private groups: Group[] = [];
  private from?: { files: SavedFile[]; page: SavedPage; scheduled: Scheduled[] };

  constructor(
    public saved: SavedService,
    public schedule: ScheduleService,
    public actions: ChannelActionsService,
    private player: PlayerService,
    private error: ErrorService,
    private progress: ProgressService,
    private el: ElementRef<HTMLElement>,
  ) {}

  get count(): number {
    return this.getGroups().reduce((total, x) => total + x.files.length, 0);
  }

  /** What is still downloading comes first, then the newest. */
  getGroups(): Group[] {
    const { files } = this.saved;
    const { items: scheduled } = this.schedule;
    if (this.from?.files === files && this.from.page === this.page && this.from.scheduled === scheduled) return this.groups;
    this.from = { files, page: this.page, scheduled };
    // Those are at the top.
    const busy = new Set(scheduled.map((x) => x.path));
    const groups = new Map<string, Group>();
    for (const file of files.filter((x) => x.recording === (this.page === "recordings") && !busy.has(x.path))) {
      const key = file.show ? `${file.show}|${file.season}` : String(file.id);
      const season = file.season === 0 ? "Specials" : `Season ${file.season}`;
      const group = groups.get(key) ?? { key, title: file.show ? `${file.show} – ${season}` : undefined, files: [] };
      group.files.push(file);
      groups.set(key, group);
    }
    const isBusy = (x: Group) => Number(x.files.some((file) => this.saved.isUnfinished(file)));
    this.groups = [...groups.values()].sort((a, b) => isBusy(b) - isBusy(a));
    this.progress.load(files.filter((x) => !x.waiting).map((x) => this.toChannel(x)));
    this.groups.forEach((x) => x.files.sort((a, b) => (a.episode ?? 0) - (b.episode ?? 0)));
    return this.groups;
  }

  trackGroup = (_: number, group: Group) => group.key;

  toggle(group: Group) {
    if (!this.folded.delete(group.key)) this.folded.add(group.key);
  }

  getUnfinished(group: Group): SavedFile[] {
    return group.files.filter((x) => x.waiting);
  }

  describeGroup(group: Group): string {
    const left = this.getUnfinished(group).length;
    const all = group.files.length;
    if (left > 0) return `${all - left} of ${all} downloaded`;
    const size = formatSize(group.files.reduce((total, x) => total + x.size, 0));
    return `${all} ${all === 1 ? "episode" : "episodes"} · ${size}`;
  }

  getImage(file: SavedFile | Scheduled): string | undefined {
    return smallImage(file.image ?? undefined);
  }

  describe(file: SavedFile): string {
    if (file.id === this.saved.trimming) return "Trimming. A long recording can take a minute";
    if (file.recording_now) return "Recording now";
    if (file.missing) return "The file was moved or deleted";
    if (file.problem) return file.problem;
    if (file.waiting) return this.describeProgress(file);
    const watched = this.progress.describe(this.toChannel(file));
    return `${formatDay(file.created)} ${formatClock(file.created)} · ${formatSize(file.size)}${watched && ` · ${watched}`}`;
  }

  describeScheduled({ channel_name, start, stop, problem, path, opening }: Scheduled): string {
    const channel = describeChannel(channel_name).title;
    const time = `${formatDay(start)} ${formatClock(start)} to ${formatClock(stop)} · ${channel}`;
    if (problem) return `${problem} · ${time}`;
    if (opening) return `Opening the channel · ${time}`;
    return path ? `Recording now until ${formatClock(stop)} · ${channel}` : time;
  }

  private describeProgress(file: SavedFile): string {
    const progress = this.saved.progress;
    if (progress?.id !== file.id) return "Waiting for its turn";
    if (progress.paused) return "Paused while you watch. It carries on by itself";
    const { received, total, speed } = progress;
    if (!total) return formatSize(received);
    const parts = [`${Math.floor((received / total) * 100)}%`, `${formatSize(received)} of ${formatSize(total)}`];
    if (speed > 0) {
      parts.push(`${(speed / 1e6).toFixed(1)} MB a second`, `${formatLength((total - received) / speed)} left`);
    }
    return parts.join(" · ");
  }

  /** Its page, unless the playlist doesn't have it anymore. */
  async openTitle(file: SavedFile) {
    try {
      const channel = await invoke<Channel | null>("find_saved_title", { id: file.id });
      if (channel) this.open.emit(channel);
      else this.error.info("This isn't in your playlist anymore, so it has no page. You can still play it here");
    } catch (e) {
      this.error.handleError(e, "Its page can't be opened");
    }
  }

  play(file: SavedFile) {
    this.actions.play(this.toChannel(file));
  }

  trim(file: SavedFile) {
    this.player.choosing = undefined;
    this.player.play(this.toChannel(file), { trim: file });
  }

  startRenaming(file: SavedFile) {
    this.renaming = { id: file.id, name: this.saved.getTitle(file) };
    setTimeout(() => this.el.nativeElement.querySelector<HTMLInputElement>(".rename input")?.select());
  }

  async rename(file: SavedFile) {
    const name = this.renaming?.name.trim();
    if (!name) return;
    if (name === this.saved.getTitle(file) || (await this.saved.rename(file, name))) this.renaming = undefined;
  }

  private toChannel(file: SavedFile): Channel {
    return {
      // Isn't in any playlist.
      id: -1000 - file.id,
      name: this.saved.getTitle(file),
      url: file.path,
      image: file.image ?? undefined,
      media_type: MediaType.movie,
      favorite: false,
    };
  }

  async openFolder() {
    try {
      await invoke("open_saved_folder", { downloads: this.page === "downloads" });
    } catch (e) {
      this.error.handleError(e, "The folder can't be opened");
    }
  }
}
