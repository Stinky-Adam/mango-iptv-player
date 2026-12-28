import { Component, EventEmitter, Input, OnChanges, Output } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { ErrorService } from "../error.service";
import { SavedService } from "../saved/saved.service";
import { PlayerService, PlayerSession } from "./player.service";
import { formatTime } from "./player-settings";

type Edge = "start" | "end";

/** Seconds that have to stay. */
const MIN_LENGTH = 1;
/** While dragging, the picture follows this often. */
const FOLLOW_EVERY_MS = 150;

/** Instead of the timeline, while a recording is being trimmed. */
@Component({
  selector: "app-trim-bar",
  templateUrl: "./trim-bar.component.html",
  styleUrl: "./trim-bar.component.css",
})
export class TrimBarComponent implements OnChanges {
  @Input({ required: true }) session!: PlayerSession;
  @Input({ required: true }) position = 0;
  @Input({ required: true }) duration = 0;
  @Input({ required: true }) paused = false;
  @Output() cancel = new EventEmitter<void>();
  formatTime = formatTime;
  start = 0;
  /** Until it's moved, the end of the recording. */
  private chosenEnd?: number;
  dragging?: Edge;
  private lastPosition = 0;
  private followedAt = 0;

  constructor(
    public saved: SavedService,
    private player: PlayerService,
    private error: ErrorService,
  ) {}

  get end(): number {
    return this.chosenEnd ?? this.duration;
  }

  get changed(): boolean {
    return this.start > 0 || this.end < this.duration;
  }

  ngOnChanges() {
    // Stops where the trimmed recording will, but only when it plays past it.
    const passed = this.lastPosition < this.end && this.position >= this.end && this.position - this.lastPosition < 2;
    if (passed && !this.paused && !this.dragging && this.chosenEnd !== undefined) {
      this.pause();
      this.seek(this.end);
      return;
    }
    this.lastPosition = this.position;
  }

  percent(seconds: number): number {
    return this.duration > 0 ? (seconds / this.duration) * 100 : 0;
  }

  /** Drags an edge, or goes to where the bar was clicked. */
  press(event: PointerEvent, edge?: Edge) {
    if (event.button !== 0 || this.duration <= 0) return;
    event.stopPropagation();
    const bar = (event.currentTarget as Element).closest(".track")!;
    const target = event.currentTarget as HTMLElement;
    const getTime = (e: PointerEvent) => {
      const { left, width } = bar.getBoundingClientRect();
      return Math.max(0, Math.min(1, (e.clientX - left) / width)) * this.duration;
    };
    if (!edge) {
      this.seek(getTime(event));
      return;
    }
    this.dragging = edge;
    this.pause();
    target.setPointerCapture(event.pointerId);
    const move = (e: PointerEvent) => {
      const time = this.limit(edge, getTime(e));
      this.place(edge, time);
      if (Date.now() - this.followedAt < FOLLOW_EVERY_MS) return;
      this.followedAt = Date.now();
      this.seek(time);
    };
    const stop = () => {
      target.removeEventListener("pointermove", move);
      target.removeEventListener("pointerup", stop);
      target.removeEventListener("pointercancel", stop);
      this.dragging = undefined;
      this.settle(edge, edge === "start" ? this.start : this.end);
    };
    target.addEventListener("pointermove", move);
    target.addEventListener("pointerup", stop);
    target.addEventListener("pointercancel", stop);
  }

  onKey(event: KeyboardEvent, edge: Edge) {
    const step = event.key === "ArrowLeft" ? -1 : event.key === "ArrowRight" ? 1 : 0;
    if (step === 0) return;
    event.preventDefault();
    this.settle(edge, (edge === "start" ? this.start : this.end) + step);
  }

  /** The start can only be where the video can be cut, so it shows exactly what will be the first picture. */
  async settle(edge: Edge, time: number) {
    time = this.limit(edge, time);
    this.pause();
    if (edge === "end") {
      this.chosenEnd = time;
      this.seek(time);
      return;
    }
    const before = this.start;
    this.start = time;
    try {
      const cut = await invoke<number>("find_cut", { session: this.session.id, seconds: time });
      // From one second to the next, it would otherwise never get past such a place.
      this.start = this.limit("start", cut <= before && time > before && time - before <= 1 ? before : cut);
    } catch (e) {
      this.start = before;
      this.error.handleError(e, "The start couldn't be moved");
    }
  }

  save(replace: boolean) {
    this.saved.trim(this.session, this.start, this.end, replace);
  }

  private limit(edge: Edge, time: number): number {
    return edge === "start"
      ? Math.max(0, Math.min(time, this.end - MIN_LENGTH))
      : Math.min(this.duration, Math.max(time, this.start + MIN_LENGTH));
  }

  private place(edge: Edge, time: number) {
    if (edge === "start") this.start = time;
    else this.chosenEnd = time;
  }

  private seek(seconds: number) {
    this.lastPosition = seconds;
    this.player.send("seek_embedded", this.session, { seconds });
  }

  private pause() {
    this.player.set(this.session, { name: "pause", value: true });
  }
}
