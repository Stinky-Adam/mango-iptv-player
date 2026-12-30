import { Component, Input } from "@angular/core";
import { Age } from "../models/library";

/** How high the letters are, for one line and for two. Even heights and a whole gap end at whole pixels, which keeps them in the middle. */
const HEIGHTS = { short: 10, long: 8, two: 7 };
const GAP = 2;
const FONT = "Arial, sans-serif";
const MEASURED_AT = 100;
const measuring = document.createElement("canvas").getContext("2d")!;

interface Line {
  text: string;
  size: number;
  x: number;
  y: number;
}

/**
 * The age rating of a film or show, in a style of our own: the symbols of the BBFC may only be used with permission.
 * Centred by what is visible of the letters, as a font leaves more room on one side of a "1". The circle is in the same drawing, so
 * the two can't be rounded to different pixels.
 */
@Component({
  selector: "app-age",
  template: `
    <svg viewBox="0 0 32 32" role="img" [attr.aria-label]="title">
      <title>{{ title }}</title>
      <circle cx="16" cy="16" r="15" />
      @for (line of lines; track $index) {
        <text [attr.x]="line.x" [attr.y]="line.y" [attr.font-size]="line.size">{{ line.text }}</text>
      }
    </svg>
  `,
  styles: `
    :host {
      display: inline-flex;
    }

    svg {
      width: 2rem;
      height: 2rem;
    }

    circle {
      fill: none;
      stroke: white;
      stroke-width: 2;
    }

    text {
      fill: white;
      font-family: Arial, sans-serif;
      font-weight: 700;
      text-rendering: geometricPrecision;
    }
  `,
})
export class AgeComponent {
  age!: Age;
  lines: Line[] = [];

  @Input({ required: true, alias: "age" }) set setAge(age: Age) {
    this.age = age;
    this.lines = place(age.label);
  }

  get title(): string {
    const from = { UK: "Age rating in the UK", US: "Age rating in America" };
    return this.age.country ? `${from[this.age.country]}: ${this.age.label}` : `Age rating: ${this.age.label}`;
  }
}

/** "PG-13" doesn't fit next to each other. */
function place(label: string): Line[] {
  const texts = label.split("-");
  const height = texts.length > 1 ? HEIGHTS.two : label.length > 2 ? HEIGHTS.long : HEIGHTS.short;
  const top = 16 - (texts.length * height + (texts.length - 1) * GAP) / 2;
  measuring.font = `700 ${MEASURED_AT}px ${FONT}`;
  const size = height / (measuring.measureText("H").actualBoundingBoxAscent / MEASURED_AT);
  return texts.map((text, i) => {
    const { actualBoundingBoxLeft, actualBoundingBoxRight } = measuring.measureText(text);
    const middle = ((actualBoundingBoxRight - actualBoundingBoxLeft) / 2 / MEASURED_AT) * size;
    return { text, size, x: 16 - middle, y: top + (i + 1) * height + i * GAP };
  });
}
