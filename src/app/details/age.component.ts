import { Component, Input } from "@angular/core";
import { Age } from "../models/library";

/** The British ones, as src/assets/age has them. America also has a PG. */
const SYMBOLS = ["U", "PG", "12A", "12", "15", "18"];

/** The others, from everyone to adults only, each in a colour of its own. */
const KINDS: Record<string, string[]> = {
  everyone: ["G", "TV-Y", "TV-G"],
  parents: ["TV-PG", "TV-Y7"],
  twelve: ["PG-13", "TV-14"],
  adults: ["R", "NC-17", "TV-MA"],
};

/** The age rating of a film or show. The symbols were made by the owner, as those of the BBFC may only be used with permission. */
@Component({
  selector: "app-age",
  template: `
    @if (hasSymbol) {
      <img [src]="'assets/age/' + age.label + '.png'" [alt]="title" [title]="title" draggable="false" />
    } @else {
      <span [class]="kind" [title]="title">{{ age.label }}</span>
    }
  `,
  styles: `
    :host {
      display: inline-flex;
      align-items: center;
    }

    img {
      height: 2rem;
    }

    span {
      min-width: 1.75rem;
      padding: 0.1rem 0.4rem;
      border-radius: 5px;
      color: #16120f;
      font-size: 0.82rem;
      font-weight: 700;
      line-height: 1.25rem;
      text-align: center;
      white-space: nowrap;
    }

    .everyone {
      background: #2fc13a;
    }

    .parents {
      background: #fbb116;
    }

    .twelve {
      background: #ff8424;
    }

    .fifteen {
      background: #fc5c9c;
    }

    .adults {
      color: white;
      background: #d8171c;
    }
  `,
})
export class AgeComponent {
  @Input({ required: true }) age!: Age;

  get hasSymbol(): boolean {
    return SYMBOLS.includes(this.age.label);
  }

  get kind(): string {
    const { label } = this.age;
    const known = Object.keys(KINDS).find((kind) => KINDS[kind].includes(label));
    if (known) return known;
    const years = parseInt(label, 10);
    if (years >= 18) return "adults";
    if (years >= 15) return "fifteen";
    return years >= 12 ? "twelve" : "parents";
  }

  get title(): string {
    const from = { UK: "Age rating in the UK", US: "Age rating in America" };
    return this.age.country ? `${from[this.age.country]}: ${this.age.label}` : `Age rating: ${this.age.label}`;
  }
}
