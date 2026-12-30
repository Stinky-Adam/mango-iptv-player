import {
  AfterViewInit,
  Component,
  ElementRef,
  HostBinding,
  HostListener,
  OnDestroy,
  ViewChild,
} from "@angular/core";
import { Router } from "@angular/router";
import { invoke } from "@tauri-apps/api/core";
import { ConfirmService } from "../confirm.service";
import { AllowIn, KeyboardShortcutsHelpComponent, ShortcutInput } from "ng-keyboard-shortcuts";
import { ToastrService } from "ngx-toastr";
import { debounceTime, fromEvent, interval, Subject, Subscription } from "rxjs";
import { ChannelActionsService } from "../channel-actions.service";
import { ErrorService } from "../error.service";
import { CatchUpService } from "../guide/catch-up.service";
import { getGreeting } from "./greeting";
import { GuideService } from "../guide/guide.service";
import { PlayerService } from "../embedded-player/player.service";
import { MemoryService } from "../memory.service";
import { BulkActionType } from "../models/bulkActionType";
import { Channel } from "../models/channel";
import { Filters } from "../models/filters";
import { Category } from "../models/library";
import { MediaType } from "../models/mediaType";
import { completeSettings, LAST_PAGE, Settings } from "../models/settings";
import { FAVORITES_SORT_TYPES, SORT_TYPES, SortType } from "../models/sortType";
import { Source } from "../models/source";
import { SourceType } from "../models/sourceType";
import { ViewMode } from "../models/viewMode";
import { cleanCategory } from "../names";
import { ProgressService } from "../progress.service";
import { SECTIONS } from "../sidebar/sidebar.component";
import { RefreshService } from "../refresh/refresh.service";
import { SavedPage, SavedService } from "../saved/saved.service";
import { SportsService } from "../sports/sports.service";
import { TourPage, TourService } from "../tour/tour.service";
import { TrayService } from "../tray.service";
import { getPage, isInputFocused } from "../utils";
import { applyZoom } from "../zoom";
import { ActorSearch, MIN_ACTOR_QUERY } from "./actor-results.component";
import { VoiceButtonComponent } from "./voice-button.component";

/** Matches PAGE_SIZE in src-tauri/src/sql.rs */
const PAGE_SIZE = 60;
const SEARCH_AFTER_MS = 250;
/** What was just watched has to be saved first. */
const WATCHED_AFTER_MS = 400;
const EVERYTHING = [MediaType.livestream, MediaType.movie, MediaType.serie];
/** Loads more when less than this much is left to scroll, in screens. */
const LOAD_AHEAD = 1.5;
const SECTION_KEY = "section";
const HOME_KEY = "at-home";
const TIMELINE_KEY = "shows-guide";
const SMALL_MENU_KEY = "small-menu";
/** In the session storage, which is empty again when the app opens. */
const OPENED_KEY = "opened";
const CHECK_REFRESH_MS = 5 * 60_000;
const RETRY_REFRESH_MS = 60 * 60_000;
/** When the playlists may be refreshed by themselves again. */
let nextRefresh = 0;

const EMPTY_TEXTS: Partial<Record<ViewMode, string>> = {
  [ViewMode.Favorites]: "Nothing here yet. Right-click something, or press its star, to add it.",
  [ViewMode.History]: "Nothing here yet. What you watch shows up here.",
  [ViewMode.Hidden]: "Nothing is hidden.",
};

@Component({
  selector: "app-home",
  templateUrl: "./home.component.html",
  styleUrl: "./home.component.css",
})
export class HomeComponent implements AfterViewInit, OnDestroy {
  @ViewChild("search") search!: ElementRef<HTMLInputElement>;
  @ViewChild(KeyboardShortcutsHelpComponent) help?: KeyboardShortcutsHelpComponent;
  @ViewChild("voice") voice?: VoiceButtonComponent;
  readonly viewMode = ViewMode;
  readonly mediaType = MediaType;
  readonly bulkActionType = BulkActionType;
  readonly sections = SECTIONS;
  shortcuts: ShortcutInput[] = this.getShortcuts();

  /** The page with a bit of everything. The section is then the one that was open before. */
  atHome = false;
  /** What is searched for there, once the typing stops. */
  homeQuery = "";
  section = MediaType.livestream;
  filters?: Filters;
  channels: Channel[] = [];
  categories: Category[] = [];
  totals: Record<number, number> = {};
  category?: Category;
  /** Set by the button "Hide/Show". Only counts on the page with all categories, see `hiding`. */
  private hidingOn = false;
  loading = true;
  /** True while what is shown belongs to an earlier search. */
  outdated = false;
  reachedEnd = false;
  /** Set when the app couldn't open its own data. */
  failed = false;
  /** Set once the app is sorting a playlist it hasn't seen before. */
  organising = false;

  /** The film or show that is open. */
  details?: Channel;
  /** Where it was opened from, by clicking actors. */
  private detailsBefore: Channel[] = [];
  /** Set when it was opened from the downloads, to go back there. */
  private savedBefore?: { page: SavedPage; scroll: number; details?: Channel; detailsBefore: Channel[] };
  /** Whether the search found actors. */
  actorSearch: ActorSearch = "none";
  /** The channel whose guide is open. */
  guideChannel?: Channel;
  /** The list that another page asked for. */
  private readonly asked?: ViewMode;
  /** Shows the channels next to what they show today. Until something is chosen, it does so when there is a guide. */
  timeline = localStorage.getItem(TIMELINE_KEY) === "true";
  @HostBinding("class.small-menu") smallMenu = localStorage.getItem(SMALL_MENU_KEY) === "true";

  /** Of everything but the favourites, which have their own. */
  private listSort = SortType.provider;
  /** What the favourites looked like before something was dragged. */
  private beforeDrag?: Channel[];
  private savedOrder: Promise<unknown> = Promise.resolve();
  /** Only the answer to the newest search counts. */
  private request = 0;
  private typed = new Subject<string>();
  private listScroll = 0;
  /** How high the page was when it loaded more. */
  private heightBefore = 0;
  private subscriptions: Subscription[] = [];

  constructor(
    private router: Router,
    public memory: MemoryService,
    private toast: ToastrService,
    private error: ErrorService,
    public actions: ChannelActionsService,
    private guide: GuideService,
    private player: PlayerService,
    public refresher: RefreshService,
    public saved: SavedService,
    private tray: TrayService,
    private tour: TourService,
    private progress: ProgressService,
    private catchUp: CatchUpService,
    public sports: SportsService,
    private confirm: ConfirmService,
  ) {
    this.asked = this.router.getCurrentNavigation()?.extras.state?.["view"];
    this.start();
  }

  ngAfterViewInit() {
    this.subscriptions.push(
      fromEvent(getPage(), "scroll").subscribe(() => this.checkScrollEnd()),
      fromEvent(window, "resize")
        .pipe(debounceTime(200))
        .subscribe(() => this.checkScrollEnd()),
      this.typed.pipe(debounceTime(SEARCH_AFTER_MS)).subscribe(() => this.load()),
      this.memory.Refresh.subscribe((scroll) => {
        this.catchUp.load();
        this.loadTotals();
        this.loadCategories();
        if (!scroll) this.reload();
        else {
          this.load();
          getPage().scrollTo({ top: 0 });
        }
      }),
      interval(CHECK_REFRESH_MS).subscribe(() => this.refreshIfDue()),
      this.actions.starred.subscribe((channel) => this.updateFavorites(channel)),
      this.actions.watched.pipe(debounceTime(WATCHED_AFTER_MS)).subscribe(() => this.updateHistory()),
      this.tray.asked.subscribe(() => this.doTrayChoice()),
      this.tour.asked.subscribe((page) => this.showForTour(page)),
    );
  }

  ngOnDestroy() {
    this.saved.page = undefined;
    this.sports.shown = false;
    this.request++;
    this.subscriptions.forEach((x) => x.unsubscribe());
  }

  async start() {
    this.failed = false;
    this.catchUp.load();
    try {
      const [saved, sources] = await Promise.all([
        invoke<Partial<Settings>>("get_settings"),
        invoke<Source[]>("get_sources"),
      ]);
      const settings = completeSettings(saved);
      this.useSettings(settings, sources);
      if (sources.length === 0) {
        this.router.navigateByUrl("setup");
        return;
      }
      await this.setFirstTimeline();
      const first = this.chooseFirstPage(settings);
      // Going back from it returns to the page from before, so that one isn't forgotten.
      if (this.asked !== undefined) this.atHome = false;
      const view_type = this.asked ?? first;
      this.filters = {
        source_ids: Array.from(this.memory.Sources.keys()),
        view_type,
        media_types: [this.section],
        page: 1,
        sort: this.listSort,
        use_keywords: false,
      };
      await this.organise();
      this.loadTotals();
      this.loadCategories();
      this.load().then(() => {
        if (this.tabs && this.asked !== undefined && this.channels.length === 0) this.showOtherSection();
      });
      this.runOnce("epgCheckedOnStart", () => invoke("on_start_check_epg"));
      if (settings.resume_channel) this.runOnce("resumed", () => this.playLastChannel());
      // Before anything that would open a pop-up on top of it.
      this.tour.startIfAsked();
      this.refreshIfDue();
      this.guide.refresh();
      this.doTrayChoice();
    } catch (e) {
      this.error.handleError(e);
      this.failed = true;
    }
  }

  /** What was chosen in the menu next to the clock. */
  private async doTrayChoice() {
    // Not ready yet: it's done once the page is.
    if (!this.filters || this.organising) return;
    try {
      switch (this.tray.take()) {
        case "home":
          return this.goHome();
        case "live":
          return await this.chooseSection(MediaType.livestream);
        case "movies":
          return await this.chooseSection(MediaType.movie);
        case "series":
          return await this.chooseSection(MediaType.serie);
        case "favourites":
          return await this.show(ViewMode.Favorites);
        case "last":
          return await this.playLastChannel(true);
        case "refresh":
          return await this.refresher.ask();
        case "search":
          // A video that was open has to make room first: the page can only be typed in once it is visible.
          setTimeout(() => this.searchFocused || this.focusSearch());
          return;
        case "shortcuts":
          this.help?.toggle();
      }
    } catch (e) {
      this.error.handleError(e);
    }
  }

  private async showForTour(page: TourPage) {
    const { view_type, query } = this.filters ?? {};
    const isPlain = view_type === ViewMode.All && !query && !this.category && !this.details && !this.sports.shown && !this.saved.page;
    if (page === "home") {
      if (!isPlain || !this.atHome) await this.goHome();
    } else if (!isPlain || this.atHome || this.section !== MediaType.livestream) await this.chooseSection(MediaType.livestream);
  }

  private useSettings(settings: Settings, sources: Source[]) {
    this.memory.Settings = settings;
    applyZoom(settings.zoom);
    this.memory.Sources = new Map(sources.filter((x) => x.enabled).map((x) => [x.id!, x]));
    const ids = (type: SourceType) =>
      sources.filter((x) => x.source_type === type).map((x) => x.id!);
    this.memory.CustomSourceIds = new Set(ids(SourceType.Custom));
    this.memory.XtreamSourceIds = new Set(ids(SourceType.Xtream));
    this.listSort = settings.default_sort;
  }

  /** Not again when coming back from the settings. */
  private runOnce(key: string, action: () => Promise<unknown>) {
    if (sessionStorage.getItem(key)) return;
    sessionStorage.setItem(key, "true");
    action().catch((e) => this.error.handleError(e));
  }

  /** Playlists list every episode separately. This only takes time the first time. */
  private async organise() {
    const timer = setTimeout(() => (this.organising = true), 400);
    try {
      await invoke("organise_library");
    } catch (e) {
      this.error.handleError(e, "Failed to sort the series");
    }
    clearTimeout(timer);
    this.organising = false;
  }

  /** The chosen one when the app opens, after that the one that was open last. */
  private chooseFirstPage({ default_view, start_section }: Settings): ViewMode {
    const first = !sessionStorage.getItem(OPENED_KEY);
    sessionStorage.setItem(OPENED_KEY, "true");
    const isSection = (section: number) => SECTIONS.some((x) => x.type === section);
    const last = Number(localStorage.getItem(SECTION_KEY) ?? MediaType.livestream);
    if (isSection(last)) this.section = last;
    this.atHome = localStorage.getItem(HOME_KEY) !== "false";
    if (!first || (start_section === LAST_PAGE && default_view !== ViewMode.Favorites)) return ViewMode.All;
    this.setAtHome(start_section === null && default_view !== ViewMode.Favorites);
    if (start_section !== null && isSection(start_section)) this.section = start_section;
    return default_view === ViewMode.Favorites ? ViewMode.Favorites : ViewMode.All;
  }

  private setAtHome(atHome: boolean) {
    this.atHome = atHome;
    localStorage.setItem(HOME_KEY, String(atHome));
  }

  private async playLastChannel(explain = false) {
    const filters: Filters = {
      ...this.filters!,
      view_type: ViewMode.History,
      media_types: [MediaType.livestream],
      group_id: undefined,
      query: undefined,
      page: 1,
    };
    const [channel] = await invoke<Channel[]>("search", { filters });
    if (channel) await this.actions.play(channel);
    else if (explain) this.error.info("You haven't watched a channel yet");
  }

  /** Not while watching: a refresh gives every channel a new number. */
  private async refreshIfDue() {
    const hours = this.memory.Settings.refresh_hours;
    const watching = this.player.sessions.length > 0 || this.memory.Playing.size > 0;
    const busy = watching || this.memory.Loading || this.memory.ModalRef || this.tour.step;
    if (hours === null || busy || Date.now() < nextRefresh) return;
    const oldest = Date.now() / 1000 - hours * 3600;
    const isOld = (source: Source) =>
      (source.source_type === SourceType.M3ULink || source.source_type === SourceType.Xtream) &&
      (source.last_updated ?? 0) <= oldest;
    if (hours === 0 ? nextRefresh > 0 : ![...this.memory.Sources.values()].some(isOld)) return;
    // Also when it fails, so a provider that is down doesn't give an error every few minutes.
    nextRefresh = Date.now() + RETRY_REFRESH_MS;
    await this.refresher.startByItself();
    const sources = await invoke<Source[]>("get_sources");
    this.memory.Sources = new Map(sources.filter((x) => x.enabled).map((x) => [x.id!, x]));
  }

  private async loadTotals() {
    try {
      this.totals = await invoke("get_totals", { sourceIds: this.filters!.source_ids });
    } catch (e) {
      this.error.handleError(e);
    }
  }

  private async loadCategories() {
    const section = this.section;
    try {
      const categories = await invoke<Category[]>("get_categories", {
        sourceIds: this.filters!.source_ids,
        mediaType: section,
      });
      if (section === this.section) this.categories = categories;
    } catch (e) {
      this.error.handleError(e);
    }
  }

  async load(more = false) {
    if (!this.filters) return;
    const request = ++this.request;
    this.filters.sort = this.sort;
    if (!more) this.heightBefore = 0;
    if (this.atHome) {
      // Its rows look for themselves.
      this.homeQuery = this.filters.query?.trim() ?? "";
      this.channels = [];
      this.loading = this.outdated = false;
      return;
    }
    const filters = { ...this.filters, with_hidden: this.hiding, page: more ? this.filters.page + 1 : 1 };
    this.loading = true;
    try {
      const channels = await invoke<Channel[]>("search", { filters });
      if (request !== this.request) return;
      this.filters.page = filters.page;
      this.channels = more ? this.channels.concat(channels) : channels;
      this.reachedEnd = channels.length < PAGE_SIZE;
      this.guide.show(this.channels);
      this.progress.load(channels);
    } catch (e) {
      if (request !== this.request) return;
      this.reachedEnd = true;
      this.error.handleError(e);
    }
    this.loading = this.outdated = false;
    // A tall window may have room for more.
    setTimeout(() => this.checkScrollEnd());
  }

  /** The same list again after something in it changed: as far as it was, so nothing jumps. */
  private async reload() {
    const pages = this.filters?.page ?? 1;
    if (this.atHome || pages === 1) return this.load();
    const request = ++this.request;
    const filters = { ...this.filters!, with_hidden: this.hiding, sort: this.sort };
    this.loading = true;
    try {
      const search = (_: unknown, i: number) => invoke<Channel[]>("search", { filters: { ...filters, page: i + 1 } });
      const found = await Promise.all(Array.from({ length: pages }, search));
      if (request !== this.request) return;
      this.channels = found.flat();
      this.reachedEnd = found[pages - 1].length < PAGE_SIZE;
      this.guide.show(this.channels);
      this.progress.load(this.channels);
    } catch (e) {
      if (request !== this.request) return;
      this.error.handleError(e);
    }
    this.loading = this.outdated = false;
    this.heightBefore = 0;
    setTimeout(() => this.checkScrollEnd());
  }

  /** What is no longer a favourite leaves that list at once. */
  private updateFavorites({ id, favorite }: Channel) {
    for (const channel of [...this.channels, this.details]) if (channel?.id === id) channel!.favorite = favorite;
    if (this.atHome || !this.showsFavorites) return;
    if (!favorite) this.channels = this.channels.filter((x) => x.id !== id);
    // Only the search knows where a new one goes, and what moved up from the next page.
    if (favorite || !this.reachedEnd) this.reload();
  }

  /** What was just watched goes to the top there. */
  private updateHistory() {
    if (!this.atHome && this.filters?.view_type === ViewMode.History) this.reload();
  }

  private checkScrollEnd() {
    if (this.atHome || this.reachedEnd || this.loading || this.details || this.saved.page || this.sports.shown) return;
    const { scrollHeight, scrollTop, clientHeight } = getPage();
    if (scrollHeight - scrollTop - clientHeight >= clientHeight * LOAD_AHEAD) return;
    // What came last isn't drawn yet. Without this it could load thousands, which freezes the app.
    if (scrollHeight === this.heightBefore) return;
    this.heightBefore = scrollHeight;
    this.load(true);
  }

  // What is shown

  async goHome() {
    if (!this.filters) return;
    this.setAtHome(true);
    this.category = undefined;
    this.closeOpened();
    this.clearSearch();
    this.filters.view_type = ViewMode.All;
    this.filters.group_id = undefined;
    getPage().scrollTo({ top: 0 });
    await this.load();
  }

  /** From a row on the home page. */
  async showChannels(view: ViewMode) {
    this.setSection(MediaType.livestream);
    await this.show(view);
  }

  async chooseSection(section: MediaType) {
    this.setSection(section);
    await this.show(ViewMode.All);
  }

  private setSection(section: MediaType) {
    if (section === this.section) return;
    this.section = section;
    localStorage.setItem(SECTION_KEY, String(section));
    this.categories = [];
    this.loadCategories();
  }

  async show(view: ViewMode, category?: Category) {
    if (!this.filters) return;
    this.setAtHome(false);
    const listed = view === ViewMode.Favorites || view === ViewMode.History || view === ViewMode.Hidden;
    this.category = category;
    this.hidingOn = false;
    this.closeOpened();
    this.clearSearch();
    this.filters.view_type = view;
    this.filters.group_id = category?.id;
    this.filters.media_types = [this.section];
    this.outdated = true;
    getPage().scrollTo({ top: 0 });
    await this.setFirstTimeline();
    await this.load();
    if (listed && this.channels.length === 0) await this.showOtherSection();
  }

  /** Rather than an empty page when there are only favourite films, not channels. */
  private async showOtherSection() {
    const request = this.request;
    for (const { type } of SECTIONS) {
      if (type === this.section) continue;
      const filters = { ...this.filters!, media_types: [type], page: 1 };
      const channels = await invoke<Channel[]>("search", { filters }).catch(() => []);
      if (request !== this.request) return;
      if (channels.length === 0) continue;
      this.setSection(type);
      this.filters = filters;
      await this.load();
      return;
    }
  }

  async chooseTab(section: MediaType) {
    this.setSection(section);
    this.filters!.media_types = [section];
    this.outdated = true;
    getPage().scrollTo({ top: 0 });
    await this.load();
  }

  // Order

  private get showsFavorites(): boolean {
    return this.filters?.view_type === ViewMode.Favorites;
  }

  get sortTypes(): SortType[] {
    return this.showsFavorites ? FAVORITES_SORT_TYPES : SORT_TYPES;
  }

  get sort(): SortType {
    return (this.showsFavorites ? this.memory.Settings.favorites_sort : null) ?? this.listSort;
  }

  async chooseSort(sort: SortType) {
    if (this.showsFavorites) await this.saveFavoritesSort(sort);
    else this.listSort = sort;
    await this.load();
  }

  private async saveFavoritesSort(sort: SortType) {
    this.memory.Settings.favorites_sort = sort;
    try {
      await invoke("update_settings", { settings: this.memory.Settings });
    } catch (e) {
      this.error.handleError(e, "Your settings couldn't be saved");
    }
  }

  /** Not while searching, as most of the favourites are out of sight then. */
  get canReorder(): boolean {
    return this.showsFavorites && !this.filters?.query && this.channels.length > 1;
  }

  moveChannel({ from, to }: { from: number; to: number }) {
    this.beforeDrag ??= this.channels;
    const channels = [...this.channels];
    channels.splice(to, 0, ...channels.splice(from, 1));
    this.channels = channels;
  }

  undoDrag() {
    this.channels = this.beforeDrag ?? this.channels;
    this.beforeDrag = undefined;
  }

  async saveOrder() {
    this.beforeDrag = undefined;
    const ids = this.channels.map((x) => x.id);
    const filters = { ...this.filters!, sort: this.sort };
    const first = this.sort !== SortType.userDefined;
    // One after the other, so an older order never ends up on top of a newer one.
    this.savedOrder = this.savedOrder.then(async () => {
      try {
        await invoke("reorder_favorites", { ids, filters });
        if (!first) return;
        await this.saveFavoritesSort(SortType.userDefined);
        this.toast.success("Your own order is saved. The sort button changes it back");
      } catch (e) {
        this.error.handleError(e, "The new order couldn't be saved");
      }
    });
    await this.savedOrder;
  }

  get tabs(): boolean {
    const view = this.filters?.view_type;
    return view === ViewMode.Favorites || view === ViewMode.History || view === ViewMode.Hidden;
  }

  /** Lists that aren't in the menu on the left, so they have a button to go back. */
  get isApart(): boolean {
    const view = this.filters?.view_type;
    return !this.atHome && (view === ViewMode.History || view === ViewMode.Hidden);
  }

  /** Such as Movie Categories. */
  get heading(): string {
    return SECTIONS.find((x) => x.type === this.section)!.heading;
  }

  get title(): string {
    if (this.atHome) return getGreeting(this.memory.Settings);
    if (this.category) return cleanCategory(this.category.name).replace(/\s*\|\s*/g, " ");
    const section = SECTIONS.find((x) => x.type === this.section)!.name;
    switch (this.filters?.view_type) {
      case ViewMode.Favorites:
        return "Favourites";
      case ViewMode.History:
        return "History";
      case ViewMode.Hidden:
        return "Hidden";
      case ViewMode.Categories:
        return this.heading;
      default:
        return section;
    }
  }

  get count(): number | undefined {
    if (this.atHome) return undefined;
    if (this.filters?.query) return this.reachedEnd ? this.channels.length || undefined : undefined;
    if (this.category) return this.category.count;
    if (this.filters?.view_type === ViewMode.All) return this.totals[this.section];
    if (this.filters?.view_type === ViewMode.Categories) return this.categories.length || undefined;
    return undefined;
  }

  /** Films and shows can also be found by who is in them. */
  get searchesActors(): boolean {
    return this.showsPosters && !this.tabs && (this.filters?.query?.trim().length ?? 0) >= MIN_ACTOR_QUERY;
  }

  get placeholder(): string {
    if (this.atHome) return "Search everything";
    return `Search ${this.title}${this.showsPosters && !this.tabs ? " or actors" : ""}`;
  }

  get emptyText(): string {
    if (this.searchesActors && this.actorSearch === "looking") return "Looking for actors...";
    if (this.filters?.query) return `Nothing found for "${this.filters.query}".`;
    return EMPTY_TEXTS[this.filters?.view_type ?? ViewMode.All] ?? "Nothing here.";
  }

  /** The guide of a channel gets a column of its own. */
  resizeMenu() {
    this.smallMenu = !this.smallMenu;
    localStorage.setItem(SMALL_MENU_KEY, String(this.smallMenu));
  }

  @HostBinding("class.with-guide") get showsGuide(): boolean {
    return !!this.guideChannel && !this.saved.page && !this.sports.shown;
  }

  get showsPosters(): boolean {
    const categories = this.filters?.view_type === ViewMode.Categories && !this.category;
    return this.section !== MediaType.livestream && !categories && !this.atHome;
  }

  /** What to go on with, and what is popular: at the top of all films and all series. */
  get showsRows(): boolean {
    const all = !this.atHome && this.filters?.view_type === ViewMode.All && !this.category && !this.filters.query;
    return all && this.section !== MediaType.livestream && !this.organising && !this.failed;
  }

  chooseTimeline(timeline: boolean) {
    this.timeline = timeline;
    localStorage.setItem(TIMELINE_KEY, String(timeline));
  }

  private async setFirstTimeline() {
    const isThere = await this.guide.isThere();
    if (localStorage.getItem(TIMELINE_KEY) === null) this.timeline = isThere;
  }

  get canShowTimeline(): boolean {
    return (
      !this.atHome &&
      this.section === MediaType.livestream &&
      (this.filters?.view_type !== ViewMode.Categories || !!this.category) &&
      this.filters?.view_type !== ViewMode.Hidden
    );
  }

  getCount(channel: Channel): number | undefined {
    if (channel.media_type !== MediaType.group) return undefined;
    return this.categories.find((x) => x.id === channel.id)?.count;
  }

  trackChannel = (_: number, channel: Channel) => `${channel.media_type}-${channel.id}`;

  // Opening things

  async open(channel: Channel) {
    if (channel.media_type === MediaType.group) {
      const count = this.getCount(channel) ?? 0;
      await this.show(ViewMode.Categories, { id: channel.id!, name: channel.name!, count, hidden: channel.hidden });
      return;
    }
    // While choosing something for Multiview, a click always plays it.
    const film = channel.media_type === MediaType.movie && !channel.series_id;
    if (channel.media_type === MediaType.serie || (film && !this.actions.isChoosing())) {
      this.guideChannel = undefined;
      if (this.details) this.detailsBefore.push(this.details);
      else this.listScroll = getPage().scrollTop;
      this.details = channel;
      getPage().scrollTo({ top: 0 });
      return;
    }
    await this.actions.play(channel);
  }

  /** The film or show of a download. */
  openFromSaved(channel: Channel) {
    const { details, detailsBefore } = this;
    this.savedBefore = { page: this.saved.page!, scroll: getPage().scrollTop, details, detailsBefore };
    this.saved.page = undefined;
    this.guideChannel = undefined;
    this.detailsBefore = [];
    this.details = channel;
    getPage().scrollTo({ top: 0 });
  }

  /** Goes back to the film that this one was opened from, or else to the downloads or the list. */
  closeDetails() {
    const before = this.savedBefore;
    if (before && this.detailsBefore.length === 0) {
      this.savedBefore = undefined;
      this.details = before.details;
      this.detailsBefore = before.detailsBefore;
      this.saved.page = before.page;
      setTimeout(() => getPage().scrollTo({ top: before.scroll }));
      return;
    }
    this.details = this.detailsBefore.pop();
    if (this.details) {
      getPage().scrollTo({ top: 0 });
      return;
    }
    // After the list is back.
    setTimeout(() => getPage().scrollTo({ top: this.listScroll }));
  }

  private closeOpened() {
    this.saved.page = undefined;
    this.sports.shown = false;
    this.details = undefined;
    this.detailsBefore = [];
    this.savedBefore = undefined;
    this.guideChannel = undefined;
  }

  async hideCategory(category: Category) {
    const hidden = !category.hidden;
    const group = { id: category.id, name: category.name, media_type: MediaType.group, hidden: !hidden };
    await this.actions.toggleHidden(group, this.section);
    // It didn't work.
    if (group.hidden !== hidden || this.category?.id !== category.id) return;
    if (hidden) await this.show(ViewMode.All);
    else this.category = { ...category, hidden };
  }

  /** In the list of what is hidden. */
  async showAgain(channel: Channel) {
    await this.actions.toggleHidden(channel, this.section);
  }

  /** On the page with all categories of a section. */
  get canHide(): boolean {
    return !this.atHome && !this.category && this.filters?.view_type === ViewMode.Categories;
  }

  /** A click on a category then hides it, or shows it again. */
  get hiding(): boolean {
    return this.hidingOn && this.canHide;
  }

  async toggleHiding() {
    this.hidingOn = !this.hiding;
    await this.load();
  }

  async switchCategory(channel: Channel) {
    const hidden = !channel.hidden;
    channel.hidden = hidden;
    try {
      await this.actions.hideGroup(channel.id!, hidden, this.section);
      this.loadTotals();
      this.loadCategories();
    } catch (e) {
      channel.hidden = !hidden;
      this.error.handleError(e, `Failed to change "${channel.name}"`);
    }
  }

  // Searching

  /** Whose names voice search listens for. */
  get voiceTypes(): MediaType[] {
    return this.atHome ? EVERYTHING : (this.filters?.media_types ?? [this.section]);
  }

  onSearch(query: string) {
    if (!this.filters) return;
    this.filters.query = query;
    this.actorSearch = "looking";
    this.outdated = true;
    getPage().scrollTo({ top: 0 });
    this.typed.next(query);
  }

  clearSearch() {
    this.voice?.cancel();
    if (this.search) this.search.nativeElement.value = "";
    this.filters!.query = "";
  }

  async endSearch() {
    this.clearSearch();
    await this.load();
  }

  async searchIn(section: MediaType) {
    const query = this.filters!.query;
    this.setAtHome(false);
    this.actorSearch = "looking";
    this.setSection(section);
    this.category = undefined;
    this.filters = {
      ...this.filters!,
      query,
      media_types: [section],
      view_type: ViewMode.All,
      group_id: undefined,
    };
    this.outdated = true;
    await this.load();
  }

  async toggleKeywords() {
    this.filters!.use_keywords = !this.filters!.use_keywords;
    await this.load();
  }

  /** It can be thousands of channels, and there is no way back. */
  private async askForAll(action: BulkActionType): Promise<boolean> {
    const count = this.count ? ` (${this.count.toLocaleString("en-GB")})` : "";
    const section = SECTIONS.find((x) => x.type === this.section)?.name;
    const place = this.tabs ? `under ${section} in "${this.title}"` : `in "${this.title}"`;
    const all = this.filters?.query ? `everything found for "${this.filters.query}"` : `everything ${place}`;
    const ownFavorites = this.filters?.view_type === ViewMode.Favorites && !this.filters.query;
    const [text, ok] = {
      [BulkActionType.Hide]: [`This hides ${all}${count}. You can find it again in the settings, under "Hidden".`, "Hide all"],
      [BulkActionType.Unhide]: [`This shows ${all}${count} again.`, "Show all"],
      [BulkActionType.Favorite]: [`This adds ${all}${count} to your favourites.`, "Add all"],
      [BulkActionType.Unfavorite]: [ownFavorites ? `This removes all your ${section} favourites.` : `This removes ${all} from your favourites.`, "Remove all"],
    }[action];
    const danger = action === BulkActionType.Hide || action === BulkActionType.Unfavorite;
    const icon = action === BulkActionType.Hide ? "hidden" : action === BulkActionType.Unhide ? "eye" : "star";
    return await this.confirm.ask({ title: `${ok}?`, text, ok, icon, danger });
  }

  async bulkAction(action: BulkActionType) {
    if (!(await this.askForAll(action))) return;
    try {
      await invoke("bulk_update", { filters: this.filters, action });
      this.memory.Refresh.next(false);
      this.toast.success("Changed everything in this list");
    } catch (e) {
      this.error.handleError(e);
    }
  }

  // Keyboard

  private get searchFocused(): boolean {
    return document.activeElement === this.search?.nativeElement;
  }

  focusSearch() {
    if (this.searchFocused) {
      this.focusTile(0);
      return;
    }
    this.saved.page = undefined;
    this.sports.shown = false;
    this.savedBefore = undefined;
    this.detailsBefore = [];
    if (this.details) this.closeDetails();
    getPage().scrollTo({ top: 0 });
    this.search.nativeElement.focus({ preventScroll: true });
    this.search.nativeElement.select();
  }

  private getTiles(): HTMLElement[] {
    return Array.from(document.querySelectorAll<HTMLElement>("app-home [data-tile]"));
  }

  private focusTile(index: number) {
    const tile = this.getTiles()[index];
    tile?.focus({ preventScroll: true });
    tile?.scrollIntoView({ block: "nearest" });
  }

  /** Moves between the tiles, however many fit next to each other. */
  private move(event: KeyboardEvent) {
    const busy = this.memory.currentContextMenu?.menuOpen || this.memory.ModalRef;
    if (busy || (isInputFocused() && !this.searchFocused)) {
      const button = document.activeElement?.tagName === "BUTTON";
      if (busy || !button) return;
    }
    const tiles = this.getTiles();
    if (tiles.length === 0) return;
    if (this.searchFocused) {
      if (event.key !== "ArrowDown") return;
      event.preventDefault();
      this.focusTile(0);
      return;
    }
    event.preventDefault();
    const current = tiles.indexOf(document.activeElement as HTMLElement);
    if (current === -1) {
      this.focusTile(0);
      return;
    }
    if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
      const target = current + (event.key === "ArrowLeft" ? -1 : 1);
      if (tiles[target]) this.focusTile(target);
      return;
    }
    const target = this.findInNextRow(tiles, current, event.key === "ArrowUp" ? -1 : 1);
    if (target !== undefined) this.focusTile(target);
    else if (event.key === "ArrowUp" && !this.details) this.focusSearch();
  }

  /** The closest one above or below. Not every row has as many next to each other. */
  private findInNextRow(tiles: HTMLElement[], current: number, step: -1 | 1): number | undefined {
    const from = tiles[current].getBoundingClientRect();
    const center = (from.left + from.right) / 2;
    let row: DOMRect | undefined;
    let best: number | undefined;
    let distance = Infinity;
    for (let i = current + step; tiles[i]; i += step) {
      const box = tiles[i].getBoundingClientRect();
      // Out of sight, in a list under what is open.
      if (box.height === 0) continue;
      const beyond = step > 0 ? box.top >= from.bottom - 1 : box.bottom <= from.top + 1;
      if (!beyond) continue;
      row ??= box;
      if (box.top >= row.bottom || box.bottom <= row.top) break;
      const away = Math.abs((box.left + box.right) / 2 - center);
      if (away < distance) {
        distance = away;
        best = i;
      }
    }
    return best;
  }

  @HostListener("document:keydown", ["$event"])
  onKeyDown(event: KeyboardEvent) {
    if (event.key.startsWith("Arrow") && !event.ctrlKey && !event.altKey) this.move(event);
    const typing = isInputFocused() && document.activeElement?.tagName !== "BUTTON";
    if (
      event.key === "Escape" ||
      event.key === "BrowserBack" ||
      (event.key === "Backspace" && !typing)
    ) {
      event.preventDefault();
      this.goBack();
    }
  }

  /** Closes or leaves whatever was opened last. */
  async goBack() {
    const modal = this.memory.ModalRef;
    if (modal) {
      const { name, started, busy: working } = modal.componentInstance;
      const busy = working || (name === "RestreamModalComponent" && started);
      // Not `close`, as that would be an answer.
      if (!busy) modal.dismiss();
    } else if (this.memory.currentContextMenu?.menuOpen) this.memory.currentContextMenu.closeMenu();
    else if (this.voice?.on) this.voice.cancel();
    else if (this.saved.page) this.saved.page = undefined;
    else if (this.showsGuide) this.guideChannel = undefined;
    else if (this.details) this.closeDetails();
    else if (this.sports.shown) this.sports.close();
    else if (this.filters?.query) await this.endSearch();
    else if (this.searchFocused) this.focusTile(0);
    else if (this.hiding) await this.toggleHiding();
    else if (this.category) {
      await this.show(this.filters?.view_type === ViewMode.Categories ? ViewMode.Categories : ViewMode.All);
    } else if (this.filters?.view_type === ViewMode.Categories) await this.show(ViewMode.All);
    else if (this.isApart) {
      if (this.filters?.view_type === ViewMode.Hidden) this.router.navigateByUrl("settings");
      else await this.goHome();
    }
  }

  private getShortcuts(): ShortcutInput[] {
    const shortcut = (
      key: string | string[],
      label: string,
      description: string,
      command: () => unknown,
    ): ShortcutInput => ({
      key,
      label,
      description,
      preventDefault: true,
      allowIn: [AllowIn.Input],
      command,
    });
    return [
      shortcut(["ctrl + f", "ctrl + space"], "Search", "Go to search", () => this.focusSearch()),
      // Selects the text instead while searching.
      { ...shortcut("ctrl + a", "Lists", "Everything", () => this.show(ViewMode.All)), allowIn: [] },
      shortcut("ctrl + s", "Lists", "Categories", () => this.show(ViewMode.Categories)),
      shortcut("ctrl + d", "Lists", "History", () => this.show(ViewMode.History)),
      shortcut("ctrl + r", "Lists", "Favourites", () => this.show(ViewMode.Favorites)),
      shortcut("ctrl + h", "Sections", "Home", () => this.goHome()),
      shortcut("ctrl + q", "Sections", "Live TV", () => this.chooseSection(MediaType.livestream)),
      shortcut("ctrl + w", "Sections", "Movies", () => this.chooseSection(MediaType.movie)),
      shortcut("ctrl + e", "Sections", "Series", () => this.chooseSection(MediaType.serie)),
    ];
  }
}
