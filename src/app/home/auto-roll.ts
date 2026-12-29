/** In pixels a second. */
const SPEED = 28;
/** Without touching the mouse or keyboard. */
const IDLE_MS = 4000;
const CHECK_MS = 500;
/** How gently it starts and stops. */
const EASE_MS = 550;
/** How long it waits at either end before it goes back. */
const REST_MS = 2500;
/** It slows down over this distance at the ends. */
const SLOW_WITHIN = 40;
const SLOWEST = 4;

/**
 * Moves a row slowly by itself while nobody uses the app, to the end and back. Scrolling only goes by whole pixels, which
 * shows at this speed, so what is inside is moved by the part that is left. Use it outside Angular.
 */
export class AutoRoll {
  private stopped = new AbortController();
  private timer: ReturnType<typeof setInterval>;
  private frame?: number;
  private lastUsed = performance.now();
  private mouse = "";
  private position = 0;
  private end = 0;
  private speed = 0;
  private direction = 1;
  private restUntil = 0;
  private lastTime = 0;
  private wanted = false;

  constructor(
    private strip: HTMLElement,
    private belt: HTMLElement,
  ) {
    const options = { signal: this.stopped.signal, passive: true, capture: true };
    window.addEventListener("pointermove", (event) => this.moved(event), options);
    for (const name of ["pointerdown", "wheel", "keydown"]) window.addEventListener(name, () => this.halt(), options);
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
    this.lastUsed = performance.now();
    this.wanted = false;
  }

  /** At once, as the row may be dragged or moved with the buttons now. */
  private halt() {
    this.lastUsed = performance.now();
    this.wanted = false;
    this.finish();
  }

  private check() {
    this.wanted =
      performance.now() - this.lastUsed >= IDLE_MS &&
      !document.hidden &&
      !document.body.classList.contains("modal-open") &&
      // Not under the mouse, as someone may be about to click, and not behind a video.
      !this.strip.matches(":hover") &&
      this.strip.checkVisibility({ checkVisibilityCSS: true }) &&
      this.isOnScreen();
    if (this.wanted && this.frame === undefined) this.begin();
  }

  private isOnScreen(): boolean {
    const { top, bottom } = this.strip.getBoundingClientRect();
    return bottom > 0 && top < window.innerHeight;
  }

  private begin() {
    this.end = this.strip.scrollWidth - this.strip.clientWidth;
    if (this.end < 1) return;
    this.position = this.strip.scrollLeft;
    this.speed = 0;
    this.lastTime = performance.now();
    this.belt.style.willChange = "transform";
    this.frame = requestAnimationFrame((time) => this.step(time));
  }

  private step(time: number) {
    // Not further after a hiccup than after a normal picture.
    const passed = Math.min(Math.max(time - this.lastTime, 0), 50);
    this.lastTime = time;
    // It may have become shorter, and would otherwise go on past its last one.
    this.end = Math.max(this.strip.scrollWidth - this.strip.clientWidth, 0);
    const left = this.direction > 0 ? this.end - this.position : this.position;
    const slowed = Math.max(SLOWEST, SPEED * Math.min(1, left / SLOW_WITHIN));
    const target = this.wanted && time >= this.restUntil ? slowed : 0;
    this.speed += (target - this.speed) * (1 - Math.exp(-passed / EASE_MS));
    if (!this.wanted && this.speed < 1) {
      this.finish();
      return;
    }
    this.position += (this.direction * this.speed * passed) / 1000;
    // Not at the end it starts from, as it would then wait there first.
    if (this.direction > 0 ? this.position >= this.end : this.position <= 0) {
      this.position = Math.min(Math.max(this.position, 0), this.end);
      if (time >= this.restUntil) {
        this.direction = this.position <= 0 ? 1 : -1;
        this.restUntil = time + REST_MS;
      }
      this.speed = 0;
    }
    this.strip.scrollLeft = Math.floor(this.position);
    // It may stop at another place than was asked for, when Windows makes everything larger.
    this.belt.style.transform = `translateX(${this.strip.scrollLeft - this.position}px)`;
    this.frame = requestAnimationFrame((next) => this.step(next));
  }

  private finish() {
    if (this.frame === undefined) return;
    cancelAnimationFrame(this.frame);
    this.frame = undefined;
    this.belt.style.transform = this.belt.style.willChange = "";
  }
}
