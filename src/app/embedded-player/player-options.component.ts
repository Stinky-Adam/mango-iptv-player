import { Component, EventEmitter, Input, Output } from "@angular/core";
import { MemoryService } from "../memory.service";
import { DEFAULT_OPTIONS, isAboutSubtitles, PlayerOptions, Shape } from "./player-settings";
import { ChannelVersion, PlayerService, PlayerSession } from "./player.service";
import { SleepTimerService } from "./sleep-timer.service";

type Slider = "brightness" | "contrast" | "saturation";

const SYNC_STEP = 0.1;
const SYNC_LIMIT = 5;

/** The settings menu of one video. */
@Component({
  selector: "app-player-options",
  templateUrl: "./player-options.component.html",
  styleUrl: "./player-options.component.css",
})
export class PlayerOptionsComponent {
  @Input({ required: true }) session!: PlayerSession;
  /** The speed of a live channel can't be changed: it would run out of video. */
  @Input() live = true;
  /** A speaker has the sound, which has a timing of its own and only one speed. */
  @Input() casting = false;
  /** Of the same channel. */
  @Input() versions: ChannelVersion[] = [];
  @Input() details = false;
  @Output() detailsChange = new EventEmitter<boolean>();
  @Output() switched = new EventEmitter<void>();
  /** The list of versions, instead of the settings. */
  choosingVersion = false;

  shapes: { value: Shape; name: string; hint: string }[] = [
    { value: "original", name: "Original", hint: "Show the whole picture in its own shape" },
    { value: "fill", name: "Fill", hint: "No black bars. Cuts off a bit of the edges" },
    { value: "stretch", name: "Stretch", hint: "No black bars. Everything looks a bit wider or taller" },
  ];
  sliders: { key: Slider; name: string }[] = [
    { key: "brightness", name: "Brightness" },
    { key: "contrast", name: "Contrast" },
    { key: "saturation", name: "Colour" },
  ];
  speeds = [0.75, 1, 1.25, 1.5, 2];
  sleepTimes = [0, 30, 60, 90, 120];

  constructor(
    public player: PlayerService,
    public sleep: SleepTimerService,
    private memory: MemoryService,
  ) {}

  get options(): PlayerOptions {
    return this.session.options;
  }

  /** What a new stream starts with. */
  private get normal(): PlayerOptions {
    return { ...DEFAULT_OPTIONS, shape: this.memory.Settings.picture_shape };
  }

  private get keys() {
    return (Object.keys(DEFAULT_OPTIONS) as (keyof PlayerOptions)[]).filter((key) => !isAboutSubtitles(key));
  }

  get changed(): boolean {
    return this.keys.some((key) => this.options[key] !== this.normal[key]);
  }

  get sync(): string {
    const delay = this.options.audiodelay;
    if (delay === 0) return "In step";
    return `${Math.abs(delay).toFixed(1)} s ${delay > 0 ? "later" : "earlier"}`;
  }

  change(options: Partial<PlayerOptions>) {
    this.player.setOptions(this.session, options);
  }

  onSlider(key: Slider, event: Event) {
    this.change({ [key]: (event.target as HTMLInputElement).valueAsNumber });
  }

  choose(version: ChannelVersion) {
    this.switched.emit();
    this.player.switchTo(this.session, version);
  }

  moveSound(direction: number) {
    const moved = Math.round((this.options.audiodelay + direction * SYNC_STEP) * 10) / 10;
    this.change({ audiodelay: Math.max(-SYNC_LIMIT, Math.min(SYNC_LIMIT, moved)) });
  }

  reset() {
    const { normal } = this;
    this.change(Object.fromEntries(this.keys.map((key) => [key, normal[key]])));
  }
}
