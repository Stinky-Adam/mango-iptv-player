import { Component, ElementRef, HostListener, NgZone, OnDestroy, OnInit } from "@angular/core";
import { NgForm } from "@angular/forms";
import { Router } from "@angular/router";
import { NgbModal } from "@ng-bootstrap/ng-bootstrap";
import { invoke } from "@tauri-apps/api/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { ConfirmDeleteModalComponent } from "../confirm-delete-modal/confirm-delete-modal.component";
import { IconName } from "../icon/icon.component";
import { MemoryService } from "../memory.service";
import { completeSettings, MAX_NAME } from "../models/settings";
import { Source } from "../models/source";
import { SourceType } from "../models/sourceType";
import { findLogin } from "./login";
import { Explanation, EXPLANATIONS, Failure, Problem } from "./problems";
import { forThisComputer } from "../platform";
import { TourService } from "../tour/tour.service";

type Step = "welcome" | "name" | "choose" | "details" | "working" | "done";

/** Matches `Added` in src-tauri/src/setup.rs */
interface Added {
  channels: number;
  movies: number;
  series: number;
  /** Seconds since 1970 */
  expires: number | null;
}

interface Kind {
  type: SourceType;
  icon: IconName;
  name: string;
  hint: string;
}

interface Text {
  title: string;
  intro: string;
  button: string;
}

const LAST_STAGE = 2;
const LONG_WAIT_MS = 15_000;
const DATE = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "long", year: "numeric" });

/** Adds a playlist, one question at a time. The first thing that someone new sees. */
@Component({
  selector: "app-setup",
  templateUrl: "./setup.component.html",
  styleUrl: "./setup.component.css",
})
export class SetupComponent implements OnInit, OnDestroy {
  step: Step = "welcome";
  readonly maxName = MAX_NAME;
  firstName = "";
  types = SourceType;
  kinds: Kind[] = [
    {
      type: SourceType.Xtream,
      icon: "user",
      name: "Xtream Codes login",
      hint: "A server address, username and password",
    },
    { type: SourceType.M3ULink, icon: "link", name: "M3U link (URL)", hint: "One long web address, often with “m3u” in it" },
    { type: SourceType.M3U, icon: "file", name: "M3U file", hint: forThisComputer("A playlist saved on this PC, ending in .m3u or .m3u8") },
  ];
  texts: Record<number, Text> = {
    [SourceType.Xtream]: {
      title: "Xtream Codes login",
      intro: "Copy these from your provider. Any kind of address will do: the app works out the rest.",
      button: "Connect",
    },
    [SourceType.M3ULink]: {
      title: "M3U link",
      intro: "Paste the whole address, however long it is.",
      button: "Connect",
    },
    [SourceType.M3U]: {
      title: "M3U file",
      intro: "If you also have a link, use that instead: it keeps your channels up to date.",
      button: "Choose the file",
    },
    [SourceType.Custom]: {
      title: "Start an empty list",
      intro: "You can add your own channels to it afterwards.",
      button: "Create the list",
    },
    [SourceType.CustomImport]: {
      title: "Open a shared list",
      intro: "A list that somebody made in this app or in Fred TV, ending in .otvp.",
      button: "Choose the file",
    },
  };
  /** The one of the stages that is busy. */
  stage = 0;
  source: Source = { source_type: SourceType.Xtream, enabled: true, use_tvg_id: false };
  showPassword = false;
  moreOptions = false;
  submitted = false;
  filledIn = false;
  takingLong = false;
  cancelling = false;
  problem?: Problem;
  explanation?: Explanation;
  /** For when the explanation isn't enough. */
  details = "";
  added?: Added;
  private unlisten?: UnlistenFn;
  private destroyed = false;
  private longWait?: ReturnType<typeof setTimeout>;

  constructor(
    private router: Router,
    private zone: NgZone,
    private el: ElementRef<HTMLElement>,
    private modal: NgbModal,
    public memory: MemoryService,
    private tour: TourService,
  ) {}

  async ngOnInit() {
    if (this.memory.AddingAdditionalSource) this.step = "choose";
    const unlisten = await listen<number>("setup-progress", ({ payload }) =>
      this.zone.run(() => (this.stage = payload)),
    );
    if (this.destroyed) unlisten();
    else this.unlisten = unlisten;
  }

  ngOnDestroy() {
    this.destroyed = true;
    this.unlisten?.();
    clearTimeout(this.longWait);
  }

  @HostListener("document:keydown", ["$event"])
  onKeyDown(event: KeyboardEvent) {
    const typing = event.target instanceof HTMLInputElement;
    if (this.modal.hasOpenModals() || !this.canGoBack) return;
    if (event.key === "Escape" || (event.key === "Backspace" && !typing)) {
      event.preventDefault();
      this.goBack();
    }
  }

  get text(): Text {
    return this.texts[this.source.source_type!];
  }

  get canGoBack(): boolean {
    return this.step === "details" || this.step === "choose" || this.step === "name";
  }

  /** Matches `Stage` in src-tauri/src/setup.rs. A file on this PC only has to be read. */
  get stages(): { name: string; index: number }[] {
    const withLogin = this.source.source_type === SourceType.Xtream;
    const stages = [
      { name: withLogin ? "Signing in to your provider" : "Opening your link", index: 0 },
      { name: "Getting channels, movies and series", index: 1 },
      { name: "Putting everything in order", index: LAST_STAGE },
    ];
    return this.source.source_type === SourceType.M3U ? stages.slice(-1) : stages;
  }

  /** What has come in is being saved, which only takes a moment. */
  get saving(): boolean {
    return this.stage === LAST_STAGE;
  }

  get counts(): { count: number; name: string }[] {
    if (!this.added) return [];
    const { channels, movies, series } = this.added;
    return [
      { count: channels, name: channels === 1 ? "channel" : "channels" },
      { count: movies, name: movies === 1 ? "movie" : "movies" },
      { count: series, name: "series" },
    ].filter((x) => x.count > 0);
  }

  get expires(): string | undefined {
    return this.added?.expires ? DATE.format(this.added.expires * 1000) : undefined;
  }

  go(step: Step) {
    this.step = step;
    // After the new step is on the page.
    setTimeout(() => this.el.nativeElement.querySelector<HTMLElement>("[data-first]")?.focus());
  }

  /** The name was already given when this isn't the first playlist ever. */
  async begin() {
    let known: string | null = null;
    try {
      known = completeSettings(await invoke("get_settings")).first_name;
    } catch (e) {
      console.error(e);
    }
    this.firstName ||= known ?? "";
    this.go(known ? "choose" : "name");
  }

  /** Empty when it was skipped. */
  async saveName(name: string) {
    this.firstName = name.trim();
    try {
      const settings = completeSettings(await invoke("get_settings"));
      settings.first_name = this.firstName;
      await invoke("update_settings", { settings });
      this.memory.Settings = settings;
    } catch (e) {
      // Only the greeting needs it, so that's no reason to stop here.
      console.error(e);
    }
    this.go("choose");
  }

  goBack() {
    this.forgetProblem();
    if (this.step === "details") this.go("choose");
    else if (this.memory.AddingAdditionalSource) this.leave("settings");
    else this.go("welcome");
  }

  choose(type: SourceType) {
    this.source.source_type = type;
    this.submitted = this.moreOptions = false;
    this.forgetProblem();
    this.go("details");
  }

  /** Fills in everything when the pasted text has it all. */
  onPaste(event: ClipboardEvent) {
    const text = event.clipboardData?.getData("text").trim() ?? "";
    // A link on its own is what was asked for there.
    if (this.source.source_type === SourceType.M3ULink && !/\s/.test(text)) return;
    if (this.useLogin(text)) event.preventDefault();
  }

  /** For links that got there in another way than pasting. */
  onAddressChange() {
    if (this.source.source_type === SourceType.Xtream) this.useLogin(this.source.url ?? "");
  }

  private useLogin(text: string): boolean {
    const login = findLogin(text);
    if (!login) return false;
    Object.assign(this.source, login);
    this.source.source_type = SourceType.Xtream;
    this.filledIn = true;
    this.forgetProblem();
    return true;
  }

  forgetProblem() {
    this.problem = this.explanation = undefined;
    this.details = "";
  }

  async submit(form: NgForm) {
    this.submitted = true;
    if (form.invalid) {
      this.el.nativeElement.querySelector<HTMLElement>("input.ng-invalid")?.focus();
      return;
    }
    this.forgetProblem();
    const { source_type } = this.source;
    if (source_type === SourceType.Custom) {
      await this.finish(() => invoke("add_custom_source", { name: this.source.name?.trim() }));
    } else if (source_type === SourceType.CustomImport) {
      const path = await this.pickFile("Open a shared list", ["otvp"]);
      const nameOverride = this.source.name?.trim() || undefined;
      if (path) await this.finish(() => invoke("import", { path, nameOverride }));
    } else if (source_type === SourceType.M3U) {
      const path = await this.pickFile("Open your playlist", ["m3u", "m3u8"]);
      if (path) await this.connect({ url: path });
    } else await this.connect({});
  }

  async cancel() {
    this.cancelling = true;
    await invoke("cancel_setup");
  }

  start() {
    if (!this.memory.AddingAdditionalSource) this.tour.offer();
    this.leave("");
  }

  async nuke() {
    const modal = this.modal.open(ConfirmDeleteModalComponent, { backdrop: "static", size: "md" });
    modal.componentInstance.name = "ConfirmDeleteModal";
  }

  private leave(to: string) {
    this.memory.AddingAdditionalSource = false;
    this.router.navigateByUrl(to);
  }

  private async pickFile(title: string, extensions: string[]): Promise<string | null> {
    return await open({ title, multiple: false, directory: false, filters: [{ name: "Playlist", extensions }] });
  }

  private async connect(changes: Partial<Source>) {
    const withLogin = this.source.source_type === SourceType.Xtream;
    const source: Source = {
      ...this.source,
      ...changes,
      // Left empty, the app thinks of one.
      name: this.source.name ?? "",
      username: withLogin ? this.source.username : undefined,
      password: withLogin ? this.source.password : undefined,
    };
    this.stage = this.stages[0].index;
    this.takingLong = this.cancelling = false;
    this.longWait = setTimeout(() => (this.takingLong = true), LONG_WAIT_MS);
    this.go("working");
    try {
      this.added = await invoke<Added>("add_playlist", { source });
      this.go("done");
    } catch (e) {
      this.showFailure(e);
    }
    clearTimeout(this.longWait);
  }

  /** For lists without a provider. */
  private async finish(add: () => Promise<unknown>) {
    try {
      await add();
      this.added = { channels: 0, movies: 0, series: 0, expires: null };
      this.go("done");
    } catch (e) {
      this.showFailure({ problem: "other", details: String(e) });
    }
  }

  private showFailure(error: unknown) {
    const { problem, details } = error as Failure;
    this.problem = problem in EXPLANATIONS ? problem : "other";
    this.explanation = this.problem === "cancelled" ? undefined : EXPLANATIONS[this.problem];
    this.details = this.problem === "other" ? details || String(error) : "";
    this.go("details");
  }
}
