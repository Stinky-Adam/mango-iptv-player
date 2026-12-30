import { SortType } from "./sortType";
import { ViewMode } from "./viewMode";

/** As `start_section`: whatever was open when the app closed. */
export const LAST_PAGE = 255;

/** On the home page, at first in this order. Each can be moved and turned off. */
export const HOME_ROWS = [
  { id: "greeting", name: "Greeting", about: "Says hello, with what's new and what's coming up" },
  { id: "sports", name: "Football Centre", about: "Opens football fixtures, with the channels that show them" },
  { id: "continue", name: "Continue watching", about: "Movies and episodes you haven't finished" },
  { id: "favorites", name: "Favourited TV Channels", about: "With what's on now" },
  { id: "recent", name: "Recently Viewed TV Channels", about: "The last ones you opened" },
  { id: "popular-movies", name: "Popular movies", about: "What people everywhere are watching right now" },
  { id: "added-movies", name: "Recently added movies", about: "The newest ones from your provider" },
  { id: "popular-series", name: "Popular series", about: "What people everywhere are watching right now" },
  { id: "added-series", name: "Recently added series", about: "The newest ones from your provider" },
] as const;

export type HomeRow = (typeof HOME_ROWS)[number]["id"];

/** Matches `Settings` in src-tauri/src/types.rs. Null is a choice of its own. */
export class Settings {
  recording_path?: string | null;
  use_stream_caching = true;
  start_close_to_live = true;
  mpv_params?: string | null;
  default_view: number = ViewMode.All;
  volume = 100;
  refresh_on_start = false;
  restream_port = 3000;
  enable_tray_icon = true;
  zoom = 100;
  default_sort: number = SortType.provider;
  enable_hwdec = true;
  always_ask_save = false;
  enable_gpu = false;
  embedded_player = true;
  /** The section that the app opens with. Null is the home page. */
  start_section: number | null = null;
  resume_channel = false;
  /** How old playlists may get, in hours. 0 is every time the app opens, null is never. */
  refresh_hours: number | null = null;
  open_fullscreen = false;
  picture_shape: "original" | "fill" | "stretch" = "original";
  /** Null is the volume of last time. */
  start_volume: number | null = null;
  audio_language: string | null = null;
  /** "no" keeps them off. */
  subtitle_language: string | null = null;
  /** Null is the same as everywhere else. */
  favorites_sort: number | null = null;
  /** Null is a folder in the one for recordings. */
  download_path: string | null = null;
  /** Offers to skip intros, and the next episode at the credits. */
  skip_buttons = true;
  /** What plays goes on in a small window when the app is minimised. */
  pip_on_minimise = true;
  /** The `HomeRow`s that are turned off, with commas in between. */
  home_hidden: string | null = null;
  /** All of them in the order that was chosen, with commas in between. Null is the normal order. */
  home_order: string | null = null;
  /** Which competitions the Football Centre shows: those turned off, and with a plus those turned on. The others are as they were at first. */
  sports_hidden: string | null = null;
  /** The favourite teams there, as JSON. */
  sports_teams: string | null = null;
  /** For the greeting on the home page. Null when it was never asked, empty when there is none. */
  first_name: string | null = null;
  /** Where descriptions, casts and artwork of movies and series come from. Null is TMDB. */
  metadata_source: "provider" | null = null;
}

/** Long enough for any first name, and short enough for the title. */
export const MAX_NAME = 24;

export function showsHomeRow(settings: Settings, row: HomeRow): boolean {
  return !settings.home_hidden?.split(",").includes(row);
}

export function setHomeRow(settings: Settings, row: HomeRow, shown: boolean) {
  const hidden = HOME_ROWS.map((x) => x.id).filter((x) => (x === row ? !shown : !showsHomeRow(settings, x)));
  settings.home_hidden = hidden.join(",") || null;
}

/** In the order that was chosen. A row that a newer version added goes after the one it normally follows. */
export function getHomeRows(settings: Settings): (typeof HOME_ROWS)[number][] {
  const ids = new Set(settings.home_order?.split(",") ?? []);
  const rows = [...ids].flatMap((id) => HOME_ROWS.find((x) => x.id === id) ?? []);
  HOME_ROWS.forEach((row, i) => {
    if (!rows.includes(row)) rows.splice(i === 0 ? 0 : rows.indexOf(HOME_ROWS[i - 1]) + 1, 0, row);
  });
  return rows;
}

export function setHomeOrder(settings: Settings, rows: HomeRow[]) {
  const order = rows.join(",");
  settings.home_order = order === HOME_ROWS.map((x) => x.id).join(",") ? null : order;
}

/** Whatever was never chosen comes back empty. */
export function completeSettings(saved: Partial<Record<keyof Settings, unknown>>): Settings {
  const chosen = Object.entries(saved).filter(([, value]) => value !== null && value !== undefined);
  const settings: Settings = Object.assign(new Settings(), Object.fromEntries(chosen));
  // From before there was a choice of how often.
  if (settings.refresh_on_start) settings.refresh_hours ??= 0;
  return settings;
}
