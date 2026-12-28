import { Component, EventEmitter, Input, OnChanges, OnDestroy, OnInit, Output } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { Subscription } from "rxjs";
import { GuideService } from "../guide/guide.service";
import { MemoryService } from "../memory.service";
import { Channel } from "../models/channel";
import { Filters } from "../models/filters";
import { MediaType } from "../models/mediaType";
import { ViewMode } from "../models/viewMode";
import { ProgressService } from "../progress.service";
import { SECTIONS } from "../sidebar/sidebar.component";
import { ActorSearch, MIN_ACTOR_QUERY } from "./actor-results.component";

/** In each row. "See all" shows the rest. */
const MAX_SHOWN = 20;

interface Found {
  section: (typeof SECTIONS)[number];
  channels: Channel[];
  more: boolean;
}

/** Channels, films, series and actors with this name, each in a row. */
@Component({
  selector: "app-search-everywhere",
  template: `
    @if (!found) {
      <app-loading></app-loading>
    } @else {
      <div [class.outdated]="outdated">
        @for (row of found; track row.section.type) {
          <app-scroll-row
            [name]="row.section.name"
            [icon]="row.section.icon"
            [link]="row.more ? 'See all' : undefined"
            (follow)="seeAll.emit(row.section.type)"
          >
            @for (channel of row.channels; track channel.id) {
              <app-channel-tile
                [class.live]="row.section.type === mediaType.livestream"
                [channel]="channel"
                (open)="open.emit(channel)"
                (guide)="guide.emit(channel)"
                (menu)="menu.emit({ event: $event, channel })"
              ></app-channel-tile>
            }
          </app-scroll-row>
        }
      </div>
      @if (searchesActors) {
        <app-actor-results
          [query]="query"
          (state)="actors = $event"
          (open)="open.emit($event)"
          (menu)="menu.emit($event)"
        ></app-actor-results>
      }
      @if (found.length === 0 && !(searchesActors && actors === "found")) {
        <p>{{ searchesActors && actors === "looking" ? "Looking for actors..." : 'Nothing found for "' + query + '".' }}</p>
      }
    }
  `,
  styles: `
    app-channel-tile {
      flex: 0 0 9.75rem;
    }

    app-channel-tile.live {
      flex-basis: 14rem;
    }

    .outdated {
      opacity: 0.35;
    }

    p {
      padding: 18vh 1rem 0;
      color: var(--muted);
      text-align: center;
    }
  `,
})
export class SearchEverywhereComponent implements OnInit, OnChanges, OnDestroy {
  readonly mediaType = MediaType;
  @Input({ required: true }) query = "";
  @Input({ required: true }) sourceIds: number[] = [];
  @Input() useKeywords = false;
  @Output() open = new EventEmitter<Channel>();
  @Output() guide = new EventEmitter<Channel>();
  @Output() menu = new EventEmitter<{ event: MouseEvent; channel: Channel }>();
  @Output() seeAll = new EventEmitter<MediaType>();
  /** Only the rows with something in it. */
  found?: Found[];
  outdated = false;
  actors: ActorSearch = "looking";
  private request = 0;
  private subscription?: Subscription;

  constructor(
    private guides: GuideService,
    private memory: MemoryService,
    private progress: ProgressService,
  ) {}

  get searchesActors(): boolean {
    return this.query.length >= MIN_ACTOR_QUERY;
  }

  ngOnInit() {
    this.subscription = this.memory.Refresh.subscribe(() => this.look());
  }

  ngOnChanges() {
    this.actors = "looking";
    this.look();
  }

  ngOnDestroy() {
    this.request++;
    this.subscription?.unsubscribe();
  }

  private async look() {
    const request = ++this.request;
    this.outdated = true;
    const rows = await Promise.all(SECTIONS.map((section) => this.find(section)));
    if (request !== this.request) return;
    this.found = rows.filter((x) => x.channels.length > 0);
    this.outdated = false;
    const channels = rows.flatMap((x) => x.channels);
    this.guides.show(channels);
    this.progress.load(channels);
  }

  private async find(section: Found["section"]): Promise<Found> {
    const filters: Filters = {
      query: this.query,
      source_ids: this.sourceIds,
      media_types: [section.type],
      view_type: ViewMode.All,
      page: 1,
      sort: this.memory.Settings.default_sort,
      use_keywords: this.useKeywords,
    };
    let channels: Channel[] = [];
    try {
      channels = await invoke<Channel[]>("search", { filters });
    } catch (e) {
      // The other rows work without.
      console.error(e);
    }
    return { section, channels: channels.slice(0, MAX_SHOWN), more: channels.length > MAX_SHOWN };
  }
}
