import { Component, EventEmitter, HostBinding, Input, OnChanges, OnDestroy, OnInit, Output } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { Subscription } from "rxjs";
import { MemoryService } from "../memory.service";
import { Channel } from "../models/channel";
import { MediaType } from "../models/mediaType";
import { ProgressService } from "../progress.service";

/** The app itself gets a new list every 6 hours, see popular.rs. */
const LOOK_AGAIN_MS = 30 * 60_000;
/** Kept, so going back and forth between the pages shows them at once. */
const known = new Map<MediaType, { channels: Channel[]; time: number }>();

/** The recent films or shows from the playlists that are popular now. */
@Component({
  selector: "app-popular-row",
  template: `
    @if (loading || channels.length > 0 || recent.length > 0) {
      <div class="box">
        @if (loading || channels.length > 0) {
          <app-scroll-row [name]="name" icon="trending" [canRoll]="true" [atHome]="atHome">
            @for (channel of channels; track channel.id) {
              <app-channel-tile
                [wide]="isWide && !channel.own_image ? channel.wide : undefined"
                [about]="isWide ? channel.about : undefined"
                [channel]="channel"
                (open)="open.emit(channel)"
                (menu)="menu.emit({ event: $event, channel })"
              ></app-channel-tile>
            } @empty {
              <div class="waiting"><app-loading></app-loading></div>
            }
          </app-scroll-row>
        }
        @if (recent.length > 0) {
          <app-scroll-row [name]="recentName" icon="plus" [canRoll]="true" [hasSwitch]="channels.length === 0" [atHome]="atHome">
            @for (channel of recent; track channel.id) {
              <app-channel-tile
                [channel]="channel"
                (open)="open.emit(channel)"
                (menu)="menu.emit({ event: $event, channel })"
              ></app-channel-tile>
            }
          </app-scroll-row>
        }
      </div>
    }
  `,
  styles: `
    :host(.wide) {
      --cover: 12rem;
      --cover-shape: 16 / 9;
      --cover-name: 0.82rem;
      /* One line, as high for small letters */
      --cover-name-line: 1.07rem;
      --popular-height: 9.6rem;
      --popular-padding: 0.75rem 1.15rem 0.5rem;
      --cover-text-gap: 0.35rem;
      --row-heading-gap: 0.5rem;
    }

    app-channel-tile {
      flex: none;
      width: var(--cover, 9.75rem);
    }
    /* A box of its own, so it doesn't look like the start of the list below */
    .box {
      margin-bottom: var(--row-gap, 2rem);
      padding: var(--popular-padding, 0.9rem 1.15rem 1.15rem);
      border: 1px solid var(--line);
      border-radius: 18px;
      background: linear-gradient(rgba(245, 161, 61, 0.13), rgba(255, 244, 238, 0.05) 9rem);
    }

    app-scroll-row:last-child {
      margin-bottom: 0;
    }

    /* As high as the covers, so the list below doesn't jump */
    .waiting {
      width: 100%;
      height: var(--popular-height, 17.6rem);
    }

    .waiting app-loading {
      padding-top: calc(var(--popular-height, 17.6rem) / 2 - 2.3rem);
    }
  `,
})
export class PopularRowComponent implements OnInit, OnChanges, OnDestroy {
  @Input({ required: true }) section!: MediaType;
  @Input() atHome = false;
  @Input() showsPopular = true;
  /** What the provider added last, in the same box. */
  @Input() showsAdded = false;
  @Output() open = new EventEmitter<Channel>();
  @Output() menu = new EventEmitter<{ event: MouseEvent; channel: Channel }>();
  /** Low, as there is a whole list below it. */
  @HostBinding("class.wide") get isWide(): boolean {
    return !this.atHome;
  }

  channels: Channel[] = [];
  recent: Channel[] = [];
  loading = false;

  private get kind(): string {
    return this.section === MediaType.serie ? "series" : "movies";
  }

  get name(): string {
    return `Popular ${this.kind} right now`;
  }

  get recentName(): string {
    return `Recently added ${this.kind}`;
  }

  private request = 0;
  private recentRequest = 0;
  private subscription?: Subscription;

  constructor(
    private memory: MemoryService,
    private progress: ProgressService,
  ) {}

  ngOnInit() {
    // Everything has another number after a refresh, and something may be hidden now.
    this.subscription = this.memory.Refresh.subscribe(() => {
      known.clear();
      this.load();
      this.loadRecent();
    });
  }

  ngOnChanges() {
    this.channels = (this.showsPopular && known.get(this.section)?.channels) || [];
    this.load();
    this.loadRecent();
  }

  ngOnDestroy() {
    this.request++;
    this.recentRequest++;
    this.subscription?.unsubscribe();
  }

  private async loadRecent() {
    const request = ++this.recentRequest;
    if (!this.showsAdded) {
      this.recent = [];
      return;
    }
    try {
      const recent = await invoke<Channel[]>("get_recently_added", { mediaType: this.section });
      if (request !== this.recentRequest) return;
      this.recent = recent;
      this.progress.load(recent);
    } catch (e) {
      console.error(e);
    }
  }

  private async load() {
    const { section } = this;
    const request = ++this.request;
    if (!this.showsPopular) {
      this.loading = false;
      return;
    }
    const age = Date.now() - (known.get(section)?.time ?? 0);
    if (age > LOOK_AGAIN_MS) {
      this.loading = this.channels.length === 0;
      try {
        const channels = await invoke<Channel[]>("get_popular", { mediaType: section });
        known.set(section, { channels, time: Date.now() });
        if (request === this.request) this.channels = channels;
      } catch (e) {
        // Without internet, for example. The rest of the page works without.
        console.error(e);
      }
    }
    if (request !== this.request) return;
    this.loading = false;
    this.progress.load(this.channels);
  }
}
