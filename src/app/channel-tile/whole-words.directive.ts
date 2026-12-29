import { Directive, ElementRef, Input, NgZone, OnDestroy, OnInit } from "@angular/core";

const SMALLEST_TEXT = 0.7;

/**
 * Shows a text of which words are never cut off or split over two lines. When it doesn't fit, the
 * last words are left out. The styles decide how high it can be.
 */
@Directive({ selector: "[appWholeWords]" })
export class WholeWordsDirective implements OnInit, OnDestroy {
  private words: string[] = [];
  private width = 0;
  // Also reports the first time the text is really drawn, which is only when it comes into view.
  private observer = new ResizeObserver(([entry]) => {
    if (entry.contentRect.width === this.width) return;
    this.width = entry.contentRect.width;
    this.fit();
  });

  constructor(
    private element: ElementRef<HTMLElement>,
    private zone: NgZone,
  ) {}

  /** How small the letters may get before words are left out: 1 is their normal size. */
  @Input() smallest = 1;

  @Input({ required: true }) set appWholeWords(text: string) {
    this.words = text.split(/\s+/).filter(Boolean);
    this.write(this.words);
    if (this.width) this.fit();
  }

  ngOnInit() {
    this.zone.runOutsideAngular(() => this.observer.observe(this.element.nativeElement));
  }

  ngOnDestroy() {
    this.observer.disconnect();
  }

  private fit() {
    const box = this.element.nativeElement;
    box.style.fontSize = "";
    this.write(this.words);
    // One word that is wider than the box
    if (box.scrollWidth > box.clientWidth) {
      const size = Math.max(SMALLEST_TEXT, (box.clientWidth - 1) / box.scrollWidth);
      box.style.fontSize = `${size * parseFloat(getComputedStyle(box).fontSize)}px`;
    }
    const normal = parseFloat(getComputedStyle(box).fontSize);
    for (let size = 0.95; size >= this.smallest && box.scrollHeight > box.clientHeight + 1; size -= 0.05) {
      box.style.fontSize = `${size * normal}px`;
    }
    for (let count = this.words.length - 1; count > 0 && box.scrollHeight > box.clientHeight + 1; count--) {
      const words = this.words.slice(0, count);
      // Not "The Lord of the Rings:…"
      words[count - 1] = words[count - 1].replace(/[\p{P}]+$/u, "") + "…";
      this.write(words);
    }
  }

  /** Each word apart, as browsers would also split "Spider-Man". */
  private write(words: string[]) {
    const parts = words.flatMap((word, i) => {
      const part = document.createElement("span");
      part.style.whiteSpace = "nowrap";
      part.textContent = word;
      return i ? [" ", part] : [part];
    });
    this.element.nativeElement.replaceChildren(...parts);
  }
}
