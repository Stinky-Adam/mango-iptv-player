import { AfterViewInit, Component, ElementRef, EventEmitter, Input, OnDestroy, OnInit, Output, ViewChild } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { open as openLink } from "@tauri-apps/plugin-shell";
import { Subscription } from "rxjs";
import { ChannelActionsService } from "../channel-actions.service";
import { ErrorService } from "../error.service";
import { Channel } from "../models/channel";
import { Age, Details, Episode, EpisodeDetails } from "../models/library";
import { MediaType } from "../models/mediaType";
import { ChannelVersion } from "../embedded-player/player.service";
import { GlowService } from "./glow.service";
import { VpnService } from "../vpn/vpn.service";
import { ProgressService } from "../progress.service";
import { getSeasonName } from "../reset-modal/reset-modal.component";
import { NewDownload, formatEpisode, SavedFile, SavedService } from "../saved/saved.service";
import { getEpisodeTitle, largeImage, smallImage, splitYear } from "../names";

interface ListedEpisode extends Episode {
  number: number;
  title: string;
  info?: EpisodeDetails;
}

/** The page of a film or show. */
@Component({
  selector: "app-details",
  templateUrl: "./details.component.html",
  styleUrl: "./details.component.css",
})
export class DetailsComponent implements OnInit, AfterViewInit, OnDestroy {
  @Input({ required: true }) channel!: Channel;
  @Output() back = new EventEmitter<void>();
  /** Another film or show. */
  @Output() open = new EventEmitter<Channel>();
  @Output() menu = new EventEmitter<{ event: MouseEvent; channel: Channel }>();
  title = "";
  year?: string;
  poster?: string;
  details?: Details;
  /** Set once the picture has loaded, so it fades in. */
  background?: string;
  logo?: string;
  loading = true;
  episodes: ListedEpisode[] = [];
  seasons: number[] = [];
  season?: number;
  loadingEpisodes = false;
  /** The same film elsewhere in the playlists. */
  sources: ChannelVersion[] = [];
  @ViewChild("hero") private hero!: ElementRef<HTMLElement>;
  /** The text below the title. */
  @ViewChild("words") private words!: ElementRef<HTMLElement>;
  /** The picture ends where that starts, however long it is. */
  private measure = new ResizeObserver(([{ contentRect }]) => this.hero.nativeElement.style.setProperty("--words", contentRect.height + "px"));
  private watching?: Subscription;
  private closed = false;

  constructor(
    public actions: ChannelActionsService,
    public saved: SavedService,
    public progress: ProgressService,
    private error: ErrorService,
    private glow: GlowService,
    private vpn: VpnService,
  ) {}

  ngOnInit() {
    // So the button offers that one the next time.
    this.watching = this.actions.watched.subscribe((channel) => {
      const episode = this.episodes.find((x) => x.channel.id === channel.id);
      if (episode) episode.last_watched = Date.now() / 1000;
    });
    this.watching.add(this.actions.edited.subscribe((channel) => channel === this.channel && this.startAgain()));
    this.describe();
    if (this.show) this.loadEpisodes();
    else {
      this.progress.load([this.channel]);
      this.findSources();
    }
  }

  private async findSources() {
    try {
      this.sources = await invoke<ChannelVersion[]>("get_film_versions", { channel: this.channel });
    } catch (e) {
      // The page works without.
      console.error(e);
    }
  }

  /** The user may have said that it's another title. */
  private startAgain() {
    this.details = this.poster = this.background = this.logo = undefined;
    this.loading = true;
    this.describe();
  }

  private describe() {
    const { title, year } = splitYear(this.channel.name);
    this.title = title;
    this.year = year;
    // For shows this is a picture of an episode, so only used when there is nothing better.
    if (!this.show || this.channel.own_image) this.poster = largeImage(this.channel.image || undefined);
    this.loadDetails();
  }

  ngAfterViewInit() {
    this.measure.observe(this.words.nativeElement);
  }

  ngOnDestroy() {
    this.closed = true;
    this.measure.disconnect();
    this.watching?.unsubscribe();
    this.glow.reset();
  }

  get show() {
    return this.channel.media_type === MediaType.serie;
  }

  get length(): string | undefined {
    const minutes = this.details?.minutes;
    if (!minutes) return undefined;
    const hours = Math.floor(minutes / 60);
    return hours ? `${hours}h ${minutes % 60}m` : `${minutes}m`;
  }

  get facts(): { name: string; value: string }[] {
    const { directors = [], country } = this.details ?? {};
    return [
      { name: directors.length > 1 ? "Directors" : "Director", value: directors.join(", ") },
      { name: "Country", value: country ?? "" },
    ].filter((x) => x.value);
  }

  get shownEpisodes(): ListedEpisode[] {
    return this.episodes.filter((x) => x.season === this.season);
  }

  /** The furthest one that was watched, or what comes after it, like `find_next` in progress.rs. Of something new, the first. */
  get upNext(): ListedEpisode | undefined {
    let times = this.episodes.map((x) => this.progress.get(x.channel)?.updated ?? 0);
    // In a separate window it isn't known how far things were watched.
    if (!times.some((x) => x)) times = this.episodes.map((x) => x.last_watched ?? 0);
    const furthest = times.reduce((last, time, place) => (time ? place : last), -1);
    if (furthest < 0) return this.episodes.find((x) => x.season > 0) ?? this.episodes[0];
    const goOn = (place: number) => this.episodes[this.progress.get(this.episodes[place].channel)?.finished ? place + 1 : place];
    // After the last one, someone may be watching it all again.
    const latest = times.indexOf(Math.max(...times));
    return goOn(furthest) ?? goOn(latest) ?? this.episodes[latest];
  }

  /** Whether there is something to forget. Not while it plays, as that remembers it again. */
  get canReset(): boolean {
    const watched = this.show ? this.episodes.map((x) => x.channel) : [this.channel];
    return watched.some((x) => this.progress.get(x)) && !watched.some((x) => this.actions.isPlaying(x));
  }

  /** What the big button plays. */
  get main(): Channel | undefined {
    return this.show ? this.upNext?.channel : this.channel;
  }

  getCode(episode: ListedEpisode): string {
    return formatEpisode(episode.season, episode.number);
  }

  getSeasonName(season: number): string {
    return getSeasonName(season);
  }

  // Downloads

  /** Of something that is downloaded or will be. Not when that failed, so it can be tried again. */
  getFile(channel: Channel): SavedFile | undefined {
    const file = this.saved.find(channel);
    return file?.problem ? undefined : file;
  }

  chooseDownloads() {
    const seasons = this.seasons.map((season) => ({
      name: this.getSeasonName(season),
      open: season === this.season,
      episodes: this.episodes
        .filter((x) => x.season === season)
        .map((x) => ({ number: x.number, title: x.title, download: this.getDownload(x) })),
    }));
    this.actions.chooseDownloads(seasons, this.title, this.channel.name ?? this.title);
  }

  downloadEpisode(episode: ListedEpisode) {
    this.actions.download([this.getDownload(episode)], `${this.title} ${this.getCode(episode)}`);
  }

  private getDownload({ channel, title }: ListedEpisode): NewDownload {
    return { channel, title };
  }

  getEpisodeImage(episode: ListedEpisode): string | undefined {
    return episode.info?.image ?? smallImage(episode.channel.image || undefined);
  }

  /** Not every episode has the picture it should have. */
  usePoster(event: Event) {
    const image = event.target as HTMLImageElement;
    const poster = smallImage(this.channel.image || undefined);
    if (poster && image.src !== poster) image.src = poster;
    else image.hidden = true;
  }

  async play(channel: Channel, fromStart = false) {
    await this.actions.play(channel, { fromStart });
  }

  openVideo(id: string) {
    openLink(`https://www.youtube.com/watch?v=${id}`);
  }

  private async loadDetails() {
    try {
      this.details = await invoke<Details>("get_details", { channel: this.channel });
      this.year = this.details.year ?? this.year;
      this.poster ??= this.details.poster;
      this.preload(this.details.background, (image) => (this.background = image));
      this.preload(this.details.logo, (image) => (this.logo = image));
      this.describeEpisodes();
    } catch (e) {
      // The rest of the page works without.
      console.error(e);
    }
    this.poster ??= largeImage(this.channel.image || undefined);
    this.loading = false;
    if (!this.closed) this.glow.match([this.details?.background, this.poster]);
  }

  private preload(url: string | undefined, show: (url: string) => void) {
    if (!url) return;
    const image = new Image();
    image.onload = () => show(url);
    image.src = this.vpn.getPicture(url);
  }

  private async loadEpisodes() {
    this.loadingEpisodes = true;
    try {
      const episodes = await invoke<Episode[]>("get_show_episodes", { show: this.channel });
      this.episodes = episodes.map((x) => ({
        ...x,
        number: x.channel.episode_num ?? 0,
        title: "",
      }));
      this.seasons = [...new Set(this.episodes.map((x) => x.season))];
      await this.progress.load(this.episodes.map((x) => x.channel));
      this.season = this.upNext?.season;
      this.describeEpisodes();
    } catch (e) {
      this.error.handleError(e, "Failed to get the episodes");
    }
    this.loadingEpisodes = false;
  }

  private describeEpisodes() {
    const known = new Map(this.details?.episodes.map((x) => [`${x.season}-${x.episode}`, x]));
    for (const episode of this.episodes) {
      episode.info = known.get(`${episode.season}-${episode.number}`);
      episode.title = episode.info?.title ?? this.getOwnTitle(episode);
    }
  }

  /** What comes after "S01 E02" in the name, if anything. */
  private getOwnTitle({ channel, number }: ListedEpisode): string {
    return getEpisodeTitle(channel.name) || `Episode ${number}`;
  }
}
