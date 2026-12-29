import { Component, Input } from "@angular/core";
import { Age } from "../models/library";

const EVERYONE = ["U", "G", "TV-Y", "TV-G"];
const WITH_PARENTS = ["PG", "TV-PG", "TV-Y7"];
const ADULTS = ["R", "NC-17", "TV-MA"];

/** The age rating of a film. A badge of our own: the symbols of the BBFC may only be used with permission. */
@Component({
  selector: "app-age",
  template: `<span [class]="kind" [title]="title">{{ age.label }}</span>`,
  styles: `
    :host {
      display: inline-flex;
      align-items: center;
    }

    span {
      min-width: 1.75rem;
      padding: 0.1rem 0.4rem;
      border-radius: 5px;
      color: #16120f;
      background: #f2a33c;
      font-size: 0.82rem;
      font-weight: 700;
      line-height: 1.25rem;
      text-align: center;
      white-space: nowrap;
    }

    .everyone {
      background: #6cc070;
    }

    .parents {
      background: #f3cf4e;
    }

    .adults {
      color: white;
      background: #c93a34;
    }
  `,
})
export class AgeComponent {
  @Input({ required: true }) age!: Age;

  get kind(): string {
    const { label } = this.age;
    const years = parseInt(label, 10);
    if (EVERYONE.includes(label)) return "everyone";
    if (WITH_PARENTS.includes(label) || years < 12) return "parents";
    return ADULTS.includes(label) || years >= 18 ? "adults" : "teens";
  }

  get title(): string {
    const from = { UK: "Age rating in the UK", US: "Age rating in America" };
    return this.age.country ? `${from[this.age.country]}: ${this.age.label}` : `Age rating: ${this.age.label}`;
  }
}
