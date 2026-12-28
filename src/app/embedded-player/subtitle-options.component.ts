import { Component, Input } from "@angular/core";
import { DEFAULT_OPTIONS, isAboutSubtitles, PlayerOptions, SubtitleBackground, SubtitleColour } from "./player-settings";
import { PlayerService, PlayerSession } from "./player.service";

const TIMING_STEP = 0.25;
const TIMING_LIMIT = 30;

/** How subtitles look, in the subtitles menu of one video. */
@Component({
  selector: "app-subtitle-options",
  templateUrl: "./subtitle-options.component.html",
  styleUrl: "./player-options.component.css",
})
export class SubtitleOptionsComponent {
  @Input({ required: true }) session!: PlayerSession;

  /** Match `SubtitleColour` in src-tauri/src/embedded.rs */
  colours: { value: SubtitleColour; name: string; shown: string }[] = [
    { value: "white", name: "White", shown: "#ffffff" },
    { value: "yellow", name: "Yellow", shown: "#ffe04a" },
    { value: "green", name: "Green", shown: "#7df58f" },
    { value: "blue", name: "Light blue", shown: "#7fdcff" },
  ];
  backgrounds: { value: SubtitleBackground; name: string; hint: string }[] = [
    { value: "none", name: "None", hint: "Only a thin black edge around the letters" },
    { value: "shade", name: "Shade", hint: "The picture shows through a little" },
    { value: "black", name: "Black", hint: "The easiest to read" },
  ];

  constructor(private player: PlayerService) {}

  get options(): PlayerOptions {
    return this.session.options;
  }

  get size(): number {
    return Math.round(this.options.subtitlesize * 100);
  }

  get height(): string {
    const height = this.options.subtitleheight;
    return height === 0 ? "Bottom" : height === 100 ? "Top" : `${height}%`;
  }

  get timing(): string {
    const delay = this.options.subtitledelay;
    if (delay === 0) return "In step";
    return `${Math.abs(delay)} s ${delay > 0 ? "later" : "earlier"}`;
  }

  private get keys() {
    return (Object.keys(DEFAULT_OPTIONS) as (keyof PlayerOptions)[]).filter(isAboutSubtitles);
  }

  get changed(): boolean {
    return this.keys.some((key) => this.options[key] !== DEFAULT_OPTIONS[key]);
  }

  change(options: Partial<PlayerOptions>) {
    this.player.setOptions(this.session, options);
  }

  move(direction: number) {
    const moved = this.options.subtitledelay + direction * TIMING_STEP;
    this.change({ subtitledelay: Math.max(-TIMING_LIMIT, Math.min(TIMING_LIMIT, moved)) });
  }

  getNumber(event: Event): number {
    return (event.target as HTMLInputElement).valueAsNumber;
  }

  reset() {
    this.change(Object.fromEntries(this.keys.map((key) => [key, DEFAULT_OPTIONS[key]])));
  }
}
