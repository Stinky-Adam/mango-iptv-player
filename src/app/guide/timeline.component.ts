import { Component, ElementRef, EventEmitter, HostBinding, Input, NgZone, OnDestroy, OnInit, Output } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { Subscription } from "rxjs";
import { ChannelActionsService } from "../channel-actions.service";
import { ErrorService } from "../error.service";
import { Channel } from "../models/channel";
import { Programme, TimelineRow } from "../models/library";
import { describeChannel, getInitials } from "../names";
import { CatchUpService } from "./catch-up.service";
import { formatClock, formatDay, GuideService, SHORT_DAY } from "./guide.service";
import { ProgrammeModalComponent } from "./programme-modal.component";

const HALF_HOUR = 30 * 60;
/** How much of the day fits on the screen. */
const SPAN = 3 * 60 * 60;
const STEP = 2 * 60 * 60;
/** What is loaded before and after the screen, so dragging never shows a gap. */
const LOAD_BEFORE = SPAN;
const LOAD_AFTER = 2 * SPAN;
/** Closer than this to the edge of what is loaded, more is loaded. */
const LOAD_MARGIN = 60 * 60;
const FURTHEST = 7 * 24 * 60 * 60;
/** Moving the mouse by less than this is still a click. */
const DRAG_PIXELS = 5;
const GLIDE_MS = 350;
/** How long letting go while moving carries on. */
const FLICK_MS = 180;

/** Places are percentages of the screen, counted from `origin`. The styles move them along with `--view`. */
interface Block extends Programme {
  left: number;
  right: number;
}

interface Row {
  channel: Channel;
  title: string;
  initials: string;
  image?: string;
  event?: string;
  blocks: Block[];
}

/** The TV guide of all channels in the list, next to each other. */
@Component({
  selector: "app-timeline",
  templateUrl: "./timeline.component.html",
  styleUrl: "./timeline.component.css",
})
export class TimelineComponent implements OnInit, OnDestroy {
  @Output() play = new EventEmitter<Channel>();
  @Output() menu = new EventEmitter<{ event: MouseEvent; channel: Channel }>();
  /** Whether the channels can be dragged into another order, by their names. Next to those, dragging goes through the day. */
  @Input() canReorder = false;
  @Output() moveRow = new EventEmitter<{ from: number; to: number }>();
  @Output() dropped = new EventEmitter<void>();
  @Output() cancelled = new EventEmitter<void>();
  rows: Row[] = [];
  times: { label: string; left: number }[] = [];
  /** The time at the left edge. */
  from = this.getNow();
  private origin = this.from;
  private loadedFrom = this.from;
  private loadedTo = this.from + SPAN + LOAD_AFTER;
  private frame = 0;
  private dragged = false;
  formatClock = formatClock;
  private programmes = new Map<number, Programme[]>();
  private request = 0;
  /** Whose earlier programmes were asked for. */
  private askedPast = new Set<number>();
  /** The earliest moment that can be shown. Further back than now when a channel has catch-up. */
  earliest = this.from;
  private subscription?: Subscription;

  constructor(
    public guides: GuideService,
    public catchUp: CatchUpService,
    private actions: ChannelActionsService,
    private error: ErrorService,
    private element: ElementRef<HTMLElement>,
    private zone: NgZone,
  ) {}

  @Input({ required: true }) set channels(channels: Channel[]) {
    this.rows = channels.map((channel) => {
      const { title, event } = describeChannel(channel.name);
      return {
        channel,
        title,
        event,
        initials: getInitials(title),
        image: channel.image || undefined,
        blocks: this.getBlocks(channel),
      };
    });
    this.findEarliest();
    this.load(channels.filter((x) => !this.programmes.has(x.id!)));
    if (this.from < this.getNow()) this.loadPast();
  }

  ngOnInit() {
    this.show(this.from);
    this.subscription = this.guides.updated.subscribe(() => this.reload());
    // Outside Angular: the mouse moves far too often to refresh the page each time.
    this.zone.runOutsideAngular(() => {
      this.element.nativeElement.addEventListener("pointerdown", this.startDrag);
      this.element.nativeElement.addEventListener("click", this.ignoreDrag, true);
    });
  }

  ngOnDestroy() {
    this.request++;
    cancelAnimationFrame(this.frame);
    this.subscription?.unsubscribe();
  }

  /** The current time. */
  @HostBinding("style.--line") get line(): number {
    return this.getPlace(this.guides.time);
  }

  get day(): string {
    return formatDay(this.from, SHORT_DAY);
  }

  get atNow(): boolean {
    const now = this.getNow();
    return this.from <= now && this.from > now - HALF_HOUR;
  }

  get atEarliest(): boolean {
    return this.from <= this.earliest;
  }

  isOver(block: Block): boolean {
    return block.stop <= this.guides.time;
  }

  getHint(channel: Channel, block: Block): string {
    const hint = `${formatClock(block.start)} ${block.title}`;
    return this.isOver(block) && this.catchUp.canPlay(channel, block) ? `${hint}: click to play it from the start` : hint;
  }

  private findEarliest() {
    const moments = this.rows.flatMap((x) => this.catchUp.getEarliest(x.channel) ?? []);
    const first = Math.min(this.getNow(), ...moments);
    this.earliest = Math.ceil(first / HALF_HOUR) * HALF_HOUR;
  }

  /** The guide itself often has only the last hours. Asks the provider for the rest, one channel at a time. */
  private async loadPast() {
    const missing = this.rows.map((x) => x.channel).filter((x) => this.catchUp.find(x) && !this.askedPast.has(x.id!));
    if (missing.length === 0) return;
    missing.forEach((x) => this.askedPast.add(x.id!));
    for (const channel of missing) {
      try {
        await this.catchUp.getPast(channel);
        this.load([channel]);
      } catch (e) {
        // What the guide does have is shown.
        console.error(e);
      }
    }
  }

  move(steps: number) {
    this.glideTo(this.from + steps * STEP);
  }

  goToNow() {
    this.glideTo(this.getNow());
  }

  toggleFavorite(event: MouseEvent, channel: Channel) {
    // The second click of a double one could be on the next channel, when this one has just left the favourites.
    if (event.detail < 2) this.actions.toggleFavorite(channel);
  }

  showProgramme(channel: Channel, programme: Programme) {
    const modal = this.actions.openModal(ProgrammeModalComponent, "ProgrammeModal", { backdrop: true, size: "md" });
    modal.componentInstance.channel = channel;
    modal.componentInstance.programme = programme;
  }

  isOn(block: Block): boolean {
    return block.start <= this.guides.time && block.stop > this.guides.time;
  }

  /** The half hour we are in. */
  private getNow(): number {
    return Math.floor(Date.now() / 1000 / HALF_HOUR) * HALF_HOUR;
  }

  private getPlace(time: number): number {
    return ((time - this.origin) / SPAN) * 100;
  }

  private clamp(from: number): number {
    const now = this.getNow();
    return Math.min(now + FURTHEST, Math.max(this.earliest, from));
  }

  /** Moves everything at once, by changing a single style. */
  private show(from: number) {
    from = this.clamp(from);
    const passedHalfHour = Math.floor(from / HALF_HOUR) !== Math.floor(this.from / HALF_HOUR);
    const wasNow = this.atNow;
    this.from = from;
    this.element.nativeElement.style.setProperty("--view", String(this.getPlace(from)));
    // For the day and the buttons
    if (passedHalfHour || wasNow !== this.atNow) this.zone.run(() => this.loadMore());
    if (wasNow && !this.atNow && from < this.getNow()) this.loadPast();
  }

  private loadMore() {
    const missesBefore = this.loadedFrom > this.earliest && this.from - LOAD_MARGIN < this.loadedFrom;
    if (missesBefore || this.from + SPAN + LOAD_MARGIN > this.loadedTo) this.reload();
  }

  private glideTo(target: number, duration = GLIDE_MS) {
    cancelAnimationFrame(this.frame);
    const start = this.from;
    const distance = this.clamp(target) - start;
    const began = performance.now();
    const step = (now: number) => {
      const done = Math.min(1, Math.max(0, (now - began) / duration));
      this.show(start + distance * (1 - (1 - done) ** 3));
      if (done < 1) this.frame = requestAnimationFrame(step);
    };
    this.zone.runOutsideAngular(() => (this.frame = requestAnimationFrame(step)));
  }

  private startDrag = (event: PointerEvent) => {
    this.dragged = false;
    const track = (event.target as Element).closest<HTMLElement>(".track");
    if (!track || event.button !== 0) return;
    cancelAnimationFrame(this.frame);
    const host = this.element.nativeElement;
    const start = this.from;
    const secondsPerPixel = SPAN / track.clientWidth;
    let speed = 0;
    let last = { x: event.clientX, at: event.timeStamp };
    const move = (e: PointerEvent) => {
      // Let go where the page didn't see it
      if (!(e.buttons & 1)) {
        end(e);
        return;
      }
      const distance = event.clientX - e.clientX;
      if (!this.dragged) {
        if (Math.abs(distance) < DRAG_PIXELS) return;
        this.dragged = true;
        // Not before, as a click would then no longer reach the programme.
        host.setPointerCapture(event.pointerId);
        host.classList.add("dragging");
      }
      const passed = e.timeStamp - last.at;
      if (passed > 0) speed = (last.x - e.clientX) / passed;
      last = { x: e.clientX, at: e.timeStamp };
      cancelAnimationFrame(this.frame);
      this.frame = requestAnimationFrame(() => this.show(start + distance * secondsPerPixel));
    };
    const end = (e: PointerEvent) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", end);
      window.removeEventListener("pointercancel", end);
      host.classList.remove("dragging");
      if (!this.dragged) return;
      // Held still before letting go
      if (e.timeStamp - last.at > 60) speed = 0;
      const target = start + (event.clientX - last.x + speed * FLICK_MS) * secondsPerPixel;
      this.glideTo(target);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", end);
    window.addEventListener("pointercancel", end);
  };

  /** Letting go after dragging isn't a click on a programme. */
  private ignoreDrag = (event: MouseEvent) => {
    if (!this.dragged) return;
    this.dragged = false;
    event.stopPropagation();
    event.preventDefault();
  };

  private reload() {
    this.request++;
    this.loadedFrom = Math.max(this.earliest, Math.floor((this.from - LOAD_BEFORE) / HALF_HOUR) * HALF_HOUR);
    this.loadedTo = this.from + SPAN + LOAD_AFTER;
    this.load(this.rows.map((x) => x.channel));
  }

  private async load(channels: Channel[]) {
    this.times = [];
    for (let time = this.loadedFrom; time < this.loadedTo; time += HALF_HOUR) {
      this.times.push({ label: formatClock(time), left: this.getPlace(time) });
    }
    if (channels.length === 0) return;
    const request = this.request;
    try {
      const rows = await invoke<TimelineRow[]>("get_timeline", {
        channelIds: channels.map((x) => x.id),
        from: Math.floor(this.loadedFrom),
        to: Math.ceil(this.loadedTo),
      });
      if (request !== this.request) return;
      channels.forEach((x) => this.programmes.set(x.id!, []));
      rows.forEach((x) => this.programmes.set(x.channel_id, x.programmes));
      this.rows.forEach((row) => (row.blocks = this.getBlocks(row.channel)));
    } catch (e) {
      this.error.handleError(e, "Failed to get the TV guide");
    }
  }

  private getBlocks(channel: Channel): Block[] {
    return (this.programmes.get(channel.id!) ?? []).map((programme) => ({
      ...programme,
      left: this.getPlace(programme.start),
      right: this.getPlace(programme.stop),
    }));
  }
}
