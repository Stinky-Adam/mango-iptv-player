import { Component } from "@angular/core";
import { NgbActiveModal } from "@ng-bootstrap/ng-bootstrap";
import { Competition, SportsService } from "./sports.service";

interface Area {
  name: string;
  competitions: Competition[];
}

/** Which competitions the Football Centre shows. It changes right behind it. */
@Component({
  selector: "app-edit-sports-modal",
  templateUrl: "./edit-sports-modal.component.html",
  styleUrl: "./edit-sports-modal.component.css",
})
export class EditSportsModalComponent {
  constructor(
    public activeModal: NgbActiveModal,
    public sports: SportsService,
  ) {}

  get areas(): Area[] {
    const areas = new Map<string, Competition[]>();
    for (const x of this.sports.competitions) areas.set(x.area, [...(areas.get(x.area) ?? []), x]);
    return [...areas].map(([name, competitions]) => ({ name, competitions }));
  }
}
