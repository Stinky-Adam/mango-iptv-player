import { Component, EventEmitter, Input, OnDestroy, OnInit, Output } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { debounceTime, merge, Subscription } from "rxjs";
import { ChannelActionsService } from "../channel-actions.service";
import { GuideService } from "../guide/guide.service";
import { IconName } from "../icon/icon.component";
import { MemoryService } from "../memory.service";
import { Channel } from "../models/channel";
import { Filters } from "../models/filters";
import { MediaType } from "../models/mediaType";
import { getHomeRows, HOME_ROWS, HomeRow, showsHomeRow } from "../models/settings";
import { ViewMode } from "../models/viewMode";
import { VpnService } from "../vpn/vpn.service";
import { EditHomeModalComponent } from "./edit-home-modal.component";
import { Suggestion } from "./greeting.component";

/** A row, or two in one box. */
interface Block {
  id: HomeRow;
  /** The rows with TV channels in it. */
  channels: ("favorites" | "recent")[];
  section: MediaType;
  popular: boolean;
  added: boolean;
}

interface ChannelRow {
  name: string;
  icon: IconName;
  view: ViewMode;
  channels: Channel[];
}

const MAX_RECENT = 12;
/** What was just watched has to be saved first. */
const RELOAD_AFTER_MS = 400;

/** The page the app opens on: what to go on with, your channels, and what is popular. */
@Component({
  selector: "app-dashboard",
  templateUrl: "./dashboard.component.html",
  styleUrl: "./dashboard.component.css",
})
export class DashboardComponent implements OnInit, OnDestroy {
  readonly mediaType = MediaType;
  readonly viewMode = ViewMode;
  @Input({ required: true }) sourceIds: number[] = [];
  @Output() open = new EventEmitter<Channel>();
  @Output() guide = new EventEmitter<Channel>();
  @Output() menu = new EventEmitter<{ event: MouseEvent; channel: Channel; episode?: Channel }>();
  /** All favourite channels, or all channels in the history. */
  @Output() seeAll = new EventEmitter<ViewMode>();
  @Output() seeChannels = new EventEmitter<void>();
  favorites: Channel[] = [];
  /** Without the favourites, as those have a row of their own. */
  recent: Channel[] = [];
  loaded = false;
  /** That row knows whether it's there. Until then the rest waits, so nothing jumps down. */
  continueLoaded = false;
  suggestion?: Suggestion;
  private request = 0;
  private subscription?: Subscription;

  constructor(
    public vpn: VpnService,
    private actions: ChannelActionsService,
    private guides: GuideService,
    private memory: MemoryService,
  ) {}

  shows(row: HomeRow): boolean {
    return showsHomeRow(this.memory.Settings, row);
  }

  /** What is turned on, in the chosen order. Rows of the same kind share a box when they follow each other. */
  get blocks(): Block[] {
    const blocks: Block[] = [];
    for (const { id } of getHomeRows(this.memory.Settings)) {
      if (!this.shows(id)) continue;
      const section = id.endsWith("series") ? MediaType.serie : MediaType.movie;
      const [popular, added] = [id.startsWith("popular"), id.startsWith("added")];
      const channels = id === "favorites" || id === "recent" ? [id] : [];
      const before = blocks.at(-1);
      if (added && before?.popular && before.section === section) before.added = true;
      else if (channels.length > 0 && before?.channels.length) before.channels.push(...channels);
      else blocks.push({ id, channels, section, popular, added });
    }
    return blocks;
  }

  /** Without the empty ones. */
  getChannelRows(block: Block): ChannelRow[] {
    const rows = { favorites: { icon: "starred", view: ViewMode.Favorites }, recent: { icon: "history", view: ViewMode.History } } as const;
    return block.channels
      .map((id) => ({ ...rows[id], name: HOME_ROWS.find((x) => x.id === id)!.name, channels: this[id] }))
      .filter((x) => x.channels.length > 0);
  }

  /** Nothing jumps down once this is true. */
  get ready(): boolean {
    return this.loaded && (this.continueLoaded || !this.shows("continue"));
  }

  /** In the place of the channels, when there are none yet. */
  get hintAfter(): HomeRow | undefined {
    if (!this.shows("favorites") || !this.shows("recent") || this.favorites.length > 0 || this.recent.length > 0) return undefined;
    return getHomeRows(this.memory.Settings).find((x) => x.id === "favorites" || x.id === "recent")?.id;
  }

  /** Whatever comes of it, it isn't asked again. */
  async askName() {
    const modal = this.edit();
    // After it's on the page.
    setTimeout(() => document.querySelector<HTMLElement>("app-edit-home-modal .form-control")?.focus());
    await modal.result.catch(() => undefined);
    if (this.memory.Settings.first_name !== null) return;
    this.memory.Settings.first_name = "";
    await invoke("update_settings", { settings: this.memory.Settings }).catch((e) => console.error(e));
  }

  edit() {
    const modal = this.actions.openModal(EditHomeModalComponent, "EditHomeModal", { backdrop: true, size: "md", scrollable: true });
    // The channels of a row are only looked up when it's on.
    modal.componentInstance.changed.subscribe(() => this.load());
    return modal;
  }

  ngOnInit() {
    this.load();
    this.subscription = merge(this.actions.watched, this.actions.starred, this.memory.Refresh)
      .pipe(debounceTime(RELOAD_AFTER_MS))
      .subscribe(() => this.load());
  }

  ngOnDestroy() {
    this.request++;
    this.subscription?.unsubscribe();
  }

  get warning(): string | undefined {
    if (this.vpn.state === "failing") return "The VPN isn't connected. Nothing plays until it's back, or until you turn it off.";
    if (this.vpn.exposed) return "The VPN is on, but websites still see your normal address.";
    return undefined;
  }

  private async load() {
    const request = ++this.request;
    const [favorites, watched] = await Promise.all([
      this.shows("favorites") ? this.find(ViewMode.Favorites) : [],
      this.shows("recent") ? this.find(ViewMode.History) : [],
    ]);
    if (request !== this.request) return;
    const starred = new Set(favorites.map((x) => x.id));
    this.favorites = favorites;
    this.recent = watched.filter((x) => !starred.has(x.id)).slice(0, MAX_RECENT);
    this.loaded = true;
    this.guides.show([...this.favorites, ...this.recent]);
  }

  private async find(view: ViewMode): Promise<Channel[]> {
    const { favorites_sort, default_sort } = this.memory.Settings;
    const filters: Filters = {
      source_ids: this.sourceIds,
      media_types: [MediaType.livestream],
      view_type: view,
      page: 1,
      sort: favorites_sort ?? default_sort,
      use_keywords: false,
    };
    try {
      return await invoke<Channel[]>("search", { filters });
    } catch (e) {
      // The other rows work without.
      console.error(e);
      return [];
    }
  }
}
