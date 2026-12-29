import { Component, OnDestroy, OnInit } from "@angular/core";
import { NgbActiveModal } from "@ng-bootstrap/ng-bootstrap";
import { invoke } from "@tauri-apps/api/core";
import { Question } from "../confirm-modal/confirm-modal.component";
import { ConfirmService } from "../confirm.service";
import { Channel } from "../models/channel";
import { MediaType } from "../models/mediaType";
import { describeChannel, splitYear } from "../names";

/** What the user changed. Matches `Edit` in src-tauri/src/edits.rs */
export interface Edit {
  name?: string | null;
  image?: string | null;
  imdb_id?: string | null;
  guide?: GuideChoice | null;
}

/** A channel in one of the TV guides. */
export interface GuideChoice {
  key: number;
  id: string;
  name: string;
}

interface ListedGuide extends GuideChoice {
  /** Which guide it's in. */
  guide: string;
  /** What is on, if that is known. */
  now?: string | null;
}

/** What this closes with, once saved. */
export interface EditResult {
  channel: Channel;
  /** Whether it may have another TV guide now. */
  guide: boolean;
}

type Tab = "logo" | "guide";

export function getRestoreQuestion(channel: Channel): Pick<Question, "title" | "text" | "ok" | "icon"> {
  const live = channel.media_type === MediaType.livestream;
  const what = live ? "The name, logo and TV guide you chose are" : "The name, cover and title you chose are";
  return {
    title: "Restore to default?",
    text: `${what} forgotten, and it's "${channel.real_name ?? channel.name}" again, as in your playlist.`,
    ok: "Restore",
    icon: "history",
  };
}

interface Logo {
  name: string;
  country?: string | null;
  image: string;
}

interface Title {
  imdb_id: string;
  title: string;
  year?: string | null;
  poster?: string | null;
}

const SEARCH_AFTER_MS = 350;

/** Changes the name, logo and TV guide of a channel, or the name of a film or show and which title it is. Closes with how it's
 * shown from then on, once saved. */
@Component({
  selector: "app-edit-info-modal",
  templateUrl: "./edit-info-modal.component.html",
  styleUrl: "./edit-info-modal.component.css",
})
export class EditInfoModalComponent implements OnInit, OnDestroy {
  channel!: Channel;
  /** What was edited before. */
  before: Edit = {};
  name = "";
  image?: string;
  /** The picture that didn't load. */
  broken?: string;
  imdbId?: string;
  /** Chosen just now. */
  title?: Title;
  tab: Tab = "logo";
  query = "";
  /** What was searched in the other tab. */
  private otherQuery = "";
  guide?: GuideChoice;
  guides: ListedGuide[] = [];
  logos: Logo[] = [];
  titles: Title[] = [];
  state: "looking" | "done" | "failed" = "looking";
  saving = false;
  problem?: string;
  private request = 0;
  private timer?: ReturnType<typeof setTimeout>;

  constructor(
    public activeModal: NgbActiveModal,
    private confirm: ConfirmService,
  ) {}

  async ngOnInit() {
    this.name = this.channel.name ?? "";
    this.query = this.otherQuery = this.live ? describeChannel(this.name).title : splitYear(this.name).title;
    this.search();
    try {
      this.before = await invoke<Edit>("get_edit", { channel: this.channel });
    } catch (e) {
      console.error(e);
    }
    this.image ??= this.before.image ?? undefined;
    this.imdbId ??= this.before.imdb_id ?? undefined;
    this.guide ??= this.before.guide ?? undefined;
  }

  ngOnDestroy() {
    this.request++;
    clearTimeout(this.timer);
  }

  get live() {
    return this.channel.media_type === MediaType.livestream;
  }

  get kind() {
    return this.live ? "channel" : this.channel.media_type === MediaType.serie ? "series" : "movie";
  }

  /** Of the title that was chosen, written as playlists do. */
  get titleName(): string {
    return this.title ? this.title.title + (this.title.year ? ` (${this.title.year.slice(0, 4)})` : "") : "";
  }

  /** The playlist's own. */
  get realName(): string {
    return this.channel.real_name ?? this.channel.name ?? "";
  }

  get edited(): boolean {
    return !!(this.before.name || this.before.image || this.before.imdb_id || this.before.guide);
  }

  /** What the picture will be. */
  get shownImage(): string | undefined {
    return this.image ?? (this.channel.own_image ? undefined : this.channel.image || undefined);
  }

  /** The chosen one, when the search doesn't show it. */
  get chosenElsewhere(): GuideChoice | undefined {
    return this.guide && !this.guides.some((x) => this.isChosen(x)) ? this.guide : undefined;
  }

  show(tab: Tab) {
    if (tab === this.tab) return;
    this.tab = tab;
    [this.query, this.otherQuery] = [this.otherQuery, this.query];
    this.search();
  }

  searchSoon() {
    clearTimeout(this.timer);
    this.timer = setTimeout(() => this.search(), SEARCH_AFTER_MS);
  }

  async search() {
    clearTimeout(this.timer);
    const request = ++this.request;
    const query = this.query.trim();
    if (!query) {
      this.logos = [];
      this.titles = [];
      this.guides = [];
      this.state = "done";
      return;
    }
    this.state = "looking";
    try {
      if (this.live && this.tab === "guide") {
        const guides = await invoke<ListedGuide[]>("search_guide_channels", { query, sourceId: this.channel.source_id });
        if (request === this.request) this.guides = guides;
      } else if (this.live) {
        const logos = await invoke<Logo[]>("search_logos", { query });
        if (request === this.request) this.logos = logos;
      } else {
        const titles = await invoke<Title[]>("search_titles", { query, mediaType: this.channel.media_type });
        if (request === this.request) this.titles = titles;
      }
      if (request === this.request) this.state = "done";
    } catch (e) {
      console.error(e);
      if (request === this.request) this.state = "failed";
    }
  }

  /** Clicking it again takes it back. */
  chooseLogo(logo: Logo) {
    this.image = this.image === logo.image ? undefined : logo.image;
  }

  chooseTitle(title: Title) {
    const again = this.imdbId === title.imdb_id;
    this.title = again ? undefined : title;
    this.imdbId = again ? undefined : title.imdb_id;
    // The playlist's cover belongs to the wrong title.
    this.image = again ? undefined : (title.poster?.replace("/poster/small/", "/poster/medium/") ?? undefined);
  }

  isChosen(guide: GuideChoice): boolean {
    return guide.key === this.guide?.key && guide.id === this.guide.id;
  }

  /** Without one, the app finds it by the channel's name. */
  chooseGuide(guide?: ListedGuide) {
    this.guide = guide && { key: guide.key, id: guide.id, name: guide.name };
  }

  /** The address doesn't work. */
  leaveOut(logo: Logo) {
    this.logos = this.logos.filter((x) => x !== logo);
  }

  about(logo: Logo): string {
    return logo.country ?? "Your playlist";
  }

  async save(edit: Edit = { name: this.name, image: this.image, imdb_id: this.imdbId, guide: this.guide }) {
    if (this.saving) return;
    this.saving = true;
    this.problem = undefined;
    try {
      const channel = await invoke<Channel>("save_edit", { channel: this.channel, edit });
      const [old, chosen] = [this.before.guide, edit.guide];
      const result: EditResult = { channel, guide: this.live && (old?.key !== chosen?.key || old?.id !== chosen?.id) };
      this.activeModal.close(result);
    } catch (e) {
      this.problem = String(e).split("\n")[0];
      this.saving = false;
    }
  }

  /** Everything as the playlist has it. */
  async restore() {
    if (await this.confirm.ask(getRestoreQuestion(this.channel))) this.save({});
  }
}
