import { Channel } from "./channel";

/** Matches `Category` in src-tauri/src/library.rs */
export interface Category {
  /** Only known when it was opened from the hidden ones. */
  hidden?: boolean;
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
/** Matches `Artwork` in src-tauri/src/artwork.rs. */
export interface Artwork {
  picture: string | null;
  /** The title is part of the picture. */
  titled: boolean;
  logo: string | null;
  /** Such as "2026 · Drama". */
  about: string | null;
}

export interface Rating {
  rating: string;
  from_imdb: boolean;
}

/** Matches `Age` in src-tauri/src/age.rs */
export interface Age {
  /** Such as "15" or "PG-13". */
  label: string;
  country?: "UK" | "US";
}

export interface Details {
  title: string;
  year?: string;
  description?: string;
  rating?: string;
  rating_from_imdb: boolean;
  age?: Age;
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
  programmes: Programme[];
}

/** Where the live channels of a playlist get their guide. */
export interface GuideInfo {
  /** How many get it from the provider. */
  own: number;
  /** And from the guides that were added. */
  added: number;
  total: number;
  guides: AddedGuide[];
}

export interface AddedGuide {
  key: number;
  name: string;
  address: string;
  /** How many channels of the playlist get their guide from it. */
  used: number;
  /** How many channels are in it. */
  channels: number;
}

export interface TimelineRow {
  channel_id: number;
  programmes: Programme[];
}
