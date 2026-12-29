import { Component, EventEmitter, Input, Output } from "@angular/core";
import { formatClock, formatLength, GuideService } from "../guide/guide.service";
import { ScheduleService } from "../guide/schedule.service";
import { smallImage } from "../names";
import { CHANNEL_KINDS, getChannelName, Match, MatchChannel, Moment, SportsService, Team } from "./sports.service";

/** More of them would leave no room for their names. */
const MAX_CHANNELS = 2;
const MAX_MOMENTS = 5;
const DAY = 24 * 60 * 60;

/** One match, with the channels that show it. */
@Component({
  selector: "app-match-card",
  templateUrl: "./match-card.component.html",
  styleUrl: "./match-card.component.css",
})
export class MatchCardComponent {
  @Input({ required: true }) match!: Match;
  @Output() open = new EventEmitter<void>();
  readonly formatClock = formatClock;
  readonly smallImage = smallImage;

  constructor(
    public sports: SportsService,
    public schedule: ScheduleService,
    private guide: GuideService,
  ) {}

  get hasScore(): boolean {
    return this.match.state === "playing" || this.match.state === "over";
  }

  /** Such as "Kick off in 2 hr 5 min". */
  get countdown(): string {
    const left = this.match.start - this.guide.time;
    if (left <= 0) return "Starting";
    return left < DAY && !this.match.time_unknown ? `Kick off in ${formatLength(left)}` : "";
  }

  get channels(): MatchChannel[] {
    return this.sports.getChannels(this.match).slice(0, MAX_CHANNELS);
  }

  /** How many there are besides those. */
  get more(): number {
    return this.sports.getChannels(this.match).length - MAX_CHANNELS;
  }

  get isRecording(): boolean {
    return this.sports.getChannels(this.match).some((x) => x.programme && this.schedule.find(x.channel, x.programme));
  }

  /** Its logo already says "Sky Sports". */
  getName(on: MatchChannel): string {
    const name = getChannelName(on);
    return on.channel.image ? name.replace(/^Sky Sports (?=[A-Z])/, "") : name;
  }

  getHint(on: MatchChannel): string {
    return [on.channel.name, CHANNEL_KINDS[on.kind]].filter(Boolean).join(" · ");
  }

  getMoments(home: boolean): string[] {
    return describeMoments(this.match.moments.filter((x) => x.home === home)).slice(0, MAX_MOMENTS);
  }

  isBehind(team: Team, other: Team): boolean {
    return this.match.state === "over" && other.winner && !team.winner;
  }
}

/** Such as "Haaland 12', 45' (pen)". Everybody once. */
export function describeMoments(moments: Moment[]): string[] {
  const found = new Map<string, string[]>();
  for (const { player, kind, minute } of moments) {
    const extra = { "own-goal": " (own goal)", penalty: " (pen)", "missed-penalty": " (missed pen)", red: " (red card)" }[kind as string];
    found.set(player, [...(found.get(player) ?? []), `${minute}${extra ?? ""}`]);
  }
  return [...found].map(([player, minutes]) => `${player} ${minutes.join(", ")}`);
}
