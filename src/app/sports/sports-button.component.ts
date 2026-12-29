import { Component, OnDestroy, OnInit } from "@angular/core";
import { formatClock, formatDay, SHORT_DAY } from "../guide/guide.service";
import { Match, SportsService } from "./sports.service";

const MAX_SHOWN = 3;
/** The first page has to be there before this is fetched. */
const LOAD_AFTER_MS = 1200;
/** Without the Championship and the like, unless there is nothing else. */
const BIGGEST = new Set([
  ...["eng.1", "uefa.champions", "uefa.europa", "eng.fa", "eng.league_cup"],
  ...["fifa.world", "uefa.euro", "uefa.nations", "fifa.worldq.uefa", "uefa.euroq"],
]);

/** On the home page: opens the Football Centre, and shows what is on first. */
@Component({
  selector: "app-sports-button",
  template: `
    <button (click)="sports.open()">
      <span class="ball"><app-icon name="football"></app-icon></span>
      <span class="words">
        <strong>Football Centre</strong>
        <small>{{ about }}</small>
      </span>
      @for (match of next; track match.id) {
        <span class="match" [title]="match.home.name + ' v ' + match.away.name">
          <app-badge [src]="match.home.badge" [name]="match.home.name"></app-badge>
          <span class="when" [class.live]="match.state === 'playing'">{{ getTime(match) }}<small>{{ getDay(match) }}</small></span>
          <app-badge [src]="match.away.badge" [name]="match.away.name"></app-badge>
        </span>
      }
      <app-icon class="go" name="right"></app-icon>
    </button>
  `,
  styleUrl: "./sports-button.component.css",
})
export class SportsButtonComponent implements OnInit, OnDestroy {
  private timer?: ReturnType<typeof setTimeout>;

  constructor(public sports: SportsService) {}

  ngOnInit() {
    this.sports.onHome = true;
    this.timer = setTimeout(() => this.sports.load(), LOAD_AFTER_MS);
  }

  ngOnDestroy() {
    this.sports.onHome = false;
    clearTimeout(this.timer);
  }

  /** What is played now, or else what comes next. */
  get next(): Match[] {
    const now = Date.now() / 1000;
    const coming = this.sports.visible.filter((x) => x.state === "playing" || (x.state === "before" && x.start > now - 600));
    const big = this.sports.onlyMine ? [] : coming.filter((x) => BIGGEST.has(x.competition));
    return (big.length > 0 ? big : coming).slice(0, MAX_SHOWN);
  }

  get about(): string {
    const live = this.sports.liveMatches.length;
    if (live > 0) return `${live} ${live === 1 ? "match" : "matches"} live now`;
    const today = this.sports.visible.filter((x) => x.state === "before" && formatDay(x.start) === "Today").length;
    if (today > 0) return `${today} ${today === 1 ? "match" : "matches"} today`;
    return "Football fixtures, channels and scores";
  }

  getTime(match: Match): string {
    if (match.state !== "playing") return formatClock(match.start);
    return this.sports.hideScores ? "Live" : `${match.home.score}-${match.away.score}`;
  }

  getDay(match: Match): string {
    if (match.state === "playing") return this.sports.hideScores ? "" : match.status;
    return formatDay(match.start, SHORT_DAY);
  }
}
