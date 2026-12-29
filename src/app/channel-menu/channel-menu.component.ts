import { Component, EventEmitter, Input, Output, ViewChild } from "@angular/core";
import { MatMenuTrigger } from "@angular/material/menu";
import { ChannelActionsService } from "../channel-actions.service";
import { CatchUpService } from "../guide/catch-up.service";
import { Channel } from "../models/channel";
import { MediaType } from "../models/mediaType";
import { ViewMode } from "../models/viewMode";
import { ProgressService } from "../progress.service";

/** The right-click menu, shared by everything in the list. */
@Component({
  selector: "app-channel-menu",
  templateUrl: "./channel-menu.component.html",
})
export class ChannelMenuComponent {
  @Input() view = ViewMode.All;
  @Input({ required: true }) section!: MediaType;
  @Output() guide = new EventEmitter<Channel>();
  @ViewChild(MatMenuTrigger, { static: true }) trigger!: MatMenuTrigger;
  channel?: Channel;
  episode?: Channel;
  /** Set for a show of which something was watched. */
  started = false;
  position = { x: 0, y: 0 };

  constructor(
    public actions: ChannelActionsService,
    public catchUp: CatchUpService,
    private progress: ProgressService,
  ) {}

  /** What can start from the beginning again. Not while it plays, as that remembers it again. Which part of a show is asked then. */
  get resettable(): Channel | undefined {
    const one = this.episode ?? this.channel;
    if (!one || this.actions.isPlaying(one)) return undefined;
    if (this.progress.get(one)) return one;
    // The last episode was finished, and the next one not started yet.
    return this.started ? this.channel : undefined;
  }

  /** With the episode that is next, of a show in "Continue watching". */
  async open(event: MouseEvent, channel: Channel, episode?: Channel) {
    event.preventDefault();
    event.stopPropagation();
    const position = { x: event.clientX, y: event.clientY };
    const started = channel.media_type === MediaType.serie && (await this.progress.isStarted(channel));
    // What is in "Continue watching" may not have been on the screen as a cover yet.
    await this.progress.load([episode ?? channel]);
    this.channel = channel;
    this.episode = episode;
    this.started = started;
    this.position = position;
    // The menu opens at a spot that has to move there first.
    setTimeout(() => this.actions.openMenu(this.trigger));
  }

  get live() {
    return this.channel?.media_type === MediaType.livestream;
  }

  get movie() {
    return this.channel?.media_type === MediaType.movie;
  }

  get group() {
    return this.channel?.media_type === MediaType.group;
  }

  get inHistory() {
    return this.view === ViewMode.History;
  }
}
