import { Component, EventEmitter, Input, OnDestroy, OnInit, Output } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { Subscription } from "rxjs";
import { ChannelActionsService } from "../channel-actions.service";
import { EpgModalComponent } from "../epg-modal/epg-modal.component";
import { ErrorService } from "../error.service";
import { Channel } from "../models/channel";
import { EPG } from "../models/epg";
import { Programme, Schedule } from "../models/library";
import { ChannelName, describeChannel, getInitials } from "../names";
import { formatClock, formatDay, GuideService } from "./guide.service";
import { ReminderService } from "./reminder.service";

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
  archive = false;
  days: { name: string; programmes: Programme[] }[] = [];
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
  }

  ngOnDestroy() {
    this.subscription?.unsubscribe();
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
      this.archive = schedule.archive;
      this.programmes = schedule.programmes;
      this.days = this.splitDays();
    } catch (e) {
      this.error.handleError(e, "Failed to get the TV guide");
    }
    this.loading = false;
  }

  private splitDays() {
    const days: { name: string; programmes: Programme[] }[] = [];
    for (const programme of this.programmes) {
      if (programme.start <= Date.now() / 1000) continue;
      const name = formatDay(programme.start);
      if (days[days.length - 1]?.name !== name) days.push({ name, programmes: [] });
      days[days.length - 1].programmes.push(programme);
    }
    return days;
  }

  /** What was on earlier, which some providers keep. */
  async openArchive() {
    try {
      const epg = await invoke<EPG[]>("get_epg", { channel: this.channel });
      const modal = this.actions.openModal(EpgModalComponent, this.name.title);
      modal.componentInstance.epg = epg;
      modal.componentInstance.channelId = this.channel.id;
      modal.componentInstance.sourceId = this.channel.source_id;
    } catch (e) {
      this.error.handleError(e, "Failed to get the earlier programmes");
    }
  }
}
