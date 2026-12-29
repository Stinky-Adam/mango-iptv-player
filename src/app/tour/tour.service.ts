import { Injectable } from "@angular/core";
import { Router } from "@angular/router";
import { Subject } from "rxjs";
import { PlayerService } from "../embedded-player/player.service";
import { MemoryService } from "../memory.service";

export type TourPage = "home" | "live";

export interface TourStep {
  /** What it points at: everything with this in `data-tour`. */
  target: string;
  page: TourPage;
  title: string;
  text: string;
}

export const TOUR: TourStep[] = [
  {
    target: "menu",
    page: "home",
    title: "Everything starts here",
    text: "Live TV, movies and series each have their own page. Home shows a bit of everything.",
  },
  {
    target: "search",
    page: "home",
    title: "Find anything",
    text: "Type a channel, movie, series or actor. Or click the microphone and just say it.",
  },
  {
    target: "view",
    page: "live",
    title: "The TV guide, or boxes",
    text: "The guide shows what's on now and next. Prefer boxes? Switch here, and the app remembers it.",
  },
  {
    target: "favourites",
    page: "home",
    title: "Keep your favourites close",
    text: "Click the star on any channel, movie or series, and you'll find it here.",
  },
  {
    target: "vpn",
    page: "home",
    title: "Use your own VPN",
    text: "Have one? Add its file here. Only this app uses it, and it's fine to leave it out.",
  },
  {
    target: "settings",
    page: "home",
    title: "Make it yours",
    text: "Add a TV guide, change the Home page, or see this tour again.",
  },
];

const SEEN_KEY = "tour-seen";

/** A short look around for someone new, after adding the first playlist. It can be seen again from the settings. */
@Injectable({ providedIn: "root" })
export class TourService {
  /** The page that has to be open for what is explained. */
  readonly asked = new Subject<TourPage>();
  /** Which step it's at. */
  index?: number;
  private waiting = false;

  constructor(
    private memory: MemoryService,
    private player: PlayerService,
    private router: Router,
  ) {}

  get step(): TourStep | undefined {
    return this.index === undefined ? undefined : TOUR[this.index];
  }

  /** While a pop-up or a whole video is in front of the page. */
  get paused(): boolean {
    return !!this.memory.ModalRef || (this.player.sessions.length > 0 && !this.player.mini && !this.player.pip);
  }

  /** For someone new: it starts once the main page is there. */
  offer() {
    this.waiting = localStorage.getItem(SEEN_KEY) === null;
  }

  async replay() {
    this.waiting = true;
    await this.router.navigateByUrl("/");
  }

  /** Called by the main page when it's ready. */
  startIfAsked() {
    if (!this.waiting) return;
    this.waiting = false;
    localStorage.setItem(SEEN_KEY, "true");
    this.go(0);
  }

  next() {
    if (this.index === undefined) return;
    if (this.index + 1 < TOUR.length) this.go(this.index + 1);
    else this.finish();
  }

  back() {
    if (this.index) this.go(this.index - 1);
  }

  /** At the end, or when it's skipped. */
  finish() {
    this.stop();
    this.asked.next("home");
  }

  /** When something else is chosen, such as from the menu of the Mac. */
  stop() {
    this.index = undefined;
  }

  private go(index: number) {
    this.index = index;
    this.asked.next(TOUR[index].page);
  }
}
