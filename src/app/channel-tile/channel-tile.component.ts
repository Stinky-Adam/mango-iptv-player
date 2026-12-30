import { ChangeDetectorRef, Component, ElementRef, EventEmitter, Input, NgZone, OnDestroy, Output } from "@angular/core";
import { Subscription } from "rxjs";
import { ChannelActionsService } from "../channel-actions.service";
import { CatchUpService } from "../guide/catch-up.service";
import { formatClock, formatShortClock, GuideService } from "../guide/guide.service";
import { Channel } from "../models/channel";
import { Rating } from "../models/library";
import { MediaType } from "../models/mediaType";
import { PosterService } from "../poster.service";
import { ProgressService } from "../progress.service";
import { cleanCategory, describeChannel, getShortName, smallImage, splitYear } from "../names";

/** A channel, film, show or category in the list. */
@Component({
  selector: "app-channel-tile",
  templateUrl: "./channel-tile.component.html",
  styleUrl: "./channel-tile.component.css",
})
export class ChannelTileComponent implements OnDestroy {
  channel!: Channel;
  name = "";
  /** What is on, when the channel is named after it. */
  event?: string;
  idle = false;
  tags: string[] = [];
  /** "UHD" or "4K" */
  ultra?: string;
  shortName = "";
  image?: string;
  rating?: Rating;
  formatClock = formatClock;
  private readonly starred: Subscription;
  private watcher?: IntersectionObserver;
  /** So a poster that can't be shown isn't asked for again. */
  private askedPoster = false;
  private closed = false;
  /** Artwork to show instead of the cover. */
  @Input() wide?: string;
  /** The line below the name, instead of the year. The name then has one line too, with letters that are small enough. */
  @Input() about?: string;
  /** For categories. */
  @Input() count?: number;
  /** A click hides the category, or shows it again. */
  @Input() hiding = false;
  /** Has a button to show it again, in the list of hidden ones. */
  @Input() restorable = false;
  @Output() restore = new EventEmitter<Channel>();
  @Output() open = new EventEmitter<Channel>();
  @Output() guide = new EventEmitter<Channel>();
  @Output() menu = new EventEmitter<MouseEvent>();

  constructor(
    public actions: ChannelActionsService,
    public guides: GuideService,
    public progress: ProgressService,
    public catchUp: CatchUpService,
    private posters: PosterService,
    private element: ElementRef<HTMLElement>,
    private changes: ChangeDetectorRef,
    private zone: NgZone,
  ) {
    // The same one can be in two lists, such as what is popular and all movies.
    this.starred = this.actions.starred.subscribe(({ id, favorite }) => {
      if (!this.group && this.channel.id === id) this.channel.favorite = favorite;
    });
  }

  ngOnDestroy() {
    this.closed = true;
    this.starred.unsubscribe();
    this.watcher?.disconnect();
  }

  @Input({ required: true, alias: "channel" }) set setChannel(channel: Channel) {
    this.channel = channel;
    this.image = smallImage(channel.image || undefined);
    this.event = undefined;
    this.idle = false;
    this.tags = [];
    this.ultra = undefined;
    this.rating = undefined;
    this.askedPoster = false;
    if (this.live) {
      const { title, event, idle, tags, ultra } = describeChannel(channel.name);
      this.name = title;
      this.event = event;
      this.idle = idle;
      this.tags = tags;
      this.ultra = ultra;
    } else if (this.group) this.name = cleanCategory(channel.name!).replace(/\s*\|\s*/g, " ");
    else {
      const { title, year } = splitYear(channel.name);
      this.name = title;
      if (year) this.tags = [year];
    }
    this.shortName = getShortName(this.name);
    this.watcher?.disconnect();
    // Episodes have a rating of their own, which isn't known.
    if (!this.live && !this.group && !channel.series_id) this.completeCover(channel);
  }

  get live() {
    return this.channel.media_type === MediaType.livestream;
  }

  get group() {
    return this.channel.media_type === MediaType.group;
  }

  get now() {
    return this.guides.get(this.channel)?.now;
  }

  get upNext(): string {
    const next = this.guides.get(this.channel)?.next;
    return next ? `Up Next - ${formatShortClock(next.start)}: ${next.title}` : "";
  }

  get playing() {
    return !this.group && this.actions.isPlaying(this.channel);
  }

  /** Once it comes into view. Until then a show has its name instead of a poster. */
  private completeCover(channel: Channel) {
    const isShow = channel.media_type === MediaType.serie;
    const still = this.image;
    if (isShow && !channel.own_image) this.image = undefined;
    // Outside Angular: with hundreds of covers, checking the whole page for each one freezes the app.
    this.zone.runOutsideAngular(() => {
      this.watcher = new IntersectionObserver(
        ([entry]) => {
          if (!entry.isIntersecting) return;
          this.watcher?.disconnect();
          this.posters.getRating(channel).then((rating) => this.update(channel, () => (this.rating = rating)));
          if (!this.wide && ((isShow && !channel.own_image) || !still)) this.findPoster(channel, still);
        },
        { root: null, rootMargin: "300px" },
      );
      this.watcher.observe(this.element.nativeElement);
    });
  }

  private async findPoster(channel: Channel, otherwise?: string) {
    this.askedPoster = true;
    const poster = await this.posters.get(channel);
    this.update(channel, () => (this.image = poster ?? otherwise));
  }

  /** Only draws this tile again. */
  private update(channel: Channel, change: () => void) {
    if (this.closed || this.channel !== channel) return;
    change();
    this.changes.detectChanges();
  }

  /** The address doesn't work. */
  replaceImage() {
    const film = this.channel.media_type === MediaType.movie && !this.channel.series_id;
    if (this.wide) {
      // Then the cover, which wasn't looked for yet.
      this.wide = undefined;
      if (!this.image) this.findPoster(this.channel, smallImage(this.channel.image || undefined));
    } else {
      this.image = undefined;
      if (film && !this.askedPoster) this.findPoster(this.channel);
    }
    // A cover that was put in by `update` tells it outside Angular, so nothing else draws this again.
    this.changes.detectChanges();
  }

  showAgain = () => this.restore.emit(this.channel);
  toggleFavorite = () => this.actions.toggleFavorite(this.channel);
  showGuide = () => {
    this.catchUp.shown = undefined;
    this.guide.emit(this.channel);
  };
  showCatchUp = () => {
    this.catchUp.show(this.channel);
    this.guide.emit(this.channel);
  };

  /** The buttons on the tile do something else. */
  press(event: MouseEvent, action: () => void) {
    event.stopPropagation();
    // The second click of a double one could be on the next channel, when this one has just left the list.
    if (event.detail < 2) action();
  }
}
