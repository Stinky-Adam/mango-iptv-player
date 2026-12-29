import { Component, Input } from "@angular/core";
import { ChannelActionsService } from "../channel-actions.service";
import { formatClock, formatDay, GuideService } from "../guide/guide.service";
import { ProgrammeModalComponent } from "../guide/programme-modal.component";
import { ScheduleService } from "../guide/schedule.service";
import { Channel } from "../models/channel";
import { Programme } from "../models/library";
import { describeChannel, getInitials, smallImage } from "../names";

/** Matches `Showing` in src-tauri/src/guide.rs */
export interface Showing {
  programme: Programme;
  channel: Channel;
}

interface Item extends Showing {
  key: string;
  name: string;
  initials: string;
  image?: string;
}

/** Programmes in the TV guide, with when and where they're on. */
@Component({
  selector: "app-guide-results",
  template: `
    <app-scroll-row name="TV guide" icon="guide">
      @for (item of items; track item.key) {
        <div
          class="item"
          data-tile
          tabindex="0"
          role="button"
          [title]="item.programme.title"
          (click)="show(item)"
          (keydown.enter)="show(item)"
        >
          <span class="logo">
            @if (item.image) {
              <img [src]="item.image | picture" alt="" decoding="async" draggable="false" (error)="item.image = undefined" />
            } @else {
              {{ item.initials }}
            }
          </span>
          <div class="text">
            <strong>{{ item.programme.title }}</strong>
            <span class="when" [class.on]="isOn(item)">{{ getTime(item) }}</span>
            <span>{{ item.name }}</span>
          </div>
          @if (schedule.find(item.channel, item.programme); as scheduled) {
            <app-icon name="record" [class.busy]="scheduled.path"></app-icon>
          }
        </div>
      }
    </app-scroll-row>
  `,
  styleUrl: "./guide-results.component.css",
})
export class GuideResultsComponent {
  items: Item[] = [];

  constructor(
    public schedule: ScheduleService,
    private guide: GuideService,
    private actions: ChannelActionsService,
  ) {}

  @Input({ required: true }) set showings(showings: Showing[]) {
    this.items = showings.map(({ programme, channel }) => {
      const name = describeChannel(channel.name).title;
      const key = `${channel.id}|${programme.start}|${programme.title}`;
      return { programme, channel, key, name, initials: getInitials(name), image: smallImage(channel.image) };
    });
  }

  isOn({ programme }: Item): boolean {
    return programme.start <= this.guide.time && programme.stop > this.guide.time;
  }

  getTime(item: Item): string {
    const { start, stop } = item.programme;
    if (this.isOn(item)) return `On now until ${formatClock(stop)}`;
    return `${formatDay(start)} ${formatClock(start)}`;
  }

  show({ programme, channel }: Item) {
    const modal = this.actions.openModal(ProgrammeModalComponent, "ProgrammeModal", { backdrop: true, size: "md", scrollable: true });
    Object.assign(modal.componentInstance, { programme, channel });
  }
}
