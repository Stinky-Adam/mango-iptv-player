import { Component } from "@angular/core";
import { NgbActiveModal } from "@ng-bootstrap/ng-bootstrap";
import { splitYear } from "../names";
import { Part, Resettable } from "../progress.service";
import { formatEpisode } from "../saved/saved.service";

export function getSeasonName(season: number): string {
  if (season < 0) return "Other";
  return season === 0 ? "Specials" : `Season ${season}`;
}

interface Choice {
  name: string;
  detail: string;
  part: Part;
}

/** What to forget of a show: an episode, its season or everything. Closes with a `Part`. */
@Component({
  selector: "app-reset-modal",
  templateUrl: "./reset-modal.component.html",
  styleUrls: ["../confirm-modal/confirm-modal.component.css", "./reset-modal.component.css"],
})
export class ResetModalComponent {
  title = "";
  choices: Choice[] = [];

  constructor(public activeModal: NgbActiveModal) {}

  set resettable({ show, season, episode, in_season, in_show }: Resettable) {
    this.title = splitYear(show.name).title;
    const watched = (count: number) => `${count} ${count === 1 ? "episode" : "episodes"} watched`;
    if (episode !== null) this.choices.push({ name: "Only this episode", detail: formatEpisode(season, episode), part: { season, episode } });
    if (in_season > 0) this.choices.push({ name: `All of ${getSeasonName(season)}`, detail: watched(in_season), part: { season } });
    this.choices.push({ name: "The whole series", detail: watched(in_show), part: {} });
  }
}
