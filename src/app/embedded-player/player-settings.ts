const VOLUME_KEY = "playerVolume";
const MUTED_KEY = "playerMuted";

/** Matches `PlayerSetting` in src-tauri/src/embedded.rs */
export type PlayerSetting =
  | { name: "pause" | "mute"; value: boolean }
  | { name: "volume" | "audio"; value: number }
  | { name: "subtitle"; value: number | null };

export interface Track {
  id: number;
  kind: "audio" | "sub";
  title: string | null;
  lang: string | null;
  selected: boolean;
}

export interface PlayerState {
  paused: boolean;
  volume: number;
  tracks: Track[];
  /** Seconds that can be rewound. */
  rewindable: number;
  /** Seconds between what is playing and the newest video received. */
  behind: number;
}

export function savedVolume(): number | undefined {
  const saved = localStorage.getItem(VOLUME_KEY);
  const volume = Number(saved);
  return saved === null || Number.isNaN(volume) ? undefined : volume;
}

export function savedMuted(): boolean {
  return localStorage.getItem(MUTED_KEY) === "true";
}

export function saveSound(volume: number, muted: boolean) {
  localStorage.setItem(VOLUME_KEY, String(volume));
  localStorage.setItem(MUTED_KEY, String(muted));
}

/** Settings remembered from last time, applied before the stream starts. */
export function savedPlayerSettings(): PlayerSetting[] {
  const settings: PlayerSetting[] = [{ name: "mute", value: savedMuted() }];
  const volume = savedVolume();
  if (volume !== undefined) settings.push({ name: "volume", value: volume });
  return settings;
}

export function formatDelay(seconds: number): string {
  const minutes = Math.floor(seconds / 60);
  return `${minutes}:${String(Math.floor(seconds % 60)).padStart(2, "0")}`;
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
