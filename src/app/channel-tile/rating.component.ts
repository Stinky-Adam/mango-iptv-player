import { Component, Input } from "@angular/core";
import { Rating } from "../models/library";

/** In the corner of a cover. */
@Component({
  selector: "app-rating",
  template: `<app-icon name="starred"></app-icon>{{ rating.rating }}`,
  styles: `
    :host {
      position: absolute;
      top: 0.3rem;
      right: 0.3rem;
      display: flex;
      align-items: center;
      gap: 0.12rem;
      padding: 0.12rem 0.25rem;
      border-radius: 4px;
      color: var(--text);
      background: rgba(24, 18, 21, 0.82);
      font-size: 0.64rem;
      font-weight: 700;
      font-variant-numeric: tabular-nums;
      line-height: 1;
      letter-spacing: 0.03em;
    }

    app-icon {
      color: var(--accent);
    }
  `,
  host: { "[title]": "rating.from_imdb ? 'Rating on IMDb' : 'Rating from your provider'" },
})
export class RatingComponent {
  @Input({ required: true }) rating!: Rating;
}
