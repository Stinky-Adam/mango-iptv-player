import { Component, NgZone, OnDestroy, OnInit } from "@angular/core";
import { NgbActiveModal } from "@ng-bootstrap/ng-bootstrap";
import { invoke } from "@tauri-apps/api/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";
import { ChannelActionsService } from "../channel-actions.service";
import { PlayerService } from "../embedded-player/player.service";
import { ErrorService } from "../error.service";
import { GuideService } from "../guide/guide.service";
import { MemoryService } from "../memory.service";
import { Channel } from "../models/channel";
import { Source } from "../models/source";
import { SourceType } from "../models/sourceType";
import { EXPLANATIONS, Failure } from "../setup/problems";
import { SECTIONS } from "../sidebar/sidebar.component";

/** Matches `Step` and `Progress` in src-tauri/src/refresh.rs */
type Progress = { name: string; place: number; count: number } & (
  | { step: "connecting" }
  | { step: "saving"; part: number }
  | { step: "lists"; received: number; total: number }
  | { step: "download"; received: number; total: number | null; exact: boolean }
);

/** Matches `Outcome` in src-tauri/src/refresh.rs */
interface Outcome {
  name: string;
  failure: Failure | null;
  added: Channel[];
}

type Totals = Record<number, number>;

/** How much of the bar goes to getting everything. The rest is for saving it. */
const GETTING = 0.5;
const MEGABYTE = 1_000_000;

@Component({
  selector: "app-refresh-modal",
  templateUrl: "./refresh-modal.component.html",
  styleUrl: "./refresh-modal.component.css",
})
export class RefreshModalComponent implements OnInit, OnDestroy {
  readonly sections = SECTIONS;
  readonly explanations = EXPLANATIONS;
  /** Only this one. */
  source?: Source;
  byItself = false;
  state: "ask" | "working" | "done" = "ask";
  progress?: Progress;
  cancelling = false;
  failures: { name: string; failure: Failure }[] = [];
  totals: Totals = {};
  /** What is new, of each kind. */
  added: Record<number, Channel[]> = {};
  /** So that Cancel never stops another one. */
  private readonly id = Date.now();
  private before: Totals = {};
  private unlisten?: UnlistenFn;
  private destroyed = false;

  constructor(
    public activeModal: NgbActiveModal,
    public memory: MemoryService,
    public player: PlayerService,
    private actions: ChannelActionsService,
    private guide: GuideService,
    private error: ErrorService,
    private zone: NgZone,
  ) {}

  async ngOnInit() {
    const unlisten = await listen<Progress>("refresh-progress", ({ payload }) =>
      this.zone.run(() => (this.progress = payload)),
    );
    if (this.destroyed) unlisten();
    else this.unlisten = unlisten;
  }

  ngOnDestroy() {
    this.destroyed = true;
    this.unlisten?.();
  }

  /** Esc doesn't close it while this is true. */
  get busy() {
    return this.state === "working";
  }

  get recording() {
    return this.player.sessions.some((x) => x.recording);
  }

  /** What plays in a separate window can't be closed from here. */
  get blocked() {
    return this.memory.Playing.size > 0;
  }

  /** From 0 to 100. */
  get percent(): number {
    const progress = this.progress;
    if (!progress) return 0;
    let part = 0.02;
    if (progress.step === "saving") part = GETTING + (1 - GETTING) * progress.part;
    else if (progress.step === "lists" || progress.step === "download") {
      part = progress.total ? 0.05 + (GETTING - 0.05) * Math.min(1, progress.received / progress.total) : GETTING / 2;
    }
    return Math.min(100, ((progress.place + part) / progress.count) * 100);
  }

  get doing(): string {
    const progress = this.progress;
    if (this.cancelling) return "Stopping";
    switch (progress?.step) {
      case "lists":
        return `Getting channels, movies and series: ${progress.received} of ${progress.total} lists`;
      case "download": {
        const size = (bytes: number) => (bytes / MEGABYTE).toFixed(1);
        const total = progress.total && progress.exact ? ` of ${size(progress.total)}` : "";
        return `Getting your playlist: ${size(progress.received)}${total} MB`;
      }
      case "saving":
        return "Putting everything in order";
      default:
        return "Contacting your provider";
    }
  }

  /** How many there are more, or fewer, than before. */
  getChange(type: number): number {
    return (this.totals[type] ?? 0) - (this.before[type] ?? 0);
  }

  async start() {
    if (this.state !== "ask" || this.blocked) return;
    this.state = "working";
    this.memory.Loading = true;
    try {
      // Everything gets a new number, so what plays now would no longer be the same channel.
      await Promise.all(this.player.sessions.map((x) => this.player.close(x)));
      this.before = await this.getTotals();
      const outcomes = await invoke<Outcome[] | null>("refresh_playlists", { id: this.id, only: this.source?.id });
      this.guide.forget();
      await invoke("organise_library");
      this.totals = await this.getTotals();
      this.failures = (outcomes ?? []).flatMap(({ name, failure }) => (failure ? [{ name, failure }] : []));
      const added = (outcomes ?? []).flatMap((x) => x.added);
      this.added = Object.fromEntries(SECTIONS.map(({ type }) => [type, added.filter((x) => x.media_type === type)]));
      this.finish(!outcomes);
    } catch (e) {
      this.error.handleError(e, "Your playlists couldn't be refreshed");
      this.activeModal.close();
    } finally {
      this.memory.Loading = false;
    }
  }

  /** Closes this one too when something was chosen. */
  async showNew(channels: Channel[]) {
    if (await this.actions.showNew(channels)) this.activeModal.close();
  }

  private finish(cancelled: boolean) {
    this.state = "done";
    this.memory.Refresh.next(false);
    this.memory.RefreshSources.next(true);
    if (!cancelled) this.guide.refresh(true);
    if (!cancelled && !this.byItself) return;
    this.activeModal.close();
    if (cancelled) return;
    const [failed] = this.failures;
    const added = Object.values(this.added).flat();
    if (failed) this.error.handleError(failed.failure.details, `"${failed.name}" couldn't be refreshed`);
    else if (added.length > 0) this.error.successWithButton("Your playlists are up to date", "See what's new", () => this.actions.showNew(added));
    else this.error.success("Your playlists are up to date");
  }

  async cancel() {
    this.cancelling = true;
    await invoke("cancel_refresh", { id: this.id });
  }

  private async getTotals(): Promise<Totals> {
    const sources = await invoke<Source[]>("get_sources");
    const sourceIds = sources
      .filter((x) => (this.source ? x.id === this.source.id : x.enabled && x.source_type !== SourceType.Custom))
      .map((x) => x.id);
    return await invoke<Totals>("get_totals", { sourceIds });
  }
}
