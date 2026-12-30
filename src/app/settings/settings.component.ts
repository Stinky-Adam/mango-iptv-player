import { Component, ElementRef, HostListener, ViewChild } from "@angular/core";
import { debounceTime, distinctUntilChanged, fromEvent, map, Subscription } from "rxjs";
import { completeSettings, getHomeRows, HomeRow, MAX_NAME, LAST_PAGE, setHomeRow, Settings, showsHomeRow } from "../models/settings";
import { BackupService } from "../backup.service";
import { ChannelActionsService } from "../channel-actions.service";
import { EditedModalComponent } from "../edit-info/edited-modal.component";
import { LANGUAGES } from "../languages";
import { SECTIONS } from "../sidebar/sidebar.component";
import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { Router } from "@angular/router";
import { open } from "@tauri-apps/plugin-dialog";
import { Source } from "../models/source";
import { WhatsNewModalComponent } from "../whats-new-modal/whats-new-modal.component";
import { PlayerService } from "../embedded-player/player.service";
import { ErrorService } from "../error.service";
import { MemoryService } from "../memory.service";
import { ViewMode } from "../models/viewMode";
import { NgbModal } from "@ng-bootstrap/ng-bootstrap";
import { ConfirmService } from "../confirm.service";
import { ConfirmDeleteModalComponent } from "../confirm-delete-modal/confirm-delete-modal.component";
import { PosterService } from "../poster.service";
import { RefreshService } from "../refresh/refresh.service";
import { UpdateService } from "../update.service";
import { VpnService } from "../vpn/vpn.service";
import { getPage } from "../utils";
import { applyZoom, ZOOMS } from "../zoom";
import { SORT_TYPES, SortType, getSortTypeText } from "../models/sortType";
import { TourService } from "../tour/tour.service";
import { TrayService } from "../tray.service";
import { ON_MAC } from "../platform";
import { searchSettings } from "./search-settings";

type StartPage = number | "home" | "last" | "favourites";

@Component({
  selector: "app-settings",
  templateUrl: "./settings.component.html",
  styleUrl: "./settings.component.css",
})
export class SettingsComponent {
  subscriptions: Subscription[] = [];
  settings = new Settings();
  version = "";
  languages = LANGUAGES;
  volumes = [25, 50, 75, 100];
  sections = SECTIONS;
  getHomeRows = getHomeRows;
  readonly maxName = MAX_NAME;
  private saved: Promise<unknown> = Promise.resolve();
  sources: Source[] = [];
  expiries: Record<number, number> = {};
  sortTypes = SORT_TYPES;
  /** What is typed in the search box. */
  query = "";
  foundNothing = false;
  @ViewChild("mpvParams") mpvParams!: ElementRef;
  @ViewChild("page") page!: ElementRef<HTMLElement>;
  @ViewChild("searchBox") searchBox!: ElementRef<HTMLInputElement>;

  constructor(
    private router: Router,
    public memory: MemoryService,
    private nav: Router,
    private modal: NgbModal,
    public refresher: RefreshService,
    private error: ErrorService,
    public backup: BackupService,
    public vpn: VpnService,
    public update: UpdateService,
    private confirm: ConfirmService,
    private tray: TrayService,
    private tour: TourService,
    private player: PlayerService,
    private actions: ChannelActionsService,
    public posters: PosterService,
  ) { }

  _getSortTypeText(sortType: SortType) {
    return getSortTypeText(sortType);
  }

  isInputFocused(): boolean {
    const activeElement = document.activeElement;
    return (
      activeElement instanceof HTMLInputElement ||
      activeElement instanceof HTMLTextAreaElement ||
      activeElement instanceof HTMLSelectElement
    );
  }

  @HostListener("document:keydown", ["$event"])
  onKeyDown(event: KeyboardEvent) {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f" && !this.memory.ModalRef) {
      event.preventDefault();
      this.focusSearch();
      return;
    }
    if (
      event.key == "Escape" ||
      event.key == "BrowserBack" ||
      (event.key == "Backspace" && !this.isInputFocused())
    ) {
      if (this.memory.ModalRef) {
        if (!this.memory.ModalRef.componentInstance.busy) this.memory.ModalRef.dismiss();
      } else if (event.key === "Escape" && this.query) {
        this.endSearch();
      } else {
        this.goBack();
      }
      event.preventDefault();
    }
  }

  ngOnInit(): void {
    getVersion().then((x) => (this.version = x));
    this.getSettings();
    this.getSources();
    this.getExpiries();
    // A video that filled the window has to make room first.
    this.subscriptions.push(this.tray.findAsked.subscribe(() => setTimeout(() => this.focusSearch())));
  }

  private focusSearch() {
    this.searchBox.nativeElement.focus();
    this.searchBox.nativeElement.select();
  }

  search(query: string) {
    this.query = query.trim();
    this.foundNothing = !searchSettings(this.page.nativeElement, this.query);
    getPage().scrollTop = 0;
  }

  endSearch() {
    this.searchBox.nativeElement.value = "";
    this.search("");
    this.searchBox.nativeElement.focus();
  }

  private loaded = false;

  getSettings() {
    invoke<Partial<Settings>>("get_settings")
      .then((x) => {
        this.settings = completeSettings(x);
        this.loaded = true;
      })
      .catch((e) => this.error.handleError(e, "Your settings couldn't be opened"));
  }

  /** Two settings that are one choice: a section, or the favourites. */
  get startPage(): StartPage {
    if (this.settings.default_view === ViewMode.Favorites) return "favourites";
    if (this.settings.start_section === LAST_PAGE) return "last";
    return this.settings.start_section ?? "home";
  }

  set startPage(page: StartPage) {
    this.settings.default_view = page === "favourites" ? ViewMode.Favorites : ViewMode.All;
    this.settings.start_section = page === "last" ? LAST_PAGE : typeof page === "number" ? page : null;
    this.updateSettings();
  }

  showsHomeRow(row: HomeRow): boolean {
    return showsHomeRow(this.settings, row);
  }

  async toggleHomeRow(row: HomeRow, shown: boolean) {
    setHomeRow(this.settings, row, shown);
    await this.updateSettings();
  }

  getSources() {
    invoke("get_sources").then((x) => {
      this.sources = x as Source[];
      // The new ones don't know yet that something is being searched.
      if (this.query) setTimeout(() => (this.foundNothing = !searchSettings(this.page.nativeElement, this.query)));
      if (this.sources.length == 0) {
        this.memory.AddingAdditionalSource = false;
        this.nav.navigateByUrl("setup");
      }
    });
  }

  getExpiries() {
    this.memory.XtreamSourceIds.forEach(sourceId => {
      invoke("get_expiry", { sourceId })
        .then(expiry => this.expiries[sourceId] = expiry as number)
        .catch(e => console.error(e));
    });
  }

  ngAfterViewInit(): void {
    this.subscriptions.push(
      fromEvent(this.mpvParams.nativeElement, "keyup")
        .pipe(
          map((event: any) => {
            return event.target.value;
          }),
          debounceTime(500),
          distinctUntilChanged(),
        )
        .subscribe(async () => {
          await this.updateSettings();
        }),
    );
    this.subscriptions.push(
      this.memory.RefreshSources.subscribe((_) => {
        this.getSources();
      }),
    );
  }

  addSource() {
    this.memory.AddingAdditionalSource = true;
    this.nav.navigateByUrl("setup");
  }

  /** Any size that was typed in an earlier version stays a choice. */
  get zooms(): number[] {
    const { zoom } = this.settings;
    return ZOOMS.includes(zoom) ? ZOOMS : [...ZOOMS, zoom].sort((a, b) => a - b);
  }

  /** Changes straight away, while the setting itself stays in the same spot on the screen. */
  async changeZoom(setting: HTMLElement) {
    const getTop = () => setting.getBoundingClientRect().top * devicePixelRatio;
    const before = getTop();
    const resized = new Promise((resolve) => {
      window.addEventListener("resize", resolve, { once: true });
      setTimeout(resolve, 400);
    });
    await applyZoom(this.settings.zoom);
    await resized;
    getPage().scrollTop += (getTop() - before) / devicePixelRatio;
    await this.updateSettings();
  }

  showWhatsNew() {
    this.memory.AppVersion = "1.9.2";
    const modal = this.modal.open(WhatsNewModalComponent, { size: "lg", keyboard: false });
    modal.componentInstance.name = "WhatsNewModal";
    this.memory.addModal(modal);
  }

  async goBack() {
    await this.updateSettings();
    this.router.navigateByUrl("");
  }

  async showHidden() {
    await this.updateSettings();
    this.router.navigateByUrl("", { state: { view: ViewMode.Hidden } });
  }

  showEdited() {
    this.actions.openModal(EditedModalComponent, "EditedModal", { size: "lg", scrollable: true });
  }

  async replayTour() {
    await this.updateSettings();
    // A video that is still playing makes room.
    if (this.player.sessions.length > 0) await this.player.setMini(true);
    await this.tour.replay();
  }

  async updateSettings() {
    // They would all be replaced by the standard ones.
    if (!this.loaded) return;
    this.settings.mpv_params = this.settings.mpv_params?.trim();
    if (this.settings.mpv_params == "")
      this.settings.mpv_params = undefined;
    this.settings.refresh_on_start = this.settings.refresh_hours === 0;
    this.memory.Settings = this.settings;
    // One after the other, so an older save never ends up on top of a newer one.
    const settings = { ...this.settings };
    this.saved = this.saved
      .then(() => invoke("update_settings", { settings }))
      .catch((e) => this.error.handleError(e, "Your settings couldn't be saved"));
    await this.saved;
  }

  get recordingFolder(): string {
    return this.settings.recording_path || (ON_MAC ? "Movies/MangoIPTV" : "Videos\\MangoIPTV");
  }

  get downloadFolder(): string {
    return this.settings.download_path || `${this.recordingFolder}${ON_MAC ? "/" : "\\"}Downloads`;
  }

  async openFolder(downloads: boolean) {
    try {
      await invoke("open_saved_folder", { downloads });
    } catch (e) {
      this.error.handleError(e, "Couldn't open the folder");
    }
  }

  async selectFolder(downloads: boolean) {
    const folder = await open({
      multiple: false,
      directory: true,
      canCreateDirectories: true,
    });
    if (folder) {
      if (downloads) this.settings.download_path = folder;
      else this.settings.recording_path = folder;
      await this.updateSettings();
    }
  }

  async nuke() {
    const modal = this.modal.open(ConfirmDeleteModalComponent, {
      backdrop: "static",
      size: "md",
      keyboard: false,
    });
    modal.componentInstance.name = "ConfirmDeleteModal";
    this.memory.addModal(modal);
  }

  async clearHistory() {
    const sure = await this.confirm.ask({
      title: "Clear your history?",
      text: "It also forgets how far you got in movies and episodes. It can't be undone.",
      ok: "Clear history",
      cancel: "Keep it",
    });
    if (!sure) return;
    await this.memory.tryIPC(
      "Your history is cleared",
      "The history couldn't be cleared",
      async () => {
        await invoke("clear_history");
      },
    );
  }

  async toggleVpn(box: HTMLInputElement) {
    await this.vpn.setOn(box.checked);
    box.checked = this.vpn.status.on;
  }

  ngOnDestroy(): void {
    this.subscriptions.forEach((x) => x.unsubscribe());
  }
}
