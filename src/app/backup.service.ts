import { Injectable } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { ConfirmService } from "./confirm.service";
import { ErrorService } from "./error.service";
import { MemoryService } from "./memory.service";
import { getDateFormatted } from "./utils";

const EXTENSION = "mangobackup";
const FILTERS = [{ name: "Mango IPTV Player backup", extensions: [EXTENSION] }];

/** Keeps everything the app knows in one file. */
@Injectable({ providedIn: "root" })
export class BackupService {
  constructor(
    private memory: MemoryService,
    private error: ErrorService,
    private confirm: ConfirmService,
  ) {}

  async create() {
    const path = await save({
      title: "Save a backup",
      defaultPath: `Mango IPTV Player ${getDateFormatted()}.${EXTENSION}`,
      filters: FILTERS,
    });
    if (!path) return;
    await this.memory.tryIPC("Your backup has been saved", "The backup couldn't be saved", () =>
      invoke("create_backup", { path }),
    );
  }

  async restore() {
    const path = await open({ title: "Open a backup", multiple: false, directory: false, filters: FILTERS });
    if (!path) return;
    const sure = await this.confirm.ask({
      title: "Use this backup?",
      text: "It replaces your playlists, favourites, history and settings with the ones in the backup. The app then starts again.",
      ok: "Use this backup",
      icon: "refresh",
      danger: false,
    });
    if (!sure) return;
    try {
      await invoke("restore_backup", { path });
    } catch (e) {
      this.error.handleError(e, "This backup can't be used");
    }
  }
}
