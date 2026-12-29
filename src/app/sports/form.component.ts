import { Component, Input } from "@angular/core";

const WORDS: Record<string, string> = { W: "won", D: "drew", L: "lost" };

/** How the last matches went, with the latest one at the end. */
@Component({
  selector: "app-form",
  template: `
    @for (result of results; track $index) {
      <span [class]="result">{{ result }}</span>
    }
  `,
  styles: `
    :host {
      display: inline-flex;
      gap: 3px;
    }
    span {
      display: flex;
      align-items: center;
      justify-content: center;
      width: 1.05rem;
      height: 1.05rem;
      border-radius: 4px;
      color: var(--text);
      background: rgba(255, 244, 238, 0.16);
      font-size: 0.62rem;
      font-weight: 700;
    }
    .W {
      color: #0d2417;
      background: var(--good);
    }
    .L {
      background: var(--danger);
    }
  `,
  host: { "[title]": "hint" },
})
export class FormComponent {
  results: string[] = [];
  hint = "";

  @Input({ required: true }) set form(form: string) {
    this.results = [...form].filter((x) => x in WORDS).slice(0, 5).reverse();
    this.hint = this.results.length ? `Their last matches: ${this.results.map((x) => WORDS[x]).join(", ")}` : "";
  }
}
