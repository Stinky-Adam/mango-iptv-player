import { Component, OnInit } from "@angular/core";
import { NgbActiveModal } from "@ng-bootstrap/ng-bootstrap";
import { invoke } from "@tauri-apps/api/core";
import { Channel } from "../models/channel";
import { MediaType } from "../models/mediaType";
import { getInitials, smallImage, splitYear } from "../names";
import { PosterService } from "../poster.service";
import { Actor } from "./cast.component";

/** Matches `Person` in src-tauri/src/cast.rs */
interface Person {
  description: string | null;
  photo: string | null;
  born: string | null;
  died: string | null;
  birthplace: string | null;
}

interface Found {
  channel: Channel;
  title: string;
  year?: string;
  image?: string;
  rating?: string;
}

/** Who an actor is, and what else in the playlists they are in. Closes with the one that was chosen. */
@Component({
  selector: "app-actor-modal",
  templateUrl: "./actor-modal.component.html",
  styleUrl: "./actor-modal.component.css",
})
export class ActorModalComponent implements OnInit {
  actor!: Actor;
  /** The film or show where the actor was clicked. Nothing in a search. */
  channel?: Channel;
  /** Movies and series, without the empty ones. */
  rows: { name: string; items: Found[] }[] = [];
  person?: Person;
  /** All of the description, instead of the beginning. */
  all = false;
  state: "looking" | "done" | "failed" = "looking";
  getInitials = getInitials;

  constructor(
    public activeModal: NgbActiveModal,
    private posters: PosterService,
  ) {}

  /** Once it comes into view. Playlists only have pictures of a show's episodes. */
  complete(item: Found) {
    const { channel } = item;
    this.posters.getRating(channel).then((rating) => (item.rating = rating));
    if (channel.media_type === MediaType.serie || !item.image) this.findPoster(item);
  }

  private async findPoster(item: Found) {
    item.image = (await this.posters.get(item.channel)) ?? item.image;
  }

  /** Such as "Born 25 April 1940 (age 86) in New York". */
  get life(): string {
    const { born, died, birthplace } = this.person ?? {};
    const parts = [
      born && `Born ${formatDate(born)}${died ? "" : ` (age ${getAge(born)})`}`,
      died && `Died ${formatDate(died)}${born ? ` (age ${getAge(born, died)})` : ""}`,
      birthplace,
    ];
    return parts.filter(Boolean).join(" · ");
  }

  /** Such as "38 movies and 4 series". */
  get count(): string {
    return this.rows.map(({ name, items }) => `${items.length} ${items.length === 1 && name === "Movies" ? "movie" : name.toLowerCase()}`).join(" and ");
  }

  async ngOnInit() {
    const { name, id } = this.actor;
    // The rest is there without.
    invoke<Person | null>("get_person", { name, id })
      .then((person) => (this.person = person ?? undefined))
      .catch((e) => console.error(e));
    try {
      const channels = await invoke<Channel[]>("get_with_actor", { channel: this.channel ?? null, name, id });
      const found = channels.map((channel): Found => ({ channel, ...splitYear(channel.name), image: smallImage(channel.image || undefined) }));
      const isSeries = (x: Found) => x.channel.media_type === MediaType.serie;
      this.rows = [
        { name: "Movies", items: found.filter((x) => !isSeries(x)) },
        { name: "Series", items: found.filter(isSeries) },
      ].filter((x) => x.items.length > 0);
      this.state = "done";
    } catch (e) {
      console.error(e);
      this.state = "failed";
    }
  }
}

/** Dates come like 1940-04-25. */
function formatDate(date: string): string {
  return new Date(date).toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" });
}

function getAge(born: string, until = new Date().toISOString()): number {
  const years = parseInt(until, 10) - parseInt(born, 10);
  return until.slice(5, 10) < born.slice(5, 10) ? years - 1 : years;
}
