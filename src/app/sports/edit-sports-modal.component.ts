import { Component } from "@angular/core";
import { NgbActiveModal } from "@ng-bootstrap/ng-bootstrap";
import { Competition, FavoriteTeam, SportsService } from "./sports.service";

interface Area {
  name: string;
  competitions: Competition[];
}

interface TeamGroup {
  competition: Competition;
  teams: FavoriteTeam[];
}

/** Which competitions the Football Centre shows, and which teams are yours. It changes right behind it. */
@Component({
  selector: "app-edit-sports-modal",
  templateUrl: "./edit-sports-modal.component.html",
  styleUrl: "./edit-sports-modal.component.css",
})
export class EditSportsModalComponent {
  query = "";

  constructor(
    public activeModal: NgbActiveModal,
    public sports: SportsService,
  ) {}

  get areas(): Area[] {
    const areas = new Map<string, Competition[]>();
    for (const x of this.sports.competitions) areas.set(x.area, [...(areas.get(x.area) ?? []), x]);
    return [...areas].map(([name, competitions]) => ({ name, competitions }));
  }

  /** Every team once, with those that match what was typed. */
  get groups(): TeamGroup[] {
    // First those of a country's own league: the same teams are in the cups too.
    const place = (x: Competition) => (x.table && x.country ? 0 : 1);
    const words = simplify(this.query).split(" ");
    const seen = new Set<string>();
    return [...this.sports.shownCompetitions]
      .sort((a, b) => place(a) - place(b))
      .map((competition) => {
        const teams: FavoriteTeam[] = [];
        for (const match of this.sports.matches) {
          if (match.competition !== competition.id) continue;
          for (const { id, name, short, badge } of [match.home, match.away]) {
            // Without a badge it's "Winner of..." or the like.
            if (!badge || seen.has(id)) continue;
            seen.add(id);
            // The short name is often what people say, such as "Spurs".
            const names = simplify(`${name} ${short}`);
            if (words.every((x) => names.includes(x))) teams.push({ id, name, badge });
          }
        }
        return { competition, teams: teams.sort((a, b) => a.name.localeCompare(b.name)) };
      })
      .filter((x) => x.teams.length > 0);
  }
}

/** So "malmo" finds "Malmö", and "kobenhavn" finds "København". */
function simplify(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase().replace(/ø/g, "o").trim();
}
