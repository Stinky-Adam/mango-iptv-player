import { Injectable, NgZone } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { ChannelActionsService } from "../channel-actions.service";
import { GuideService } from "../guide/guide.service";
import { ProgrammeModalComponent } from "../guide/programme-modal.component";
import { MemoryService } from "../memory.service";
import { Channel } from "../models/channel";
import { Programme } from "../models/library";
import { describeChannel } from "../names";
import { ErrorService } from "../error.service";
import { getPage } from "../utils";
import { EditSportsModalComponent } from "./edit-sports-modal.component";
import { MatchModalComponent } from "./match-modal.component";
import { TeamsModalComponent } from "./teams-modal.component";

/** These match src-tauri/src/sports/espn.rs */
export interface Team {
  id: string;
  name: string;
  short: string;
  badge: string | null;
  /** The last five matches, the newest first: W, D and L. */
  form: string;
  score: number | null;
  penalties: number | null;
  aggregate: number | null;
  winner: boolean;
}

export interface Moment {
  minute: string;
  kind: "goal" | "own-goal" | "penalty" | "missed-penalty" | "yellow" | "red" | "substitution";
  home: boolean;
  player: string;
  other: string | null;
}

export interface Match {
  id: string;
  competition: string;
  start: number;
  time_unknown: boolean;
  state: "before" | "playing" | "over" | "off";
  status: string;
  round: string | null;
  venue: string | null;
  city: string | null;
  home: Team;
  away: Team;
  moments: Moment[];
}

export interface Competition {
  id: string;
  name: string;
  /** Empty when it's of several. */
  country: string;
  /** Where it's listed. */
  area: string;
  logo: string;
  /** Cups have none. */
  table: boolean;
  shown: boolean;
}

export type FavoriteTeam = Pick<Team, "id" | "name" | "badge">;

/** Matches `Sports` in src-tauri/src/sports/mod.rs */
interface Sports {
  competitions: Competition[];
  matches: Match[];
  updated: number;
  outdated: boolean;
}

/** Matches `OnChannel` in src-tauri/src/sports/channels.rs */
export interface MatchChannel {
  channel: Channel;
  /** Not of a channel that is named after the match. */
  programme: Programme | null;
  kind: "home" | "club" | "event" | "abroad" | "commentary";
}

export const CHANNEL_KINDS: Record<MatchChannel["kind"], string> = {
  home: "",
  event: "Only for this match",
  club: "Club channel",
  abroad: "From abroad",
  commentary: "Commentary, without the match on screen",
};

const HIDE_KEY = "sports-hide-scores";
const MINE_KEY = "sports-only-mine";
/** The app itself decides what is worth fetching again. */
const CHECK_MS = 30_000;
const FETCH_AFTER = 3 * 60 * 60;
const LONGEST_MATCH = 4 * 60 * 60;
/** A click on a channel plays it from this long before the match. */
const SOON = 60 * 60;

/** Football matches, and the channels that show them. */
@Injectable({ providedIn: "root" })
export class SportsService {
  /** The page is open. */
  shown = false;
  /** The button on the home page is there. */
  onHome = false;
  /** Of the competitions that are shown. */
  matches: Match[] = [];
  /** Also those that aren't shown. */
  competitions: Competition[] = [];
  loading = false;
  /** Nothing could be fetched, now or before. */
  failed = false;
  /** Some of it is old, as it couldn't be fetched again. */
  outdated = false;
  hideScores = localStorage.getItem(HIDE_KEY) === "true";
  private wantsMine = localStorage.getItem(MINE_KEY) === "true";
  private homeScroll = 0;
  /** What `visible` and `teams` were made of. */
  private made?: { matches: Match[]; key: string; visible: Match[] };
  private read?: { saved: string | null; teams: FavoriteTeam[] };
  /** One after the other, so the last choice is the one that's kept. */
  private saving = Promise.resolve();
  private updated = 0;
  private channels: Record<string, MatchChannel[]> = {};
  /** Until when the guide knows what is on. */
  private until = 0;
  private channelsLoaded = false;

  constructor(
    private guide: GuideService,
    private memory: MemoryService,
    private actions: ChannelActionsService,
    private error: ErrorService,
    zone: NgZone,
  ) {
    // After a refresh every channel has a new number.
    this.memory.Refresh.subscribe(() => this.loadChannels());
    this.guide.updated.subscribe(() => this.loadChannels());
    zone.runOutsideAngular(() => setInterval(() => this.isDue() && zone.run(() => this.load()), CHECK_MS));
  }

  open() {
    this.homeScroll = getPage().scrollTop;
    this.shown = true;
    getPage().scrollTo({ top: 0 });
  }

  /** Back to where the home page was. */
  close() {
    this.shown = false;
    setTimeout(() => getPage().scrollTo({ top: this.homeScroll }));
  }

  /** In the chosen competitions, and only of your own teams when that's on. It stays the same list until something changes. */
  get visible(): Match[] {
    const { matches, onlyMine } = this;
    const key = `${this.choices}|${onlyMine && this.memory.Settings.sports_teams}`;
    if (this.made?.matches !== matches || this.made.key !== key) {
      const shown = new Set(this.shownCompetitions.map((x) => x.id));
      const isVisible = (x: Match) => shown.has(x.competition) && (!onlyMine || this.isMine(x.home.id) || this.isMine(x.away.id));
      this.made = { matches, key, visible: matches.filter(isVisible) };
    }
    return this.made.visible;
  }

  get shownCompetitions(): Competition[] {
    return this.competitions.filter((x) => x.shown);
  }

  private get choices(): string {
    return this.memory.Settings.sports_hidden ?? "";
  }

  setCompetition(competition: Competition, shown: boolean) {
    competition.shown = shown;
    this.memory.Settings.sports_hidden = this.competitions.map((x) => (x.shown ? "+" : "") + x.id).join(",");
    this.save();
    // What isn't shown wasn't fetched.
    if (shown) this.load();
  }

  /** Your own. */
  get teams(): FavoriteTeam[] {
    const saved = this.memory.Settings.sports_teams;
    if (this.read?.saved !== saved) this.read = { saved, teams: saved ? JSON.parse(saved) : [] };
    return this.read!.teams;
  }

  isMine(id: string): boolean {
    return this.teams.some((x) => x.id === id);
  }

  toggleTeam({ id, name, badge }: FavoriteTeam) {
    const others = this.teams.filter((x) => x.id !== id);
    const teams = others.length < this.teams.length ? others : [...others, { id, name, badge }];
    this.memory.Settings.sports_teams = teams.length > 0 ? JSON.stringify(teams) : null;
    this.save();
  }

  get onlyMine(): boolean {
    return this.wantsMine && this.teams.length > 0;
  }

  toggleMine() {
    this.wantsMine = !this.onlyMine;
    localStorage.setItem(MINE_KEY, String(this.wantsMine));
  }

  /** Choosing the first ones also shows only their matches. Resolves when the pop-up has closed. */
  async chooseTeams() {
    const first = this.teams.length === 0;
    await this.openEditor(TeamsModalComponent, "TeamsModal");
    if (first && this.teams.length > 0 && !this.onlyMine) this.toggleMine();
  }

  /** Resolves when the pop-up has closed. */
  async chooseLeagues() {
    await this.openEditor(EditSportsModalComponent, "EditSportsModal");
  }

  private async openEditor(component: unknown, name: string) {
    const modal = this.actions.openModal(component, name, { backdrop: true, size: "lg", scrollable: true });
    await modal.result.catch(() => undefined);
  }

  private save() {
    const settings = { ...this.memory.Settings };
    this.saving = this.saving
      .then(() => invoke<void>("update_settings", { settings }))
      .catch((e) => this.error.handleError(e));
  }

  get liveMatches(): Match[] {
    return this.visible.filter((x) => x.state === "playing");
  }

  /** Whether something may have changed that is on the screen. */
  private isDue(): boolean {
    if ((!this.shown && !this.onHome) || this.loading || document.hidden) return false;
    const now = Date.now() / 1000;
    const isOn = (x: Match) => x.start < now + 300 && now < x.start + LONGEST_MATCH && (x.state === "before" || x.state === "playing");
    return this.failed || this.outdated || now - this.updated > FETCH_AFTER || this.visible.some(isOn);
  }

  /** `again` fetches everything, also when it's recent. */
  async load(again = false) {
    if (this.loading) return;
    this.loading = true;
    const { choices } = this;
    try {
      const { competitions, matches, updated, outdated } = await invoke<Sports>("get_sports", { again, choices });
      if (choices === this.choices) {
        const known = this.matches.length;
        Object.assign(this, { competitions, matches, updated, outdated, failed: false });
        if (again || !this.channelsLoaded || known !== matches.length) await this.loadChannels(true);
      }
    } catch (e) {
      console.error(e);
      this.failed = this.competitions.length === 0;
      this.outdated = !this.failed;
    }
    this.loading = false;
    // Another league was turned on in the meantime.
    if (choices !== this.choices) await this.load();
  }

  private async loadChannels(first = false) {
    if (!first && !this.channelsLoaded) return;
    try {
      const { until, channels } = await invoke<{ until: number | null; channels: Record<string, MatchChannel[]> }>("get_match_channels", {
        choices: this.choices,
      });
      this.channels = channels;
      this.until = until ?? 0;
      this.channelsLoaded = true;
    } catch (e) {
      // The fixtures are there without.
      console.error(e);
    }
  }

  getChannels(match: Match): MatchChannel[] {
    return match.state === "off" ? [] : (this.channels[match.id] ?? []);
  }

  /** Why there are no channels. */
  explainNoChannels(match: Match): string {
    if (match.state === "off") return "Not being played";
    if (!this.until) return "Your playlist has no TV guide";
    return match.start + 90 * 60 > this.until ? "Channels not in your guide yet" : "No channel found in your guide";
  }

  getCompetition(id: string): Competition | undefined {
    return this.competitions.find((x) => x.id === id);
  }

  find(id: string): Match | undefined {
    return this.matches.find((x) => x.id === id);
  }

  toggleScores() {
    this.hideScores = !this.hideScores;
    localStorage.setItem(HIDE_KEY, String(this.hideScores));
  }

  /** Plays the channel around the match. Before that, it shows what can be done with the programme. */
  choose(match: Match, { channel, programme }: MatchChannel) {
    if (!programme || match.start - Date.now() / 1000 < SOON) {
      this.actions.play(channel);
      return;
    }
    const modal = this.actions.openModal(ProgrammeModalComponent, "ProgrammeModal", { backdrop: true, size: "md", scrollable: true });
    Object.assign(modal.componentInstance, { programme, channel });
  }

  show(match: Match) {
    const modal = this.actions.openModal(MatchModalComponent, "MatchModal", { backdrop: true, size: "lg", scrollable: true });
    modal.componentInstance.match = match;
  }
}

/** What the channel is called on a button. Those of one match have all of it in their name, and those of a club often start with the league. */
export function getChannelName({ channel, kind }: MatchChannel): string {
  const name = channel.name ?? "";
  if (kind === "event") {
    // Such as "(Event 061) | Brest vs Marseille" and "UK: Event 02: Porto 20:00 Manchester City", where the country says nothing.
    const parts = name.split(/:\s|\s\|\s/);
    return describeChannel((parts.find((x) => x.length > 3) ?? name).replace(/^\((.+)\)$/, "$1")).title;
  }
  return describeChannel(kind === "club" ? name.split("|").pop()!.trim() : name).title;
}
