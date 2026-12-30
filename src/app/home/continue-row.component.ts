import { Component, EventEmitter, Input, OnChanges, OnDestroy, OnInit, Output } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { debounceTime, merge, Subscription } from "rxjs";
import { ChannelActionsService } from "../channel-actions.service";
import { ConfirmService } from "../confirm.service";
import { formatLength } from "../guide/guide.service";
import { MemoryService } from "../memory.service";
import { Channel } from "../models/channel";
import { MediaType } from "../models/mediaType";
import { smallImage, splitYear } from "../names";
import { PosterService } from "../poster.service";
import { getPercent, Progress, ProgressService } from "../progress.service";
import { formatEpisode } from "../saved/saved.service";

import { Suggestion } from "./greeting.component";

/** Matches `Unfinished` in src-tauri/src/progress.rs */
interface Unfinished {
  /** The film or show. */
  channel: Channel;
  /** What to play of a show. Nothing when the provider has to say which one is next. */
  episode: Channel | null;
  season: number;
  number: number;
  /** Nothing when the next episode wasn't started yet. */
  progress: Progress | null;
  /** Since 1970. */
  updated: number;
}

interface Item extends Unfinished {
  key: string;
  title: string;
  /** Such as "S01 E02". */
  code: string;
  left: string;
  percent: number;
  image?: string;
}

/** What was taken out of the row, and when that was last watched. Watching it again brings it back. */
const REMOVED_KEY = "continue-removed";
const RELOAD_AFTER_MS = 400;

/** The films or shows that were partly watched. Both when there is no section. */
@Component({
  selector: "app-continue-row",
  templateUrl: "./continue-row.component.html",
  styleUrl: "./continue-row.component.css",
})
export class ContinueRowComponent implements OnInit, OnChanges, OnDestroy {
  @Input() section?: MediaType;
  @Input({ required: true }) sourceIds: number[] = [];
  /** With the last one that was watched, if there is any. */
  @Output() loaded = new EventEmitter<Suggestion | undefined>();
  /** Opens its page. */
  @Output() open = new EventEmitter<Channel>();
  @Output() menu = new EventEmitter<{ event: MouseEvent; channel: Channel; episode?: Channel }>();
  items: Item[] = [];
  private request = 0;
  private subscription?: Subscription;

  constructor(
    public actions: ChannelActionsService,
    private confirm: ConfirmService,
    private memory: MemoryService,
    private posters: PosterService,
    private progress: ProgressService,
  ) {}

  ngOnInit() {
    this.subscription = merge(this.progress.changed, this.memory.Refresh)
      .pipe(debounceTime(RELOAD_AFTER_MS))
      .subscribe(() => this.load());
    this.subscription.add(
      this.actions.starred.subscribe(({ id, favorite }) => {
        for (const { channel } of this.items) if (channel.id === id) channel.favorite = favorite;
      }),
    );
  }

  ngOnChanges() {
    this.items = [];
    this.load();
  }

  ngOnDestroy() {
    this.request++;
    this.subscription?.unsubscribe();
  }

  play(item: Item) {
    const channel = item.channel.media_type === MediaType.serie ? item.episode : item.channel;
    if (channel) this.actions.play(channel);
    // Its page asks the provider for the episodes, and offers the next one.
    else this.open.emit(item.channel);
  }

  async remove(item: Item) {
    const sure = await this.confirm.ask({
      title: "Remove from Continue watching?",
      text: `This only hides "${item.title}" here. Your progress is kept, and it comes back when you watch it again. To start from the beginning instead, right-click it and choose "Reset progress".`,
      ok: "Remove",
      icon: "close",
      danger: false,
    });
    if (!sure) return;
    // What is long gone from the row doesn't have to be remembered for ever.
    const latest = Object.entries({ ...getRemoved(), [item.key]: item.updated }).sort((a, b) => b[1] - a[1]);
    localStorage.setItem(REMOVED_KEY, JSON.stringify(Object.fromEntries(latest.slice(0, 200))));
    this.items = this.items.filter((x) => x.key !== item.key);
  }

  private async load() {
    const request = ++this.request;
    try {
      const sections = this.section === undefined ? [MediaType.movie, MediaType.serie] : [this.section];
      const rows = await Promise.all(
        sections.map((mediaType) => invoke<Unfinished[]>("get_unfinished", { sourceIds: this.sourceIds, mediaType })),
      );
      if (request !== this.request) return;
      const found = rows.flat().sort((a, b) => b.updated - a.updated);
      const removed = getRemoved();
      const known = new Map(this.items.map((x) => [x.key, x.image]));
      this.items = found
        .map((x) => this.describe(x, known))
        .filter((x) => !(x.updated <= removed[x.key]));
      this.items.forEach((x) => this.findPoster(x));
    } catch (e) {
      // The rest of the page works without.
      console.error(e);
    }
    const [last] = this.items;
    if (request === this.request) this.loaded.emit(last && { title: last.title, open: () => this.open.emit(last.channel) });
  }

  private describe(item: Unfinished, known: Map<string, string | undefined>): Item {
    const { channel, episode, season, number, progress } = item;
    const show = channel.media_type === MediaType.serie;
    const key = `${channel.source_id}|${channel.media_type}|${channel.real_name ?? channel.name}`;
    return {
      ...item,
      key,
      title: splitYear(channel.name).title,
      code: show && (episode || progress) ? formatEpisode(season, number) : "",
      left: progress ? `${formatLength(progress.duration - progress.position)} left` : "Next episode",
      percent: progress ? getPercent(progress) : 0,
      image: (channel.edited ? undefined : known.get(key)) ?? (show && !channel.own_image ? undefined : smallImage(channel.image || undefined)),
    };
  }

  /** Playlists only have pictures of a show's episodes. */
  private async findPoster(item: Item) {
    if (item.image || item.channel.media_type !== MediaType.serie) return;
    item.image = (await this.posters.get(item.channel)) ?? smallImage(item.channel.image || undefined);
  }
}

function getRemoved(): Record<string, number> {
  try {
    return JSON.parse(localStorage.getItem(REMOVED_KEY) ?? "{}");
  } catch {
    return {};
  }
}
