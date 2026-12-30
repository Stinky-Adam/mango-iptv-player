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
  /** Wide artwork that fades to black, with the title and a line about it. Before `channel`, which looks at it. */
  @Input() showcase = false;
  /** The title as a picture. Empty until it's there. */
  logo?: string;
  /** The title is in the artwork already. */
  titled = false;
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
    // With a name that the user chose, that one is shown.
    this.titled = false;
    this.logo = this.showcase && !channel.real_name ? "" : undefined;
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
      if (channel.about || year) this.tags = [channel.about ?? year!];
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
    if ((isShow || this.showcase) && !channel.own_image) this.image = undefined;
    // Outside Angular: with hundreds of covers, checking the whole page for each one freezes the app.
    this.zone.runOutsideAngular(() => {
      this.watcher = new IntersectionObserver(
        ([entry]) => {
          if (!entry.isIntersecting) return;
          this.watcher?.disconnect();
          this.posters.getRating(channel).then((rating) => this.update(channel, () => (this.rating = rating)));
          if (this.showcase) this.findArtwork(channel, still);
          else if ((isShow && !channel.own_image) || !still) this.findPoster(channel, still);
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

  private async findArtwork(channel: Channel, otherwise?: string) {
    const artwork = await this.posters.getArtwork(channel);
    if (artwork?.about) this.update(channel, () => (this.tags = [artwork.about!]));
    const picture = artwork?.picture ?? channel.wide;
    if (!channel.own_image) {
      if (!picture) this.findPoster(channel, otherwise);
      else {
        this.update(channel, () => {
          this.image = picture;
          this.titled = !!artwork?.picture && artwork.titled;
        });
      }
    }
    if (this.logo !== "") return;
    const address = artwork?.logo ?? channel.logo;
    const logo = address && (await this.posters.getLogo(address));
    this.update(channel, () => (this.logo = logo || undefined));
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
    this.image = undefined;
    this.titled = false;
    if ((film || this.showcase) && !this.askedPoster) this.findPoster(this.channel);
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
