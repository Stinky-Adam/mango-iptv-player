import { Component, ElementRef, EventEmitter, Input, OnDestroy, OnInit, Output } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { ChannelActionsService } from "../channel-actions.service";
import { Channel } from "../models/channel";
import { getInitials } from "../names";
import { ActorModalComponent } from "./actor-modal.component";

/** Matches `Actor` in src-tauri/src/cast.rs */
export interface Actor {
  id: number | null;
  name: string;
  character: string | null;
  photo: string | null;
}

/** The actors of a film or show, with their photos. */
@Component({
  selector: "app-cast",
  template: `
    <div class="heading">
      <h2>Cast</h2>
      @if (hasMore) {
        <button (click)="all = !all">{{ all ? "Show fewer" : "Show all " + actors.length }}</button>
      }
    </div>
    <ul [class.all]="all">
      @for (actor of actors; track actor.name) {
        <li>
          <button [title]="'What else ' + actor.name + ' is in'" (click)="show(actor)">
          <div class="photo">
            <span>{{ getInitials(actor.name) }}</span>
            @if (actor.photo) {
              <img [src]="actor.photo | picture" alt="" loading="lazy" draggable="false" (error)="actor.photo = null" />
            }
          </div>
          <strong>{{ actor.name }}</strong>
          @if (actor.character) {
            <small>{{ actor.character }}</small>
          }
          </button>
        </li>
      }
    </ul>
  `,
  styleUrl: "./cast.component.css",
})
export class CastComponent implements OnInit, OnDestroy {
  @Input({ required: true }) channel!: Channel;
  /** What is known already, shown until the photos are there. */
  @Input({ required: true }) names: string[] = [];
  /** Something else that an actor is in. */
  @Output() open = new EventEmitter<Channel>();
  actors: Actor[] = [];
  /** Otherwise only as many as fit next to each other. */
  all = false;
  getInitials = getInitials;
  private fits = 1;
  private observer = new ResizeObserver(() => this.count());

  constructor(
    private element: ElementRef<HTMLElement>,
    private actions: ChannelActionsService,
  ) {}

  async ngOnInit() {
    this.actors = this.names.map((name) => ({ id: null, name, character: null, photo: null }));
    this.observer.observe(this.element.nativeElement);
    try {
      const actors = await invoke<Actor[]>("get_cast", { channel: this.channel });
      if (actors.length > 0) this.actors = actors;
    } catch (e) {
      // The names are there without.
      console.error(e);
    }
  }

  ngOnDestroy() {
    this.observer.disconnect();
  }

  get hasMore(): boolean {
    return this.actors.length > this.fits;
  }

  show(actor: Actor) {
    const modal = this.actions.openModal(ActorModalComponent, "ActorModal", { backdrop: true, size: "lg", scrollable: true });
    Object.assign(modal.componentInstance, { actor, channel: this.channel });
    modal.result.then(
      (chosen: Channel | "close") => chosen !== "close" && this.open.emit(chosen),
      () => {},
    );
  }

  private count() {
    const list = this.element.nativeElement.querySelector("ul")!;
    this.fits = getComputedStyle(list).gridTemplateColumns.split(" ").length;
  }
}
