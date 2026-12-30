import { Component } from "@angular/core";
import { NgbActiveModal } from "@ng-bootstrap/ng-bootstrap";
import { Channel } from "../models/channel";
import { MediaType } from "../models/mediaType";
import { SECTIONS } from "../sidebar/sidebar.component";

/** What was added to the playlists. Closes with the one that was chosen. */
@Component({
  selector: "app-new-modal",
  template: `
    <div class="modal-header">
      <h4 class="modal-title">What's new</h4>
      <button class="round" title="Close (Esc)" (click)="activeModal.dismiss()"><app-icon name="close"></app-icon></button>
    </div>
    <div class="modal-body">
      @for (section of sections; track section.type) {
        <h5>{{ section.name }} <span>{{ section.channels.length | number }}</span></h5>
        <div class="tiles" [class.posters]="section.type !== live">
          @for (channel of section.channels; track channel.id) {
            <app-channel-tile [channel]="channel" [plain]="true" (open)="activeModal.close(channel)"></app-channel-tile>
          }
        </div>
      }
    </div>
  `,
  styles: `
    .modal-header {
      justify-content: space-between;
    }

    h5 {
      margin: 0.4rem 0 0.8rem;
    }

    h5 span {
      margin-left: 0.3rem;
      color: var(--muted);
      font-size: 0.9rem;
      font-weight: 400;
    }

    .tiles {
      display: grid;
      grid-template-columns: repeat(auto-fill, minmax(12rem, 1fr));
      gap: 0.9rem;
      margin-bottom: 1.4rem;
    }

    .posters {
      grid-template-columns: repeat(auto-fill, minmax(8.5rem, 1fr));
      gap: 1.2rem 1rem;
    }
  `,
})
export class NewModalComponent {
  readonly live = MediaType.livestream;
  /** Without the empty ones. */
  sections: { type: MediaType; name: string; channels: Channel[] }[] = [];

  constructor(public activeModal: NgbActiveModal) {}

  setChannels(channels: Channel[]) {
    this.sections = SECTIONS.map(({ type, name }) => ({ type, name, channels: channels.filter((x) => x.media_type === type) })).filter(
      (x) => x.channels.length > 0,
    );
  }
}
