import { Component, EventEmitter, Input, OnDestroy, OnInit, Output } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { describeStream, StreamDetails } from "./stream-details";
import { PlayerSession } from "./player.service";
import { VpnService } from "../vpn/vpn.service";

const REFRESH_MS = 1000;
/** Live streams arrive in bursts, so the speed of one moment says little. */
const SPEEDS_TO_AVERAGE = 10;

/** What the stream really is, measured while it plays. */
@Component({
  selector: "app-stream-details",
  template: `
    <div class="head">
      <strong>Stream details</strong>
      <button aria-label="Close stream details" title="Close" (click)="close.emit()"><app-icon name="close"></app-icon></button>
    </div>
    <dl>
      @for (row of rows; track row.name) {
        <dt>{{ row.name }}</dt>
        <dd>{{ row.value }}</dd>
      }
    </dl>
  `,
  styleUrl: "./stream-details.component.css",
})
export class StreamDetailsComponent implements OnInit, OnDestroy {
  @Input({ required: true }) session!: PlayerSession;
  @Output() close = new EventEmitter<void>();
  rows: { name: string; value: string }[] = [];
  private speeds: number[] = [];
  private timer?: ReturnType<typeof setInterval>;

  constructor(private vpn: VpnService) {}

  ngOnInit() {
    this.refresh();
    this.timer = setInterval(() => this.refresh(), REFRESH_MS);
  }

  ngOnDestroy() {
    clearInterval(this.timer);
  }

  private async refresh() {
    try {
      const details = await invoke<StreamDetails>("get_embedded_details", { session: this.session.id });
      this.speeds = [...this.speeds, details.download_speed ?? 0].slice(-SPEEDS_TO_AVERAGE);
      const speed = this.speeds.reduce((sum, x) => sum + x, 0) / this.speeds.length;
      this.rows = describeStream({ ...details, download_speed: speed });
      if (this.vpn.status.on) this.rows.push({ name: "VPN", value: this.vpn.status.connected ? this.vpn.place : "Not connected" });
    } catch (e) {
      // It may have ended just before.
      console.error(e);
    }
  }
}
