import { Component, Input, OnInit } from "@angular/core";
import { NgbActiveModal } from "@ng-bootstrap/ng-bootstrap";
import { ChannelActionsService } from "../channel-actions.service";
import { Channel } from "../models/channel";
import { Programme } from "../models/library";
import { describeChannel, getInitials } from "../names";
import { CatchUpService } from "./catch-up.service";
import { formatClock, formatDay, formatLength, GuideService } from "./guide.service";
import { ReminderService } from "./reminder.service";
import { ScheduleService } from "./schedule.service";

/** Everything the guide knows about one programme. */
@Component({
  selector: "app-programme-modal",
  templateUrl: "./programme-modal.component.html",
  styleUrl: "./programme-modal.component.css",
})
export class ProgrammeModalComponent implements OnInit {
  @Input({ required: true }) programme!: Programme;
  @Input({ required: true }) channel!: Channel;
  formatClock = formatClock;
  formatDay = formatDay;
  formatLength = formatLength;
  /** The channel's logo, until it turns out not to work. */
  image?: string;

  constructor(
    public activeModal: NgbActiveModal,
    public guide: GuideService,
    public reminders: ReminderService,
    public schedule: ScheduleService,
    public catchUp: CatchUpService,
    private actions: ChannelActionsService,
  ) {}

  ngOnInit() {
    this.image = this.channel.image || undefined;
    this.reminders.load();
  }

  get channelName(): string {
    return describeChannel(this.channel.name).title;
  }

  get initials(): string {
    return getInitials(this.channelName);
  }

  get isOn(): boolean {
    return this.programme.start <= this.guide.time && !this.isOver;
  }

  get isOver(): boolean {
    return this.programme.stop <= this.guide.time;
  }

  /** Such as "Starts in 2 hours" */
  get status(): string {
    if (this.isOver) return "Finished";
    if (this.isOn) return `On now, ${formatLength(this.programme.stop - this.guide.time)} left`;
    return `Starts in ${formatLength(this.programme.start - this.guide.time)}`;
  }

  get reminderText(): string {
    const minutes = this.reminders.get(this.channel, this.programme);
    return minutes === undefined ? "Remind me" : this.reminders.describe(minutes);
  }

  playFromStart() {
    this.activeModal.close("play");
    this.catchUp.play(this.channel, this.programme);
  }

  watch() {
    this.activeModal.close("watch");
    this.actions.play(this.channel);
  }
}
