const VOLUME_KEY = "playerVolume";
const MUTED_KEY = "playerMuted";
const OPTIONS_KEY = "playerOptions";
const MINI_KEY = "miniPlayerWidth";

export type Shape = "original" | "fill" | "stretch";
export type SubtitleColour = "white" | "yellow" | "green" | "blue";
export type SubtitleBackground = "none" | "shade" | "black";

/** The settings menu. The names match `PlayerSetting` in src-tauri/src/embedded.rs */
export interface PlayerOptions {
  shape: Shape;
  /** These three go from -50 to 50. */
  brightness: number;
  contrast: number;
  saturation: number;
  deinterlace: boolean;
  /** Seconds that the sound is later than the picture. */
  audiodelay: number;
  speed: number;
  /** 1 is normal. */
  subtitlesize: number;
  /** From 0 at the bottom to 100 at the top. */
  subtitleheight: number;
  subtitlecolour: SubtitleColour;
  subtitlebackground: SubtitleBackground;
  /** Seconds that they are later than the picture. */
  subtitledelay: number;
}

export const DEFAULT_OPTIONS: Readonly<PlayerOptions> = {
  shape: "original",
  brightness: 0,
  contrast: 0,
  saturation: 0,
  deinterlace: false,
  audiodelay: 0,
  speed: 1,
  subtitlesize: 1,
  subtitleheight: 0,
  subtitlecolour: "white",
  subtitlebackground: "none",
  subtitledelay: 0,
};

/** These are in the subtitles menu, not in the settings menu. */
export function isAboutSubtitles(key: keyof PlayerOptions): boolean {
  return key.startsWith("subtitle");
}

/** The others belong to one stream. */
const REMEMBERED = [
  "brightness",
  "contrast",
  "saturation",
  "deinterlace",
  "subtitlesize",
  "subtitleheight",
  "subtitlecolour",
  "subtitlebackground",
] as const;

/** Matches `PlayerSetting` in src-tauri/src/embedded.rs */
export type PlayerSetting =
  | { name: "pause" | "mute"; value: boolean }
  | { name: "volume" | "audio"; value: number }
  | { name: "subtitle"; value: number | null }
  | { [K in keyof PlayerOptions]: { name: K; value: PlayerOptions[K] } }[keyof PlayerOptions];

export interface Track {
  id: number;
  kind: "audio" | "sub";
  title: string | null;
  lang: string | null;
  selected: boolean;
}

/** Matches `PlayerState` in src-tauri/src/embedded.rs */
export interface PlayerState {
  session: number;
  ready: boolean;
  live: boolean;
  buffering: boolean;
  /** The stream dropped out and is being tried again. */
  reconnecting: boolean;
  /** The file being recorded to. */
  recording: string | null;
  /** Place in the list of episodes, counted from 0. */
  episode: number;
  episodes: number;
  /** Seconds, only for movies. */
  position: number;
  duration: number;
  seekable: boolean;
  paused: boolean;
  volume: number;
  tracks: Track[];
  /** Seconds that can be rewound. */
  rewindable: number;
  /** Seconds between what is playing and the newest video received. */
  behind: number;
  /** Where the newest video of a live stream is, on the stream's own clock in seconds. */
  received: number | null;
  /** Where it went on from the last time, in seconds. 0 when it started from the beginning. */
  resumed: number;
  /** Enough of this film or episode was watched to count. Never for live channels. */
  started: boolean;
}

interface Part {
  start: number;
  end: number;
}

/** Matches `Skips` in src-tauri/src/skips.rs. In seconds. */
export interface Skips {
  intro: Part | null;
  recap: Part | null;
  /** When the credits start. */
  credits: number | null;
}

export function savedVolume(): number | undefined {
  const saved = localStorage.getItem(VOLUME_KEY);
  const volume = Number(saved);
  return saved === null || Number.isNaN(volume) ? undefined : volume;
}

export function savedMuted(): boolean {
  return localStorage.getItem(MUTED_KEY) === "true";
}

/** The width of the mini player, if the user changed that. */
export function savedMiniWidth(): number | undefined {
  return Number(localStorage.getItem(MINI_KEY)) || undefined;
}

export function saveMiniWidth(width?: number) {
  if (width === undefined) localStorage.removeItem(MINI_KEY);
  else localStorage.setItem(MINI_KEY, String(width));
}

export function saveSound(volume: number, muted: boolean) {
  localStorage.setItem(VOLUME_KEY, String(volume));
  localStorage.setItem(MUTED_KEY, String(muted));
}

/** For a new stream. */
export function savedOptions(): PlayerOptions {
  const options: PlayerOptions = { ...DEFAULT_OPTIONS };
  try {
    const saved = JSON.parse(localStorage.getItem(OPTIONS_KEY) ?? "{}");
    for (const key of REMEMBERED) {
      if (typeof saved[key] === typeof options[key]) Object.assign(options, { [key]: saved[key] });
    }
  } catch (e) {
    console.error(e);
  }
  return options;
}

export function saveOptions(options: PlayerOptions) {
  localStorage.setItem(OPTIONS_KEY, JSON.stringify(Object.fromEntries(REMEMBERED.map((key) => [key, options[key]]))));
}

/** Only what is different, so the rest stays as mpv has it. */
export function getChanges(from: PlayerOptions, to: PlayerOptions): PlayerSetting[] {
  return (Object.keys(DEFAULT_OPTIONS) as (keyof PlayerOptions)[])
    .filter((key) => from[key] !== to[key])
    .map((key) => ({ name: key, value: to[key] }) as PlayerSetting);
}

export function formatTime(seconds: number): string {
  const pad = (x: number) => String(Math.floor(x)).padStart(2, "0");
  const hours = Math.floor(seconds / 3600);
  const minutes = (seconds % 3600) / 60;
  return (hours > 0 ? `${hours}:${pad(minutes)}` : Math.floor(minutes)) + `:${pad(seconds % 60)}`;
}

export function trackLabel(track: Track, position: number): string {
  let language = track.lang;
  try {
    if (language) language = new Intl.DisplayNames(["en"], { type: "language" }).of(language) ?? null;
  } catch {
    // Channels sometimes send made-up language codes; show them as they are.
  }
  const parts = [language, track.title].filter((x) => !!x);
  return parts.length > 0 ? parts.join(" - ") : `Track ${position + 1}`;
}
