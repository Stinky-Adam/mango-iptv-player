import { Component, Input } from "@angular/core";
import { Age } from "../models/library";

/** The age rating of a film or show, in a style of our own: the symbols of the BBFC may only be used with permission. */
@Component({
  selector: "app-age",
  template: `
    <span class="circle" role="img" [class.long]="lines[0].length > 2" [class.two]="lines.length > 1" [attr.aria-label]="title" [title]="title">
      @for (line of lines; track $index) {
        <span>{{ line }}</span>
      }
    </span>
  `,
  styles: `
    :host {
      display: inline-flex;
    }

    .circle {
      display: flex;
      flex-direction: column;
      align-items: center;
      justify-content: center;
      width: 2rem;
      height: 2rem;
      border: 0.125rem solid white;
      border-radius: 50%;
      color: white;
      font: 700 0.8rem/1 Arial, sans-serif;
    }

    /* Centred by the letters themselves: with the room that a font keeps for "g" and "y", they are too high */
    .circle span {
      display: block;
      text-box: trim-both cap alphabetic;
    }

    /* Such as "12A", which would otherwise touch the circle */
    .long {
      font-size: 0.69rem;
    }

    .two {
      gap: 0.125rem;
      font-size: 0.63rem;
    }
  `,
})
export class AgeComponent {
  @Input({ required: true }) age!: Age;

  /** "PG-13" doesn't fit next to each other. */
  get lines(): string[] {
    return this.age.label.split("-");
  }

  get title(): string {
    const from = { UK: "Age rating in the UK", US: "Age rating in America" };
    return this.age.country ? `${from[this.age.country]}: ${this.age.label}` : `Age rating: ${this.age.label}`;
  }
}
