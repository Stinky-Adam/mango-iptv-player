import { AfterViewInit, Component, ElementRef, Input, OnDestroy, OnInit } from "@angular/core";
import { NgbActiveModal } from "@ng-bootstrap/ng-bootstrap";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { ErrorService } from "../error.service";
import { MemoryService } from "../memory.service";
import { Channel } from "../models/channel";
import { formatSize, NewDownload, SavedService } from "./saved.service";

export interface DownloadSeason {
  name: string;
  /** Starts unfolded and chosen. */
  open: boolean;
  episodes: DownloadEpisode[];
}

interface DownloadEpisode {
  number: number;
  title: string;
  download: NewDownload;
}

/** How often to try again when there is no stream to spare. */
const ASK_AGAIN_MS = 3000;
/** The same as the download keeps free. */
const KEEP_FREE = 1e9;

/** Says where a download goes, before it starts. For a show it also asks which episodes. */
@Component({
  selector: "app-download-modal",
  templateUrl: "./download-modal.component.html",
  styleUrl: "./download-modal.component.css",
})
export class DownloadModalComponent implements OnInit, AfterViewInit, OnDestroy {
  @Input() items: NewDownload[] = [];
  /** To choose from, instead of the items. */
  @Input() seasons?: DownloadSeason[];
  /** What is downloaded, in words. */
  @Input({ required: true }) what!: string;
  /** The folder that it gets of its own. */
  @Input() inside?: string;
  chosen = new Set<DownloadEpisode>();
  folder?: string;
  /** In bytes. */
  free?: number;
  private unknown = new Set<Channel>();
  private asking = false;
  private closed = false;

  constructor(
    public activeModal: NgbActiveModal,
    private element: ElementRef<HTMLElement>,
    private error: ErrorService,
    private memory: MemoryService,
    private saved: SavedService,
  ) {}

  ngOnInit() {
    this.loadFolder();
    this.seasons?.filter((x) => x.open).forEach((x) => this.toggle(x.episodes));
    this.askSizes();
  }

  ngAfterViewInit() {
    const index = this.seasons?.findIndex((x) => x.open) ?? 0;
    // The first one is in view already.
    if (index > 0) this.element.nativeElement.querySelectorAll(".season")[index].scrollIntoView();
  }

  ngOnDestroy() {
    this.closed = true;
  }

  // Choosing episodes

  get all(): DownloadEpisode[] {
    return (this.seasons ?? []).flatMap((x) => x.episodes);
  }

  /** Nothing when it can be downloaded, also when that failed before. */
  getStatus({ download }: DownloadEpisode): string | undefined {
    const file = this.saved.find(download.channel);
    if (!file || file.problem) return undefined;
    return file.waiting ? "Downloading" : "Downloaded";
  }

  countChosen(episodes: DownloadEpisode[]): number {
    return episodes.filter((x) => this.chosen.has(x)).length;
  }

  /** Whether everything that can be chosen is. */
  isChosen(episodes: DownloadEpisode[]): boolean {
    const available = this.getAvailable(episodes);
    return available.length > 0 && available.every((x) => this.chosen.has(x));
  }

  getAvailable(episodes: DownloadEpisode[]): DownloadEpisode[] {
    return episodes.filter((x) => !this.getStatus(x));
  }

  toggle(episodes: DownloadEpisode[]) {
    const remove = this.isChosen(episodes);
    for (const episode of this.getAvailable(episodes)) {
      if (remove) this.chosen.delete(episode);
      else this.chosen.add(episode);
    }
    this.askSizes();
  }

  describe(season: DownloadSeason): string {
    const all = season.episodes.length;
    if (this.getAvailable(season.episodes).length === 0) return "You have these";
    const chosen = season.episodes.filter((x) => this.chosen.has(x));
    const counted = chosen.length > 0 ? chosen : season.episodes;
    const text = chosen.length > 0 ? `${chosen.length} of ${all} chosen` : `${all} ${all === 1 ? "episode" : "episodes"}`;
    const { bytes, complete } = this.add(counted.map((x) => x.download.channel));
    return complete ? `${text} · ${formatSize(bytes)}` : text;
  }

  get button(): string {
    if (!this.seasons) return "Download";
    const count = this.chosen.size;
    if (count === 0) return "Choose episodes";
    return `Download ${count} ${count === 1 ? "episode" : "episodes"}`;
  }

  // Sizes

  /** What is going to be downloaded. */
  private get wanted(): Channel[] {
    const items = this.seasons ? [...this.chosen].map((x) => x.download) : this.items;
    return items.map((x) => x.channel);
  }

  getSize({ download }: DownloadEpisode): string | undefined {
    const size = this.saved.getSize(download.channel);
    return size === undefined ? undefined : formatSize(size);
  }

  private add(channels: Channel[]): { bytes: number; complete: boolean } {
    const sizes = channels.map((x) => this.saved.getSize(x)).filter((x) => x !== undefined) as number[];
    const sum = sizes.reduce((total, x) => total + x, 0);
    // Those that aren't known yet are probably about as large as the others.
    const bytes = sizes.length > 0 ? (sum / sizes.length) * channels.length : 0;
    return { bytes, complete: sizes.length > 0 && sizes.length === channels.length };
  }

  get total(): string | undefined {
    const wanted = this.wanted;
    if (wanted.length === 0) return undefined;
    const { bytes, complete } = this.add(wanted);
    if (bytes > 0) return `Total: ${complete ? "" : "about "}${formatSize(bytes)}`;
    return this.asking ? "Checking the size" : "Size not known";
  }

  get tooLarge(): boolean {
    return this.free !== undefined && this.add(this.wanted).bytes > this.free - KEEP_FREE;
  }

  get freeText(): string | undefined {
    return this.free === undefined ? undefined : `${formatSize(this.free)} free`;
  }

  /** One at a time: first what was chosen, then what else is in view. */
  async askSizes() {
    if (this.asking) return;
    this.asking = true;
    let channel: Channel | undefined;
    while (!this.closed && (channel = this.getNextToAsk())) {
      const answer = await this.saved.askSize(channel);
      if (answer === "unknown") this.unknown.add(channel);
      if (answer === "busy") await new Promise((resolve) => setTimeout(resolve, ASK_AGAIN_MS));
    }
    this.asking = false;
  }

  private getNextToAsk(): Channel | undefined {
    const inView = (this.seasons ?? []).filter((x) => x.open).flatMap((x) => x.episodes.map((y) => y.download.channel));
    return [...this.wanted, ...inView].find((x) => this.saved.getSize(x) === undefined && !this.unknown.has(x));
  }

  // The folder

  /** Such as "Videos\MangoIPTV\Downloads", like in the settings. */
  get shortFolder(): string {
    return this.folder?.replace(/^[A-Z]:\\Users\\[^\\]+\\/i, "") ?? "";
  }

  private async loadFolder() {
    try {
      const [folder, free] = await invoke<[string, number | null]>("get_download_folder");
      this.folder = folder;
      this.free = free ?? undefined;
    } catch (e) {
      this.error.handleError(e, "The downloads folder can't be found");
    }
  }

  async change() {
    const folder = await open({ directory: true, multiple: false, defaultPath: this.folder });
    if (!folder) return;
    try {
      this.memory.Settings.download_path = folder;
      await invoke("update_settings", { settings: this.memory.Settings });
    } catch (e) {
      this.error.handleError(e, "Your settings couldn't be saved");
    }
    await this.loadFolder();
  }

  async download() {
    this.activeModal.close("download");
    // In the order of the show, not of the clicks.
    const items = this.seasons ? this.all.filter((x) => this.chosen.has(x)).map((x) => x.download) : this.items;
    await this.saved.add(items);
  }
}
