import { Component, EventEmitter, Input, OnDestroy, OnInit, Output } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { Subscription } from "rxjs";
import { ChannelActionsService } from "../channel-actions.service";
import { ErrorService } from "../error.service";
import { Channel } from "../models/channel";
import { Programme, Schedule } from "../models/library";
import { ChannelName, describeChannel, getInitials } from "../names";
import { CatchUpService } from "./catch-up.service";
import { formatClock, formatDay, GuideService, SHORT_DAY } from "./guide.service";
import { ReminderService } from "./reminder.service";
import { ScheduleService } from "./schedule.service";

interface Day {
  name: string;
  /** When the name doesn't say it. */
  date: string;
  programmes: Programme[];
}

/** Slides in on the right with what a channel shows now and later. */
@Component({
  selector: "app-guide-panel",
  templateUrl: "./guide-panel.component.html",
  styleUrl: "./guide-panel.component.css",
})
export class GuidePanelComponent implements OnInit, OnDestroy {
  channel!: Channel;
  name!: ChannelName;
  initials = "";
  image?: string;
  loading = true;
  days: Day[] = [];
  opened?: Programme;
  formatClock = formatClock;
  /** The channel is already playing next to it. */
  @Input() besideVideo = false;
  @Output() close = new EventEmitter<void>();
  private programmes: Programme[] = [];
  private subscription?: Subscription;

  constructor(
    public actions: ChannelActionsService,
    public guide: GuideService,
    public reminders: ReminderService,
    public schedule: ScheduleService,
    public catchUp: CatchUpService,
    private error: ErrorService,
  ) {}

  @Input({ required: true, alias: "channel" }) set setChannel(channel: Channel) {
    this.channel = channel;
    this.name = describeChannel(channel.name);
    this.initials = getInitials(this.name.title);
    this.image = channel.image || undefined;
    this.opened = undefined;
    this.load();
  }

  ngOnInit() {
    this.reminders.load();
    this.subscription = this.guide.updated.subscribe(() => this.load());
    this.subscription.add(
      this.actions.starred.subscribe(({ id, favorite }) => {
        if (id === this.channel.id) this.channel.favorite = favorite;
      }),
    );
    this.subscription.add(this.actions.edited.subscribe((channel) => channel.id === this.channel.id && (this.setChannel = channel)));
  }

  ngOnDestroy() {
    this.subscription?.unsubscribe();
  }

  /** What was on earlier, instead of what comes next. */
  get showsPast(): boolean {
    return this.catchUp.shown === this.channel.id && !!this.catchUp.find(this.channel);
  }

  togglePast() {
    this.opened = undefined;
    if (this.showsPast) this.catchUp.shown = undefined;
    else this.catchUp.show(this.channel);
  }

  toggleOpened(programme: Programme) {
    this.opened = this.opened === programme ? undefined : programme;
  }

  get now(): Programme | undefined {
    const time = this.guide.time;
    return this.programmes.find((x) => x.start <= time && x.stop > time);
  }

  private async load() {
    const channel = this.channel;
    this.loading = true;
    this.programmes = [];
    this.days = [];
    try {
      const schedule = await invoke<Schedule>("get_schedule", { channel });
      if (channel !== this.channel) return;
      this.programmes = schedule.programmes;
      this.days = this.splitDays();
    } catch (e) {
      this.error.handleError(e, "Failed to get the TV guide");
    }
    this.loading = false;
  }

  private splitDays() {
    const days: Day[] = [];
    for (const programme of this.programmes) {
      if (programme.start <= Date.now() / 1000) continue;
      const name = formatDay(programme.start);
      if (days[days.length - 1]?.name !== name) {
        days.push({ name, date: name === "Tomorrow" ? SHORT_DAY.format(programme.start * 1000) : "", programmes: [] });
      }
      days[days.length - 1].programmes.push(programme);
    }
    return days;
  }
}
