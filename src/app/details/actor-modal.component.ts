import { Component, OnInit } from "@angular/core";
import { NgbActiveModal } from "@ng-bootstrap/ng-bootstrap";
import { invoke } from "@tauri-apps/api/core";
import { Channel } from "../models/channel";
import { Rating } from "../models/library";
import { MediaType } from "../models/mediaType";
import { getInitials, smallImage, splitYear } from "../names";
import { PosterService } from "../poster.service";
import { Actor } from "./cast.component";

interface Found {
  channel: Channel;
  title: string;
  about: string;
  image?: string;
  rating?: Rating;
}

/** What else in the playlists an actor is in. Closes with the one that was chosen. */
@Component({
  selector: "app-actor-modal",
  templateUrl: "./actor-modal.component.html",
  styleUrl: "./actor-modal.component.css",
})
export class ActorModalComponent implements OnInit {
  actor!: Actor;
  /** The film or show where the actor was clicked. Nothing in a search. */
  channel?: Channel;
  found: Found[] = [];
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

  async ngOnInit() {
    try {
      const { name, id } = this.actor;
      const channels = await invoke<Channel[]>("get_with_actor", { channel: this.channel ?? null, name, id });
      this.found = channels.map((channel) => {
        const { title, year } = splitYear(channel.name);
        const kind = channel.media_type === MediaType.serie ? "Series" : "Movie";
        return { channel, title, about: year ? `${kind} · ${year}` : kind, image: smallImage(channel.image || undefined) };
      });
      this.state = "done";
    } catch (e) {
      console.error(e);
      this.state = "failed";
    }
  }
}
