import { Injectable } from "@angular/core";
import { ToastrService } from "ngx-toastr";
import { take } from "rxjs";
import { PlayerService } from "./player.service";

const MINUTE = 60_000;
const EXTRA_MINUTES = 30;

/** Stops what is playing after a while. */
@Injectable({ providedIn: "root" })
export class SleepTimerService {
  /** What was chosen. 0 is off. */
  minutes = 0;
  private endsAt = 0;
  private timers: ReturnType<typeof setTimeout>[] = [];

  constructor(
    private player: PlayerService,
    private toastr: ToastrService,
  ) {}

  get minutesLeft(): number {
    return Math.max(1, Math.ceil((this.endsAt - Date.now()) / MINUTE));
  }

  set(minutes: number) {
    this.timers.forEach(clearTimeout);
    this.minutes = minutes;
    if (minutes === 0) return;
    this.endsAt = Date.now() + minutes * MINUTE;
    this.timers = [
      setTimeout(() => this.warn(), (minutes - 1) * MINUTE),
      setTimeout(() => this.end(), minutes * MINUTE),
    ];
  }

  private warn() {
    if (this.player.sessions.length === 0) return;
    this.toastr
      .info("Click here to keep watching", "Sleep timer: stopping in a minute", { timeOut: MINUTE - 2000 })
      .onTap.pipe(take(1))
      .subscribe(() => this.set(EXTRA_MINUTES));
  }

  private async end() {
    this.minutes = 0;
    for (const session of [...this.player.sessions]) {
      // Closing it would end the recording too.
      if (session.recording || session.saving) this.player.silence(session);
      else await this.player.close(session);
    }
  }
}
