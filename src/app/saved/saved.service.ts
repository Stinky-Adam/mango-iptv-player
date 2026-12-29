import { Injectable, NgZone } from "@angular/core";
import { Router } from "@angular/router";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { ConfirmService } from "../confirm.service";
import { PlayerService } from "../embedded-player/player.service";
import { PlayerSession } from "../embedded-player/player.service";
import { ErrorService } from "../error.service";
import { Channel } from "../models/channel";
import { describeChannel } from "../names";
import { forThisComputer } from "../platform";

/** Matches `SavedFile` in src-tauri/src/saved.rs */
export interface SavedFile {
  id: number;
  recording: boolean;
  path: string;
  key: string | null;
  title: string;
  /** Typed by the user, so it's shown exactly like that. */
  named: boolean;
  show: string | null;
  season: number | null;
  episode: number | null;
  image: string | null;
  created: number;
  /** Not finished yet, or failed when there is a problem too. */
  waiting: boolean;
  problem: string | null;
  size: number;
  missing: boolean;
  recording_now: boolean;
}

export interface NewDownload {
  channel: Channel;
  /** Says which one it is, when the address doesn't. */
  key?: string;
  title?: string;
  path?: string;
}

interface Progress {
  id: number;
  received: number;
  total: number | null;
  speed: number;
  paused: boolean;
}

export type SavedPage = "recordings" | "downloads";

/** Stays the same when the playlist is refreshed. Matches `get_key` in src-tauri/src/saved.rs */
function getKey(channel: Channel): string {
  const file = (channel.url ?? "").split("?")[0].split("/").pop();
  return `${channel.source_id ?? 0}|${file}|${channel.real_name ?? channel.name}`;
}

/** Such as S01 E02. */
export function formatEpisode(season: number, episode: number): string {
  const pad = (x: number) => String(Math.max(x, 0)).padStart(2, "0");
  return `S${pad(season)} E${pad(episode)}`;
}

export function formatSize(bytes: number): string {
  if (bytes >= 1e11) return `${Math.round(bytes / 1e9)} GB`;
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(1)} GB`;
  return `${Math.round(bytes / 1e6)} MB`;
}

/** The recordings and downloads on this PC. */
@Injectable({ providedIn: "root" })
export class SavedService {
  /** The one that is shown instead of the channels. */
  page?: SavedPage;
  files: SavedFile[] = [];
  /** The path of the one to point out on the page. */
  pointedOut?: string;
  /** The id of the recording that is being trimmed. */
  trimming?: number;
  /** Of the download that is busy. */
  progress?: Progress;
  private downloads = new Map<string, SavedFile>();
  /** In bytes, of what was asked for since the app started. */
  private sizes = new Map<string, number>();
  private finished = 0;

  constructor(
    private error: ErrorService,
    private player: PlayerService,
    private router: Router,
    private confirm: ConfirmService,
    zone: NgZone,
  ) {
    listen("saved-files", () => zone.run(() => this.load()));
    listen<Progress>("download-progress", ({ payload }) => zone.run(() => (this.progress = payload)));
    listen<{ path: string; title: string; problem: string | null; left: number }>(
      "download-finished",
      ({ payload }) => zone.run(() => this.tell(payload)),
    );
    this.player.recordingSaved.subscribe((path) => this.reportRecording(`Recording saved to ${path}`, path));
    this.load();
  }

  async load() {
    try {
      this.files = await invoke<SavedFile[]>("get_saved_files");
      this.downloads = new Map(this.files.filter((x) => x.key).map((x) => [x.key!, x]));
      const busy = this.files.find((x) => x.id === this.progress?.id);
      if (!busy?.waiting || busy.problem) this.progress = undefined;
    } catch (e) {
      this.error.handleError(e, "Your recordings and downloads can't be listed");
    }
  }

  async open(page: SavedPage, path?: string) {
    this.page = page;
    this.error.clear();
    this.pointedOut = undefined;
    if (this.player.sessions.length > 0) this.player.setMini(true);
    this.router.navigateByUrl("/");
    await this.load();
    if (!path) return;
    this.pointedOut = path;
    // Once the page shows it.
    setTimeout(() => document.querySelector(".pointed-out")?.scrollIntoView({ block: "center", behavior: "smooth" }));
  }

  private reportRecording(message: string, path: string) {
    this.error.successWithButton(message, "Open Recordings", () => this.open("recordings", path));
  }

  // Finding things

  /** Unless it isn't there anymore. */
  find(channel: Channel, key = getKey(channel)): SavedFile | undefined {
    const file = this.downloads.get(key);
    return file?.missing ? undefined : file;
  }

  /** Once it's known. */
  getSize(channel: Channel): number | undefined {
    const file = this.find(channel);
    if (file && !file.waiting) return file.size;
    return this.sizes.get(getKey(channel));
  }

  /** Asks the provider. "busy" when there is no stream to spare for that now. */
  async askSize(channel: Channel): Promise<"known" | "unknown" | "busy"> {
    try {
      const { bytes, busy } = await invoke<{ bytes: number | null; busy: boolean }>("get_file_size", { channel });
      if (busy) return "busy";
      if (bytes) this.sizes.set(getKey(channel), bytes);
      return bytes ? "known" : "unknown";
    } catch (e) {
      // The download itself works without.
      console.error(e);
      return "unknown";
    }
  }

  isUnfinished(file: SavedFile): boolean {
    return file.waiting && !file.problem;
  }

  get unfinished(): SavedFile[] {
    return this.files.filter((x) => this.isUnfinished(x)).reverse();
  }

  getTitle(file: SavedFile): string {
    if (file.recording) return file.named ? file.title : describeChannel(file.title).title;
    if (!file.show) return file.title;
    return `${file.show} – ${formatEpisode(file.season ?? 1, file.episode ?? 0)} – ${file.title}`;
  }

  /** From 0 to 100. Nothing when it isn't downloading. */
  getPercent(file?: SavedFile): number | undefined {
    if (!file || !this.isUnfinished(file)) return undefined;
    const progress = this.progress?.id === file.id ? this.progress : undefined;
    return progress?.total ? (progress.received / progress.total) * 100 : 0;
  }

  // Changing things

  /** True when there is something to download. */
  async add(items: NewDownload[]): Promise<boolean> {
    try {
      const { added } = await invoke<{ added: number }>("add_downloads", { items });
      if (added === 0) this.error.info("You already have this in your downloads");
      return added > 0;
    } catch (e) {
      this.error.handleError(e, "The download couldn't be started");
      return false;
    }
  }

  async cancel(files: SavedFile[]) {
    await this.change("cancel_downloads", { ids: files.map((x) => x.id) }, "The download couldn't be cancelled");
  }

  async retry(files: SavedFile[]) {
    await this.change("retry_downloads", { ids: files.map((x) => x.id) }, "The download couldn't be started");
  }

  async delete(file: SavedFile) {
    if (!file.missing) {
      const sure = await this.confirm.ask({
        title: `Delete "${this.getTitle(file)}"?`,
        text: forThisComputer("It goes to your Recycle Bin."),
        ok: "Delete",
        cancel: "Keep",
      });
      if (!sure) return;
    }
    await this.change("delete_saved_file", { id: file.id }, "It couldn't be deleted");
  }

  /** The file gets the same name. True when it worked. */
  async rename(file: SavedFile, title: string): Promise<boolean> {
    try {
      await invoke("rename_recording", { id: file.id, title });
      await this.load();
      return true;
    } catch (e) {
      this.error.handleError(e, "The recording wasn't renamed");
      return false;
    }
  }

  /** Keeps what is between these moments, in seconds. */
  async trim(session: PlayerSession, start: number, end: number, replace: boolean) {
    const file = session.trim;
    if (!file || this.trimming !== undefined) return;
    if (replace) {
      const sure = await this.confirm.ask({
        title: "Replace the original?",
        text: `The original of "${this.getTitle(file)}" goes to ${forThisComputer("your Recycle Bin")}.`,
        ok: "Replace it",
        cancel: "Keep it",
        icon: "scissors",
      });
      if (!sure) return;
    }
    this.trimming = file.id;
    try {
      // Windows doesn't let go of a file that is still playing.
      await this.player.close(session);
      this.open("recordings", file.path);
      const path = await invoke<string>("trim_recording", {
        id: file.id,
        start,
        end,
        replace,
        title: `${this.getTitle(file)} (trimmed)`,
      });
      await this.load();
      if (this.page === "recordings") {
        this.error.success(replace ? "The recording is trimmed" : "The trimmed recording is saved");
        this.open("recordings", path);
      } else this.reportRecording("The trimmed recording is saved", path);
    } catch (e) {
      this.error.handleError(e, "The recording wasn't trimmed");
    } finally {
      this.trimming = undefined;
    }
  }

  async showInFolder(path: string) {
    await this.change("show_file", { path }, "The folder can't be opened");
  }

  private async change(command: string, details: Record<string, unknown>, problem: string) {
    try {
      await invoke(command, details);
    } catch (e) {
      this.error.handleError(e, problem);
    }
  }

  private async tell({ path, title, problem, left }: { path: string; title: string; problem: string | null; left: number }) {
    await this.load();
    if (problem) {
      this.error.successWithButton(`"${title}" couldn't be downloaded. ${problem}`, "Open Downloads", () =>
        this.open("downloads"),
      );
    } else this.finished++;
    // Not for every episode of a season.
    if (left > 0 || this.finished === 0) return;
    if (this.page === "downloads") {
      // It can be seen there, and a message would cover the buttons.
      this.finished = 0;
      return;
    }
    const file = this.files.find((x) => x.path === path);
    const what = this.finished > 1 || !file ? `${this.finished} downloads have finished` : `Downloaded "${this.getTitle(file)}"`;
    this.finished = 0;
    this.error.successWithButton(what, "Open Downloads", () => this.open("downloads", path || undefined));
  }
}
