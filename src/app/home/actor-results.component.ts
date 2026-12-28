import { Component, EventEmitter, Input, OnChanges, OnDestroy, OnInit, Output, SimpleChanges } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { Subscription } from "rxjs";
import { ChannelActionsService } from "../channel-actions.service";
import { ActorModalComponent } from "../details/actor-modal.component";
import { Actor } from "../details/cast.component";
import { MemoryService } from "../memory.service";
import { Channel } from "../models/channel";
import { MediaType } from "../models/mediaType";
import { getInitials } from "../names";
import { ProgressService } from "../progress.service";

/** Matches `FoundActor` in src-tauri/src/cast.rs */
interface FoundActor extends Actor {
  /** Films and shows from the playlists. */
  channels: Channel[];
}

export type ActorSearch = "looking" | "found" | "none";

/** Shorter names give too many people. Matches MIN_QUERY in src-tauri/src/cast.rs */
export const MIN_ACTOR_QUERY = 3;
/** Longer than for titles, as this asks a website. */
const SEARCH_AFTER_MS = 500;

/** What the actors with the name that is searched for are in: films on the page with films, shows on the one with series. Both when there is no section. */
@Component({
  selector: "app-actor-results",
  templateUrl: "./actor-results.component.html",
  styleUrl: "./actor-results.component.css",
})
export class ActorResultsComponent implements OnInit, OnChanges, OnDestroy {
  @Input({ required: true }) query = "";
  @Input() section?: MediaType;
  @Output() open = new EventEmitter<Channel>();
  @Output() menu = new EventEmitter<{ event: MouseEvent; channel: Channel }>();
  @Output() state = new EventEmitter<ActorSearch>();
  actors: FoundActor[] = [];
  chosen?: FoundActor;
  /** What the chosen one is in, of this section. */
  channels: Channel[] = [];
  getInitials = getInitials;
  private timer?: ReturnType<typeof setTimeout>;
  private request = 0;
  private subscription?: Subscription;

  constructor(
    private actions: ChannelActionsService,
    private memory: MemoryService,
    private progress: ProgressService,
  ) {}

  ngOnInit() {
    // Everything has another number after a refresh.
    this.subscription = this.memory.Refresh.subscribe(() => this.look());
  }

  ngOnChanges(changes: SimpleChanges) {
    if (changes["query"]) {
      this.request++;
      clearTimeout(this.timer);
      this.timer = setTimeout(() => this.look(), SEARCH_AFTER_MS);
    } else {
      // Not during this check of the page, which it changes.
      setTimeout(() => this.show(this.actors));
    }
  }

  ngOnDestroy() {
    this.request++;
    clearTimeout(this.timer);
    this.subscription?.unsubscribe();
  }

  get heading(): string {
    if (this.section === undefined) return `With ${this.chosen?.name}`;
    return `${this.section === MediaType.serie ? "Series" : "Movies"} with ${this.chosen?.name}`;
  }

  describe(actor: FoundActor): string {
    const series = actor.channels.filter((x) => x.media_type === MediaType.serie).length;
    const films = actor.channels.length - series;
    return [films && `${films} ${films === 1 ? "movie" : "movies"}`, series && `${series} series`].filter(Boolean).join(" · ");
  }

  choose(actor: FoundActor) {
    this.chosen = actor;
    this.channels = this.getOwn(actor);
    this.progress.load(this.channels);
  }

  /** Films and series together. */
  showAll(actor: FoundActor) {
    const modal = this.actions.openModal(ActorModalComponent, "ActorModal", { backdrop: true, size: "lg", scrollable: true });
    modal.componentInstance.actor = actor;
    modal.result.then(
      (channel: Channel | "close") => channel !== "close" && this.open.emit(channel),
      () => {},
    );
  }

  private getOwn(actor: FoundActor): Channel[] {
    return actor.channels.filter((x) => this.section === undefined || x.media_type === this.section);
  }

  private async look() {
    const request = ++this.request;
    let actors: FoundActor[] = [];
    try {
      actors = await invoke<FoundActor[]>("search_actors", { query: this.query });
    } catch (e) {
      // Without internet, for example. The titles are found without.
      console.error(e);
    }
    if (request === this.request) this.show(actors);
  }

  private show(actors: FoundActor[]) {
    this.actors = actors;
    this.chosen = undefined;
    this.channels = [];
    // The first one has the best name, but may only be in the other kind.
    const first = actors.find((x) => this.getOwn(x).length > 0) ?? actors[0];
    if (first) this.choose(first);
    this.state.emit(first ? "found" : "none");
  }
}
