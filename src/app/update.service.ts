import { Injectable, NgZone } from "@angular/core";
import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-shell";
import { ErrorService } from "./error.service";

const PAGE = "https://github.com/Stinky-Adam/mango-iptv-player/releases/latest";
const EVERY_MS = 24 * 60 * 60 * 1000;
/** Whether it's time again. The app can stay open for days. */
const LOOK_MS = 60 * 60 * 1000;
/** The app has more important things to do when it opens. */
const FIRST_MS = 8000;
const CHECKED_KEY = "update-checked";
const HIDDEN_KEY = "update-hidden";

/** Knows whether there is a newer version of the app. */
@Injectable({ providedIn: "root" })
export class UpdateService {
  /** Of the newer one. */
  version?: string;
  checking = false;
  private hidden = localStorage.getItem(HIDDEN_KEY);

  constructor(
    private error: ErrorService,
    private zone: NgZone,
  ) {}

  /** The note in the sidebar can be closed. It comes back for the next version. */
  get announced(): string | undefined {
    return this.version === this.hidden ? undefined : this.version;
  }

  async start() {
    // After an update, the version from before is no longer a newer one.
    const [own, checked] = [await getVersion(), JSON.parse(localStorage.getItem(CHECKED_KEY) ?? "{}")];
    if (checked.own === own) this.version = checked.version;
    const isDue = () => {
      const { own: last, time } = JSON.parse(localStorage.getItem(CHECKED_KEY) ?? "{}");
      return last !== own || !(Date.now() - time < EVERY_MS);
    };
    const look = () => isDue() && this.zone.run(() => this.check(true));
    this.zone.runOutsideAngular(() => {
      setTimeout(look, FIRST_MS);
      setInterval(look, LOOK_MS);
    });
  }

  async check(quiet = false) {
    if (this.checking) return;
    this.checking = true;
    try {
      const [own, version] = await Promise.all([getVersion(), invoke<string | null>("find_update")]);
      this.version = version ?? undefined;
      localStorage.setItem(CHECKED_KEY, JSON.stringify({ own, version: this.version, time: Date.now() }));
      if (!quiet && !version) this.error.success("You have the newest version");
    } catch (e) {
      // Without internet, for example. It tries again later.
      if (quiet) console.warn(e);
      else this.error.handleError(e, "Couldn't look for a new version");
    } finally {
      this.checking = false;
    }
  }

  download() {
    open(PAGE).catch((e) => this.error.handleError(e, "The download page can't be opened"));
  }

  hide() {
    this.hidden = this.version ?? null;
    if (this.hidden) localStorage.setItem(HIDDEN_KEY, this.hidden);
  }
}
