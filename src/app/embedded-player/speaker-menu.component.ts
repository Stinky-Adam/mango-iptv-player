import { Component, EventEmitter, Input, OnInit, Output } from "@angular/core";
import { PlayerService, PlayerSession } from "./player.service";
import { Casting, Speaker, SpeakerService } from "./speaker.service";

/** Chooses a speaker for the sound of a video. */
@Component({
  selector: "app-speaker-menu",
  templateUrl: "./speaker-menu.component.html",
  styleUrls: ["./player-options.component.css", "./speaker-menu.component.css"],
})
export class SpeakerMenuComponent implements OnInit {
  @Input({ required: true }) session!: PlayerSession;
  /** What the speaker shows that it's playing. */
  @Input({ required: true }) title!: string;
  @Output() chosen = new EventEmitter<void>();

  adding = false;
  address = "";
  problem?: string;

  constructor(
    public speakers: SpeakerService,
    private player: PlayerService,
  ) {}

  ngOnInit() {
    if (!this.casting) this.speakers.search();
  }

  get casting(): Casting | undefined {
    return this.speakers.getFor(this.session);
  }

  get timing(): string {
    const shift = this.casting?.shift ?? 0;
    return shift === 0 ? "In step" : `${Math.abs(shift).toFixed(1)} s ${shift > 0 ? "later" : "earlier"}`;
  }

  choose(speaker: Speaker) {
    this.player.castSound(this.session, speaker, this.title);
    this.chosen.emit();
  }

  stop() {
    this.speakers.stop();
    this.chosen.emit();
  }

  async add() {
    this.problem = await this.speakers.add(this.address);
    if (this.problem) return;
    this.address = "";
    this.adding = false;
  }
}
