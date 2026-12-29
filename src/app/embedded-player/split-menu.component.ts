import { Component, EventEmitter, Output } from "@angular/core";
import { getPreview, LAYOUTS } from "./layout";
import { PlayerService } from "./player.service";

/** Into how many squares Multiview splits the window: small drawings instead of numbers. */
@Component({
  selector: "app-split-menu",
  template: `
    @for (choice of choices; track choice.count) {
      <button
        type="button"
        [class.current]="player.squares === choice.count"
        [disabled]="player.sessions.length > choice.count"
        [title]="player.sessions.length > choice.count ? 'Close a video first' : choice.count + ' videos'"
        [attr.aria-label]="choice.count + ' videos'"
        (click)="choose(choice.count)"
      >
        @for (area of choice.areas; track $index) {
          <span [style.left.%]="area.x * 100" [style.top.%]="area.y * 100" [style.width.%]="area.width * 100" [style.height.%]="area.height * 100"></span>
        }
      </button>
    }
  `,
  styles: `
    :host {
      display: grid;
      grid-template-columns: repeat(3, 1fr);
      gap: 0.6rem;
      padding: 0.35rem;
    }

    button {
      position: relative;
      min-width: 4.6rem;
      padding: 0;
      border: 0;
      border-radius: 6px;
      aspect-ratio: 16 / 9;
      background: none;
      outline: 2px solid transparent;
      outline-offset: 3px;
    }

    span {
      position: absolute;
      border: 1.5px solid var(--raised);
      border-radius: 4px;
      background: #7d7276;
      transition: background 0.12s;
    }

    /* The one that plays already */
    span:first-child,
    button:not(:disabled):hover span {
      background: var(--accent);
    }

    button:hover:not(:disabled),
    button:focus-visible,
    .current {
      outline-color: var(--accent);
    }

    button:disabled {
      opacity: 0.35;
    }
  `,
})
export class SplitMenuComponent {
  readonly choices = [2, 3, 4].map((count) => ({ count, areas: getPreview(LAYOUTS[count][0], count) }));
  @Output() chosen = new EventEmitter<void>();

  constructor(public player: PlayerService) {}

  choose(count: number) {
    this.chosen.emit();
    if (count !== this.player.squares) this.player.split(count);
  }
}
