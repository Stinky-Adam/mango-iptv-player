/** In pixels a second. */
const SPEED = 28;
/** Without touching the mouse or keyboard. */
const IDLE_MS = 2000;
/** How long it goes on while another app is used, as this one may be next to it. */
const UNUSED_MS = 5 * 60_000;
const CHECK_MS = 500;
/** Drawing the screen this often is enough at this speed, and half the work of what an animation does by itself. */
const STEP_MS = 33;
/** How long it waits at either end before it goes back. */
const REST_MS = 2500;
/** It gets up to speed, and slows down at the ends, over these distances. */
const START_WITHIN = 8;
const SLOW_WITHIN = 40;
/** At the end, or start, of these it goes at twice the average speed, so together with the middle part it's one movement. */
const START = "cubic-bezier(0.333, 0, 0.667, 0.333)";
const SLOW_DOWN = "cubic-bezier(0.333, 0.667, 0.667, 1)";

/**
 * Moves a row slowly by itself while nobody uses the app, to the end and back. What is inside is moved, which only becomes
 * scrolling when it stops: scrolling makes the browser work out the page again each time. It rests when another app has been used for a
 * while, as it would otherwise keep a laptop busy, and warm, all day. Use it outside Angular.
 */
export class AutoRoll {
  private stopped = new AbortController();
  private timer: ReturnType<typeof setInterval>;
  private animation?: Animation;
  private frame = 0;
  private began = 0;
  private ends = 0;
  private lastUsed = performance.now();
  private lastFocus = performance.now();
  private mouse = "";
  private direction = 1;
  private restUntil = 0;
  private width = 0;

  constructor(
    private strip: HTMLElement,
    private belt: HTMLElement,
  ) {
    const options = { signal: this.stopped.signal, passive: true, capture: true };
    window.addEventListener("pointermove", (event) => this.moved(event), options);
    // In a wider window the row ends sooner, and would go on past its last one.
    for (const name of ["pointerdown", "wheel", "keydown", "resize"]) window.addEventListener(name, () => this.halt(), options);
    this.timer = setInterval(() => this.check(), CHECK_MS);
  }

  destroy() {
    this.stopped.abort();
    clearInterval(this.timer);
    this.finish();
  }

  /** Browsers also report a mouse that lies still when something moves under it. */
  private moved({ screenX, screenY }: PointerEvent) {
    const mouse = `${screenX},${screenY}`;
    if (mouse === this.mouse) return;
    this.mouse = mouse;
    this.halt();
  }

  /** At once: the row may be dragged or moved with the buttons now, and the computer has to be free for whoever uses it. */
  private halt() {
    this.lastUsed = performance.now();
    this.finish();
  }

  private check() {
    if (document.hasFocus()) this.lastFocus = performance.now();
    const wanted =
      performance.now() - this.lastUsed >= IDLE_MS &&
      !document.hidden &&
      performance.now() - this.lastFocus < UNUSED_MS &&
      !document.body.classList.contains("modal-open") &&
      // Not under the mouse, as someone may be about to click, and not behind a video.
      !this.strip.matches(":hover") &&
      this.strip.checkVisibility({ checkVisibilityCSS: true }) &&
      this.isOnScreen();
    // Also when the row became longer or shorter, as it then has to go to another place.
    if (!wanted || (this.animation && this.belt.offsetWidth !== this.width)) this.finish();
    if (wanted && !this.animation && performance.now() >= this.restUntil) this.begin();
  }

  private isOnScreen(): boolean {
    const { top, bottom } = this.strip.getBoundingClientRect();
    return bottom > 0 && top < window.innerHeight;
  }

  private begin() {
    const end = this.strip.scrollWidth - this.strip.clientWidth;
    const position = this.strip.scrollLeft;
    if (end < 1) return;
    if (position >= end - 1) this.direction = -1;
    else if (position < 1) this.direction = 1;
    const length = this.direction > 0 ? end - position : position;
    const start = Math.min(START_WITHIN, length / 2);
    const slow = Math.min(SLOW_WITHIN, length - start);
    // The first and last part go at half the speed on average.
    const duration = (start + length + slow) / SPEED;
    const at = (distance: number) => `translateX(${-this.direction * distance}px)`;
    this.width = this.belt.offsetWidth;
    this.animation = this.belt.animate(
      [
        { transform: at(0), offset: 0, easing: START },
        { transform: at(start), offset: (2 * start) / SPEED / duration, easing: "linear" },
        { transform: at(length - slow), offset: 1 - (2 * slow) / SPEED / duration, easing: SLOW_DOWN },
        { transform: at(length), offset: 1 },
      ],
      { duration: duration * 1000, fill: "forwards" },
    );
    this.animation.pause();
    this.began = performance.now();
    this.ends = duration * 1000;
    this.frame = requestAnimationFrame((now) => this.step(now));
  }

  private step(now: number, last = 0) {
    // By the clock, so rows that move at the same time are drawn together.
    const step = Math.floor(now / STEP_MS);
    if (step !== last) this.animation!.currentTime = Math.min(Math.max(now - this.began, 0), this.ends);
    if (now - this.began < this.ends) {
      this.frame = requestAnimationFrame((next) => this.step(next, step));
      return;
    }
    this.finish();
    this.direction = -this.direction;
    this.restUntil = performance.now() + REST_MS;
  }

  /** The row stays where it has come. */
  private finish() {
    if (!this.animation) return;
    const { m41 } = new DOMMatrix(getComputedStyle(this.belt).transform);
    cancelAnimationFrame(this.frame);
    this.animation.cancel();
    this.animation = undefined;
    this.strip.scrollLeft = Math.round(this.strip.scrollLeft - m41);
  }
}
