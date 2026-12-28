import { Channel } from "./channel";

/** Matches `Category` in src-tauri/src/library.rs */
export interface Category {
  id: number;
  name: string;
  count: number;
}

/** Matches `Episode` in src-tauri/src/library.rs */
export interface Episode {
  channel: Channel;
  season: number;
  /** Seconds since 1970, for the ones watched lately. */
  last_watched?: number;
}

/** Matches `Details` in src-tauri/src/details.rs */
/** Matches `Rating` in details.rs */
export interface Rating {
  rating: string;
  from_imdb: boolean;
}

export interface Details {
  title: string;
  year?: string;
  description?: string;
  rating?: string;
  rating_from_imdb: boolean;
  minutes?: number;
  genres: string[];
  cast: string[];
  directors: string[];
  country?: string;
  awards?: string;
  poster?: string;
  background?: string;
  logo?: string;
  trailer?: string;
  imdb_id?: string;
  episodes: EpisodeDetails[];
}

export interface EpisodeDetails {
  season: number;
  episode: number;
  title?: string;
  description?: string;
  image?: string;
  released?: string;
}

/** Matches `Programme` in src-tauri/src/guide.rs. Times are seconds since 1970. */
export interface Programme {
  title: string;
  description: string;
  start: number;
  stop: number;
}

export interface NowPlaying {
  channel_id: number;
  now?: Programme;
  next?: Programme;
}

export interface Schedule {
  /** Whether the provider keeps what was on earlier. */
  archive: boolean;
  programmes: Programme[];
}

export interface TimelineRow {
  channel_id: number;
  programmes: Programme[];
}
