import { Component } from "@angular/core";
import { NgbActiveModal } from "@ng-bootstrap/ng-bootstrap";
import { Competition, FavoriteTeam, SportsService } from "./sports.service";

/** Of all their competitions together. */
const NATIONAL = "National teams";

interface TeamGroup {
  name: string;
  teams: FavoriteTeam[];
}

/** Which teams are your favourites, out of the leagues that are shown. */
@Component({
  selector: "app-teams-modal",
  templateUrl: "./teams-modal.component.html",
  styleUrl: "./teams-modal.component.css",
})
export class TeamsModalComponent {
  query = "";

  constructor(
    public activeModal: NgbActiveModal,
    public sports: SportsService,
  ) {}

  /** Every team once, with those that match what was typed. */
  get groups(): TeamGroup[] {
    const isNational = (x: Competition) => x.area === "International";
    // First England's leagues and the national teams, then the other leagues. The same teams are in the cups too, so those come last.
    const place = (x: Competition) => (isNational(x) ? 1 : !x.table || !x.country ? 3 : x.country === "England" ? 0 : 2);
    const words = simplify(this.query).split(" ");
    const seen = new Set<string>();
    const groups = new Map<string, FavoriteTeam[]>();
    for (const competition of [...this.sports.shownCompetitions].sort((a, b) => place(a) - place(b))) {
      const group = isNational(competition) ? NATIONAL : competition.name;
      const teams = groups.get(group) ?? [];
      groups.set(group, teams);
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
    }
    return [...groups]
      .map(([name, teams]) => ({ name, teams: teams.sort((a, b) => a.name.localeCompare(b.name)) }))
      .filter((x) => x.teams.length > 0);
  }
}

/** So "malmo" finds "Malmö", and "kobenhavn" finds "København". */
function simplify(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase().replace(/ø/g, "o").trim();
}
