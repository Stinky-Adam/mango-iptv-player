import { Component, EventEmitter, Input, Output, ViewChild } from "@angular/core";
import { MatMenuTrigger } from "@angular/material/menu";
import { ChannelActionsService } from "../channel-actions.service";
import { CatchUpService } from "../guide/catch-up.service";
import { Channel } from "../models/channel";
import { MediaType } from "../models/mediaType";
import { ViewMode } from "../models/viewMode";

/** The right-click menu, shared by everything in the list. */
@Component({
  selector: "app-channel-menu",
  templateUrl: "./channel-menu.component.html",
})
export class ChannelMenuComponent {
  @Input() view = ViewMode.All;
  @Output() guide = new EventEmitter<Channel>();
  @ViewChild(MatMenuTrigger, { static: true }) trigger!: MatMenuTrigger;
  channel?: Channel;
  position = { x: 0, y: 0 };

  constructor(
    public actions: ChannelActionsService,
    public catchUp: CatchUpService,
  ) {}

  open(event: MouseEvent, channel: Channel) {
    event.preventDefault();
    event.stopPropagation();
    this.channel = channel;
    this.position = { x: event.clientX, y: event.clientY };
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
