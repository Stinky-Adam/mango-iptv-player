import { Component, EventEmitter, Input, OnDestroy, OnInit, Output } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { debounceTime, Subscription } from "rxjs";
import { ChannelActionsService } from "../channel-actions.service";
import { ErrorService } from "../error.service";
import { formatClock, formatDay } from "../guide/guide.service";
import { ScheduleService } from "../guide/schedule.service";
import { IconName } from "../icon/icon.component";
import { MemoryService } from "../memory.service";
import { Channel } from "../models/channel";
import { EPGNotify } from "../models/epgNotify";
import { Login } from "../models/source";
import { RefreshService } from "../refresh/refresh.service";
import { SavedService } from "../saved/saved.service";
import { CARRY_ON, formatAge, getQuestions } from "./greeting";

/** Matches `News` in src-tauri/src/home.rs */
interface News {
  refreshed: number | null;
  playlists: number;
  reminder: EPGNotify | null;
  added_today: number;
  added_this_week: number;
}

interface Fact {
  id: string;
  icon: IconName;
  text: string;
  /** Something is wrong, or needs doing. */
  urgent?: boolean;
  hint?: string;
  go?: () => void;
}

/** Something that wasn't finished. */
export interface Suggestion {
  title: string;
  /** Opens its page. */
  open: () => void;
}

/** Apart from how old the playlist is, which is always there. */
const MAX_FACTS = 3;
const HOUR = 60 * 60;
const DAY = 24 * HOUR;
/** What is further away isn't news yet. */
const SOON = 2 * DAY;
/** When the end of a subscription is worth telling. */
const ENDS_SOON = 14 * DAY;
const OLD_PLAYLIST = 7 * DAY;
const RELOAD_AFTER_MS = 400;

/** Counts the visits to the home page, also after a restart, so every one has another line. */
const VISITS_KEY = "greeting-visits";
/** By playlist. The provider is only asked once each time the app opens. */
const expiries = new Map<number, number | null>();

/** Below the greeting on the home page: a question, and what is going on. */
@Component({
  selector: "app-greeting",
  templateUrl: "./greeting.component.html",
  styleUrl: "./greeting.component.css",
})
export class GreetingComponent implements OnInit, OnDestroy {
  @Input() suggestion?: Suggestion;
  @Output() askName = new EventEmitter<void>();
  private news?: News;
  private readonly questions = getQuestions();
  private readonly visit = Number(localStorage.getItem(VISITS_KEY)) || 0;
  private subscription?: Subscription;

  constructor(
    private memory: MemoryService,
    private schedule: ScheduleService,
    private saved: SavedService,
    private refresher: RefreshService,
    private actions: ChannelActionsService,
    private error: ErrorService,
  ) {}

  ngOnInit() {
    localStorage.setItem(VISITS_KEY, String(this.visit + 1));
    this.load();
    this.subscription = this.memory.Refresh.pipe(debounceTime(RELOAD_AFTER_MS)).subscribe(() => this.load());
  }

  ngOnDestroy() {
    this.subscription?.unsubscribe();
  }

  /** Every other visit it's about what you were watching. */
  get suggests(): boolean {
    return !!this.suggestion && this.visit % 2 === 0;
  }

  get carryOn(): [string, string] {
    return CARRY_ON[(this.visit / 2) % CARRY_ON.length];
  }

  get question(): string {
    return this.questions[this.visit % this.questions.length];
  }

  /** The most important first. */
  get facts(): Fact[] {
    const now = Date.now() / 1000;
    const found = [
      this.memory.Settings.first_name === null ? this.getNameFact() : undefined,
      this.getRecordingFact(now),
      this.getDownloadFact(),
      ...this.getExpiryFacts(now),
      this.getPlannedFact(now),
      this.getReminderFact(now),
      this.getAddedFact(),
    ].flatMap((x) => x ?? []);
    return [...found.slice(0, MAX_FACTS), ...this.getAgeFact(now)];
  }

  private async load() {
    try {
      this.news = await invoke<News>("get_home_news");
    } catch (e) {
      // The page works without.
      console.error(e);
    }
    for (const id of this.memory.XtreamSourceIds) {
      if (expiries.has(id)) continue;
      expiries.set(id, null);
      invoke<Login>("get_subscription", { sourceId: id })
        .then(({ expires }) => expiries.set(id, expires))
        // Such as when the VPN isn't connected yet. The next visit tries again.
        .catch(() => expiries.delete(id));
    }
  }

  private getNameFact(): Fact {
    return { id: "name", icon: "user", text: "What should I call you?", go: () => this.askName.emit() };
  }

  private getRecordingFact(now: number): Fact | undefined {
    const go = () => this.saved.open("recordings");
    const failed = this.schedule.items.find((x) => x.problem);
    if (failed) return { id: "failed", icon: "info", text: `"${failed.title}" wasn't recorded`, urgent: true, hint: "Open Recordings", go };
    const planned = this.schedule.items.find((x) => x.path && x.stop > now);
    const text = planned ? `Recording "${planned.title}" until ${formatClock(planned.stop)}` : this.getOwnRecording();
    return text ? { id: "recording", icon: "record", text, hint: "Open Recordings", go } : undefined;
  }

  private getOwnRecording(): string | undefined {
    const file = this.saved.files.find((x) => x.recording_now);
    return file && `Recording "${this.saved.getTitle(file)}"`;
  }

  private getDownloadFact(): Fact | undefined {
    const [first, ...others] = this.saved.unfinished;
    if (!first) return undefined;
    const percent = Math.floor(this.saved.getPercent(first) ?? 0);
    const text = `Downloading ${others.length > 0 ? `${others.length + 1} things` : `"${first.show ?? first.title}"`}, ${percent}%`;
    return { id: "download", icon: "download", text, hint: "Open Downloads", go: () => this.saved.open("downloads") };
  }

  private getExpiryFacts(now: number): Fact[] {
    const several = this.memory.XtreamSourceIds.size > 1;
    return [...this.memory.XtreamSourceIds].flatMap((id) => {
      const expires = expiries.get(id);
      if (!expires || expires - now > ENDS_SOON) return [];
      const what = several ? `"${this.memory.Sources.get(id)?.name}"` : "Your subscription";
      const days = Math.floor((expires - now) / DAY);
      const when = days === 0 ? "in less than a day" : days === 1 ? "tomorrow" : `in ${days} days`;
      return [{ id: `expiry-${id}`, icon: "info", text: `${what} ${expires < now ? "has ended" : `ends ${when}`}`, urgent: true }];
    });
  }

  private getPlannedFact(now: number): Fact | undefined {
    const next = this.schedule.items
      .filter((x) => !x.problem && !x.path && x.start > now && x.start < now + SOON)
      .sort((a, b) => a.start - b.start)[0];
    if (!next) return undefined;
    const text = `"${next.title}" will be recorded ${formatMoment(next.start)}`;
    return { id: "planned", icon: "record", text, hint: "Open Recordings", go: () => this.saved.open("recordings") };
  }

  private getReminderFact(now: number): Fact | undefined {
    const reminder = this.news?.reminder;
    if (!reminder || reminder.start_timestamp < now || reminder.start_timestamp > now + SOON) return undefined;
    const { title, start_timestamp, channel_name } = reminder;
    return { id: "reminder", icon: "bell", text: `"${title}" starts ${formatMoment(start_timestamp)} on ${channel_name}` };
  }

  private getAddedFact(): Fact | undefined {
    const today = this.news?.added_today;
    const count = today || this.news?.added_this_week;
    if (!count) return undefined;
    const text = `${count.toLocaleString("en-GB")} new ${count === 1 ? "movie" : "movies"} ${today ? "since yesterday" : "this week"}`;
    return { id: "added", icon: "film", text, hint: "See what's new", go: () => this.showAdded(today ? 1 : 7) };
  }

  private async showAdded(days: number) {
    try {
      await this.actions.showNew(await invoke<Channel[]>("get_added_movies", { days }));
    } catch (e) {
      this.error.handleError(e);
    }
  }

  private getAgeFact(now: number): Fact[] {
    if (!this.news?.refreshed) return [];
    const age = now - this.news.refreshed;
    const text = `${this.news.playlists > 1 ? "Playlists" : "Playlist"} refreshed ${formatAge(age)}`;
    return [{ id: "age", icon: "refresh", text, urgent: age > OLD_PLAYLIST, hint: "Refresh now", go: () => this.refresher.ask() }];
  }
}

/** Such as "today at 20:00". */
function formatMoment(seconds: number): string {
  const day = formatDay(seconds);
  return `${/^To/.test(day) ? day.toLowerCase() : `on ${day}`} at ${formatClock(seconds)}`;
}
