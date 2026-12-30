import { ChangeDetectorRef, Component, ElementRef, HostListener, Input, NgZone, OnDestroy, OnInit } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { PlayerSession } from "./player.service";
import { formatTime } from "./player-settings";

/** The round button of the timeline, see `styles.css`. Its middle is at the time, so the ends are half of it further in. */
const THUMB = 14;
/** Seconds that share a picture. */
const STEP = 10;
/** Only when the mouse rests, as each picture is asked from the provider. */
const REST_MS = 120;

/** Around the timeline: which moment is under the mouse, with a small picture of it. */
@Component({
  selector: "app-timeline-preview",
  template: `
    <ng-content></ng-content>
    @if (seconds !== undefined) {
      <div class="preview" [style.left]="'clamp(var(--half), ' + left + 'px, 100% - var(--half))'" [class.with-picture]="picture || asking">
        @if (picture) {
          <img [src]="picture" alt="" />
        } @else if (asking) {
          <div class="waiting"></div>
        }
        <span>{{ formatTime(seconds) }}</span>
      </div>
    }
  `,
  styleUrl: "./timeline-preview.component.css",
})
export class TimelinePreviewComponent implements OnInit, OnDestroy {
  @Input({ required: true }) session!: PlayerSession;
  @Input({ required: true }) duration = 0;
  formatTime = formatTime;
  seconds?: number;
  left = 0;
  /** By channel and time. Only of what plays, so it's gone with the player. */
  private pictures = new Map<string, string>();
  asking = false;
  private rest?: ReturnType<typeof setTimeout>;

  constructor(
    private element: ElementRef<HTMLElement>,
    private zone: NgZone,
    private changes: ChangeDetectorRef,
  ) {}

  ngOnInit() {
    // Not the whole page with every move of the mouse.
    this.zone.runOutsideAngular(() => this.element.nativeElement.addEventListener("pointermove", this.follow));
  }

  ngOnDestroy() {
    clearTimeout(this.rest);
  }

  @HostListener("pointerleave")
  hide() {
    clearTimeout(this.rest);
    this.seconds = undefined;
  }

  get picture(): string | undefined {
    return this.pictures.get(this.key);
  }

  private get place(): number {
    return Math.floor((this.seconds ?? 0) / STEP) * STEP;
  }

  private get key(): string {
    return `${this.session.channel.id} ${this.place}`;
  }

  private follow = (event: PointerEvent) => {
    const { left, width } = this.element.nativeElement.getBoundingClientRect();
    this.left = event.clientX - left;
    const share = (this.left - THUMB / 2) / (width - THUMB);
    this.seconds = Math.round(Math.max(0, Math.min(1, share)) * this.duration);
    clearTimeout(this.rest);
    // The first one takes longest, so that is asked for at once.
    this.rest = setTimeout(() => this.ask(), this.pictures.size > 0 ? REST_MS : 0);
    this.changes.detectChanges();
  };

  private async ask() {
    // One at a time. After it, wherever the mouse is by then.
    if (this.asking || this.seconds === undefined || this.picture !== undefined || this.session.channel.catchUp) return;
    const { key, place } = this;
    this.asking = true;
    this.changes.detectChanges();
    const picture = await invoke<string | null>("get_preview", { channel: this.session.channel, seconds: place }).catch(() => "");
    this.asking = false;
    // One that failed isn't asked for again. Without a stream to spare it may work later.
    if (picture !== null) this.pictures.set(key, picture);
    if (this.seconds === undefined) return;
    this.changes.detectChanges();
    if (this.key !== key) this.ask();
  }
}
