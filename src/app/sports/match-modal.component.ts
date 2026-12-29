import { Component, Input, OnDestroy, OnInit } from "@angular/core";
import { NgbActiveModal } from "@ng-bootstrap/ng-bootstrap";
import { invoke } from "@tauri-apps/api/core";
import { ChannelActionsService } from "../channel-actions.service";
import { CatchUpService } from "../guide/catch-up.service";
import { formatClock, formatDay, GuideService, SHORT_DAY } from "../guide/guide.service";
import { ReminderService } from "../guide/reminder.service";
import { ScheduleService } from "../guide/schedule.service";
import { smallImage } from "../names";
import { CHANNEL_KINDS, getChannelName, Match, MatchChannel, Moment, SportsService } from "./sports.service";

/** These match src-tauri/src/sports/espn.rs */
interface Player {
  name: string;
  number: string | null;
  position: string;
  starts: boolean;
  came_on: boolean;
  went_off: boolean;
}

interface Recent {
  result: string;
  own: number;
  other: number;
  opponent: string;
  badge: string | null;
  at_home: boolean;
  start: number | null;
  competition: string | null;
}

interface Side {
  formation: string | null;
  players: Player[];
  form: Recent[];
  scorer: [string, number] | null;
}

interface Details {
  referee: string | null;
  attendance: number | null;
  moments: Moment[];
  stats: { name: string; home: number; away: number; percent: boolean }[];
  home: Side;
  away: Side;
  earlier: { start: number | null; home: string; away: string; home_score: number; away_score: number }[];
}

type Part = "overview" | "stats" | "lineups";

const RELOAD_MS = 45_000;
const SHORT_DATE = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short", year: "numeric" });
const KINDS: Record<Moment["kind"], string> = {
  goal: "Goal",
  "own-goal": "Own goal",
  penalty: "Goal from a penalty",
  "missed-penalty": "Missed penalty",
  yellow: "Yellow card",
  red: "Red card",
  substitution: "Substitution",
};

/** Everything about one match. */
@Component({
  selector: "app-match-modal",
  templateUrl: "./match-modal.component.html",
  styleUrl: "./match-modal.component.css",
})
export class MatchModalComponent implements OnInit, OnDestroy {
  /** The newest one is looked up, as the score may change. */
  @Input({ required: true }) set match(match: Match) {
    this.first = match;
  }
  details?: Details;
  failed = false;
  part: Part = "overview";
  /** Only for this match, when scores are hidden. */
  reveals = false;
  readonly formatClock = formatClock;
  readonly formatDay = formatDay;
  readonly getName = getChannelName;
  readonly smallImage = smallImage;
  readonly kinds = KINDS;
  readonly channelKinds = CHANNEL_KINDS;
  private first!: Match;
  private timer?: ReturnType<typeof setInterval>;

  constructor(
    public activeModal: NgbActiveModal,
    public sports: SportsService,
    public reminders: ReminderService,
    public schedule: ScheduleService,
    public catchUp: CatchUpService,
    public guide: GuideService,
    private actions: ChannelActionsService,
  ) {}

  ngOnInit() {
    this.reminders.load();
    this.load();
    this.timer = setInterval(() => (this.match.state === "playing" || this.failed) && this.load(), RELOAD_MS);
  }

  ngOnDestroy() {
    clearInterval(this.timer);
  }

  get match(): Match {
    return this.sports.find(this.first.id) ?? this.first;
  }

  get hasStarted(): boolean {
    return this.match.state === "playing" || this.match.state === "over";
  }

  get hides(): boolean {
    return this.sports.hideScores && !this.reveals && this.hasStarted;
  }

  get place(): string {
    const { venue, city } = this.match;
    return [venue, city && !venue?.includes(city) ? city : undefined].filter(Boolean).join(", ");
  }

  /** Afterwards only those with catch-up. */
  get channels(): MatchChannel[] {
    const channels = this.sports.getChannels(this.match);
    if (this.match.state !== "over") return channels;
    return channels.filter((x) => x.programme && this.catchUp.canPlay(x.channel, x.programme));
  }

  get parts(): { id: Part; name: string }[] {
    const parts: { id: Part; name: string }[] = [{ id: "overview", name: "Overview" }];
    if (this.details?.stats.length && !this.hides) parts.push({ id: "stats", name: "Statistics" });
    if (this.details?.home.players.length) parts.push({ id: "lineups", name: "Line-ups" });
    return parts;
  }

  private async load() {
    try {
      const { competition, id } = this.match;
      this.details = await invoke<Details>("get_match_details", { competition, id });
      this.failed = false;
    } catch (e) {
      console.error(e);
      this.failed = !this.details;
    }
  }

  /** How much of a bar belongs to a team. */
  getShare(own: number, other: number): number {
    return own + other > 0 ? (own / (own + other)) * 100 : 50;
  }

  getPlayers(side: Side, starts: boolean): Player[] {
    return side.players.filter((x) => x.starts === starts);
  }

  formatShort(start: number | null, format = SHORT_DAY): string {
    return start ? format.format(start * 1000) : "";
  }

  formatDate(start: number | null): string {
    return this.formatShort(start, SHORT_DATE);
  }

  describeChannel(on: MatchChannel): string {
    const { programme, kind } = on;
    const times = programme ? `${formatClock(programme.start)} to ${formatClock(programme.stop)}` : "";
    return [times, CHANNEL_KINDS[kind]].filter(Boolean).join(" · ");
  }

  watch(on: MatchChannel) {
    this.activeModal.close("watch");
    this.actions.play(on.channel);
  }

  playFromStart(on: MatchChannel) {
    this.activeModal.close("play");
    this.catchUp.play(on.channel, on.programme!);
  }
}
