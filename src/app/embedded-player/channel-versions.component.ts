import { Component, EventEmitter, Input, Output } from "@angular/core";
import { cleanCategory, describeChannel } from "../names";
import { ChannelVersion } from "./player.service";

/** The same channel in other qualities and from other places, to switch to when it doesn't play well. */
@Component({
  selector: "app-channel-versions",
  template: `
    @for (version of versions; track version.channel.id; let i = $index) {
      @if (version.regional && (i === 0 || !versions[i - 1].regional)) {
        <h4>Regional, often with the same programmes</h4>
      }
      <button [title]="version.channel.name" (click)="choose.emit(version)">
        <span>{{ version.channel.name }}</span>
        <small>{{ getCategory(version) }}</small>
        @if (getQuality(version); as quality) {
          <b>{{ quality }}</b>
        }
      </button>
    }
  `,
  styles: `
    :host {
      display: block;
    }
    h4 {
      margin: 0.7rem 0.6rem 0.25rem;
      color: var(--muted);
      font: 400 0.75rem/1.2 var(--text-font, inherit);
    }
    button {
      display: grid;
      grid-template-columns: minmax(0, 1fr) auto;
      column-gap: 0.75rem;
      width: 100%;
      padding: 0.4rem 0.6rem;
      border: 0;
      border-radius: 7px;
      color: white;
      background: none;
      font-size: 0.9rem;
      text-align: left;
    }
    button:hover {
      background: var(--raised-hover);
    }
    span,
    small {
      grid-column: 1;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    small {
      color: var(--muted);
      font-size: 0.75rem;
    }
    b {
      grid-row: 1 / 3;
      grid-column: 2;
      align-self: center;
      color: var(--accent);
      font-size: 0.72rem;
    }
  `,
})
export class ChannelVersionsComponent {
  @Input({ required: true }) versions: ChannelVersion[] = [];
  @Output() choose = new EventEmitter<ChannelVersion>();

  getCategory({ category }: ChannelVersion): string {
    return category ? cleanCategory(category).replace(/\s*\|\s*/g, " ") : "";
  }

  getQuality({ channel }: ChannelVersion): string | undefined {
    const { ultra, tags } = describeChannel(channel.name);
    return ultra ?? tags.find((x) => /^(FHD|HD|SD)$/.test(x));
  }
}
