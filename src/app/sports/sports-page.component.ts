import { Component, OnDestroy, OnInit } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { formatDate, formatDay } from "../guide/guide.service";
import { getPage } from "../utils";
import { Competition, Match, SportsService, Team } from "./sports.service";

/** These match src-tauri/src/sports/espn.rs */
interface Row {
  place: number;
  team: Team;
  played: number;
  won: number;
  drawn: number;
  lost: number;
  scored: number;
  conceded: number;
  points: number;
  note: string | null;
  color: string | null;
}

interface Table {
  name: string;
  rows: Row[];
}

interface Leader {
  kind: "goals" | "assists";
  name: string;
  team: string;
  badge: string | null;
  count: number;
  matches: number | null;
}

interface Group {
  competition: Competition;
  matches: Match[];
}

interface Day {
  name: string;
  /** Only with Today and the like. */
  date: string;
  groups: Group[];
}

type Tab = "matches" | "results" | "tables";

const TABLE_KEY = "sports-table";
const TABS: { id: Tab; name: string }[] = [
  { id: "matches", name: "Matches" },
  { id: "results", name: "Results" },
  { id: "tables", name: "Tables" },
];

/** Days with matches. All of them at once make the page slow on small PCs, so the later ones come while scrolling. */
const DAYS_AT_FIRST = 7;
const MORE_DAYS = 4;

/** Football: what is on, on which channel, and how it went. */
@Component({
  selector: "app-sports-page",
  templateUrl: "./sports-page.component.html",
  styleUrl: "./sports-page.component.css",
})
export class SportsPageComponent implements OnInit, OnDestroy {
  readonly tabs = TABS;
  tab: Tab = "matches";
  /** Whose table to show. */
  chosen = localStorage.getItem(TABLE_KEY) ?? "";
  tables: Table[] = [];
  leaders: Leader[] = [];
  /** Of which competition the table is. */
  tableOf = "";
  tableLoading = false;
  tableFailed = false;
  /** What the days were made of, as that takes some work. */
  private made?: { matches: Match[]; key: string; days: Day[] };
  /** How many days are on the page. */
  daysShown = DAYS_AT_FIRST;

  constructor(public sports: SportsService) {}

  ngOnInit() {
    this.sports.load();
  }

  ngOnDestroy() {
    this.tableOf = "";
  }

  get withTable(): Competition[] {
    return this.sports.shownCompetitions.filter((x) => x.table);
  }

  /** The chosen one may be turned off. */
  get current(): string {
    const { withTable } = this;
    return (withTable.find((x) => x.id === this.chosen) ?? withTable[0])?.id ?? "";
  }

  get days(): Day[] {
    const matches = this.sports.visible;
    const key = `${this.tab}|${new Date().toDateString()}`;
    if (this.made?.matches !== matches || this.made.key !== key) this.made = { matches, key, days: this.makeDays() };
    return this.made.days;
  }

  showMore() {
    this.daysShown += MORE_DAYS;
  }

  choose(competition: string) {
    this.chosen = competition;
    localStorage.setItem(TABLE_KEY, competition);
    this.goUp();
  }

  async chooseLeagues() {
    await this.sports.chooseLeagues();
    if (this.tab === "tables") this.loadTable();
  }

  toggleMine() {
    this.sports.toggleMine();
    this.goToStart();
  }

  /** Only goes back to the top when other matches are shown now. */
  async chooseTeams() {
    const getFilter = () => this.sports.onlyMine && this.sports.teams.map((x) => x.id).join();
    const before = getFilter();
    await this.sports.chooseTeams();
    if (getFilter() !== before) this.goToStart();
  }

  private goToStart() {
    this.daysShown = DAYS_AT_FIRST;
    getPage().scrollTo({ top: 0 });
  }

  get nothing(): string {
    if (this.sports.shownCompetitions.length === 0) return 'Every league is turned off. Choose some with "Leagues".';
    const who = this.sports.onlyMine ? "None of your favourite teams" : "Nobody";
    return this.tab === "results" ? `${who} played in the last two weeks.` : `${who} plays in the coming weeks.`;
  }

  open(tab: Tab) {
    this.tab = tab;
    this.goUp();
  }

  private goUp() {
    this.daysShown = DAYS_AT_FIRST;
    getPage().scrollTo({ top: 0 });
    if (this.tab === "tables") this.loadTable();
  }

  async refresh() {
    await this.sports.load(true);
    if (this.tab === "tables") await this.loadTable(true);
  }

  async loadTable(again = false) {
    const competition = this.current;
    if (!competition || (this.tableOf === competition && !again && !this.tableFailed)) return;
    this.tableOf = competition;
    this.tableFailed = false;
    this.tableLoading = true;
    if (!again) this.tables = this.leaders = [];
    const [tables, leaders] = await Promise.all([
      invoke<Table[]>("get_sports_tables", { competition }).catch(() => undefined),
      invoke<Leader[]>("get_sports_leaders", { competition }).catch(() => []),
    ]);
    if (this.tableOf !== competition) return;
    this.tables = tables ?? [];
    this.leaders = leaders;
    this.tableFailed = !tables;
    this.tableLoading = false;
  }

  getLeaders(kind: Leader["kind"]): Leader[] {
    return this.leaders.filter((x) => x.kind === kind);
  }

  /** What the colours in a table mean. */
  getNotes({ rows }: Table): { note: string; color: string }[] {
    const notes = new Map(rows.filter((x) => x.note && x.color).map((x) => [x.note!, x.color!]));
    return [...notes].map(([note, color]) => ({ note, color }));
  }

  /** Those of today stay between the matches when they're over. */
  private getMatches(over: boolean): Match[] {
    const today = new Date().setHours(0, 0, 0, 0) / 1000;
    return this.sports.visible.filter((x) => (over ? x.state === "over" : x.state !== "playing" && x.start >= today));
  }

  private makeDays(): Day[] {
    const over = this.tab === "results";
    const matches = this.getMatches(over);
    const byDay = new Map<string, Match[]>();
    for (const match of over ? [...matches].reverse() : matches) {
      const day = new Date(match.start * 1000).toDateString();
      byDay.set(day, [...(byDay.get(day) ?? []), match]);
    }
    return [...byDay.values()].map((found) => {
      const name = formatDay(found[0].start);
      const date = /^(To|Yes)/.test(name) ? formatDate(found[0].start) : "";
      // The other way round, the times of a day would be too.
      return { name, date, groups: this.makeGroups(found.sort((a, b) => a.start - b.start)) };
    });
  }

  /** In the order of the competitions. */
  private makeGroups(matches: Match[]): Group[] {
    const groups = this.sports.competitions.map((competition) => ({
      competition,
      matches: matches.filter((x) => x.competition === competition.id),
    }));
    return groups.filter((x) => x.matches.length > 0);
  }
}
