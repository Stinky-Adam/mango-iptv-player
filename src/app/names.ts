/** Providers put a lot into names. These take them apart to show them neatly. */

export interface ChannelName {
  title: string;
  /** For channels that are named after what is on, like "Sky Sports+ 06: Tennis". */
  event?: string;
  /** Nothing is on. */
  idle: boolean;
  /** Such as "IND" and "HD". */
  tags: string[];
  /** Set when either is anywhere in the name. */
  ultra?: "UHD" | "4K";
}

const COUNTRY = /^([A-Z]{2,3})\s*[:|]\s+(?=\S)/;
/** UHD and 4K stay in the name. */
const QUALITY = /\s+\(?(FHD|HD|SD|HEVC|RAW|ᶠᴴᴰ|ᴴᴰ)\)?$/i;
/** A numbered channel, then what is on. */
const EVENT = /^(.{2,30}?\d{1,3})\s*[:|]\s*(.*)$/;
const NOTHING = /^(no event|offline|off air)?[\s:|]*$/i;
const UHD = /UHD|ᵁᴴᴰ/i;
/** Not "24K" or "4Kids". */
const FOUR_K = /(?<![A-Z\d])4K(?![A-Z])/i;
const QUALITY_NAMES: Record<string, string> = { "ᶠᴴᴰ": "FHD", "ᴴᴰ": "HD" };

export function describeChannel(name = ""): ChannelName {
  const tags: string[] = [];
  const ultra = UHD.test(name) ? "UHD" : FOUR_K.test(name) ? "4K" : undefined;
  let title = name.trim();
  const country = COUNTRY.exec(title);
  if (country) {
    tags.push(country[1]);
    title = title.slice(country[0].length);
  }
  const numbered = EVENT.exec(title);
  if (numbered) {
    const event = numbered[2].replace(/[\s:|]+$/, "");
    const idle = NOTHING.test(event);
    return { title: numbered[1], event: idle ? "No event" : event, idle, tags, ultra };
  }
  const quality = QUALITY.exec(title);
  if (quality && quality.index > 1) {
    tags.push(QUALITY_NAMES[quality[1]] ?? quality[1].toUpperCase());
    title = title.slice(0, quality.index);
  }
  return { title: title.replace(/[\s:|]+$/, "") || name, idle: false, tags, ultra };
}

/** "Heat - 1995" and "Heat (1995)" are both Heat, from 1995. So is "Heat (1995) (1995)". */
export function splitYear(name = ""): { title: string; year?: string } {
  const found = /^(.+?)\s*(?:[-–]\s*|\()((?:19|20)\d{2})\)?\s*$/.exec(name.trim());
  if (!found) return { title: name.trim() };
  const again = splitYear(found[1]);
  return { title: again.year === found[2] ? again.title : found[1].trim(), year: found[2] };
}

/** What comes after "S01 E02" in the name of an episode. Everything when that isn't in it. */
export function getEpisodeTitle(name = ""): string {
  const rest = /\bS\d+\s*[.-]?\s*E\d+\b[\s\-–:.]*(.*)$/i.exec(name);
  return rest ? rest[1].replace(/^\((?:19|20)\d\d\)$/, "") : name.trim();
}

/** Without hearts and stars, and without a "TV" that says nothing. */
export function cleanCategory(name: string): string {
  const clean = name
    .replace(/[^\p{L}\p{N}\p{P}\p{Sc}+|\s]/gu, "")
    .replace(/\s*\|\s*TV\b/, "")
    .replace(/\s+/g, " ")
    .trim();
  return clean || name;
}

/** Instead of a logo: "BBC One" for "BBC One HD London". */
export function getShortName(title: string): string {
  const words = title.split(/\s+/).filter((word) => !/^\(?(UHD|FHD|HD|SD|4K)\)?$/i.test(word));
  return words.slice(0, 2).join(" ") || title;
}

/** Instead of a logo where there is little room. */
export function getInitials(title: string): string {
  const words = title.replace(/[^\p{L}\p{N}+\s]/gu, " ").trim().split(/\s+/);
  if (/^\p{Lu}{2,4}$/u.test(words[0])) return words[0];
  if (words.length === 1) return words[0].slice(0, 4).toUpperCase();
  return words
    .slice(0, 3)
    .map((word) => (/^\d+$/.test(word) ? word : word[0]))
    .join("")
    .slice(0, 4)
    .toUpperCase();
}

/** The largest version is far bigger than needed in a list. */
export function smallImage(url?: string): string | undefined {
  return url?.replace(/(image\.tmdb\.org\/t\/p\/)(w600_and_h900_bestv2|original|w500|w780|w1280)\//, "$1w342/");
}

export function largeImage(url?: string): string | undefined {
  return url?.replace(/(image\.tmdb\.org\/t\/p\/)[^/]+(?=\/)/, "$1w500");
}

export interface CategoryGroup<T> {
  /** Set when these belong together and can be folded. */
  title?: string;
  categories: { category: T; label: string }[];
}

const GROUP_SEPARATOR = /^(.+?)\s*\|\s*(.+)$/;
const ALWAYS_ON = /^(24\/7)\s+(.+)$/;
const SMALLEST_GROUP = 3;

/** Puts "Sports | NFL" and "Sports | NBA" together under "Sports", where the first one was. */
export function groupCategories<T extends { name: string }>(categories: T[]): CategoryGroup<T>[] {
  const split = categories.map((category) => {
    const name = cleanCategory(category.name);
    const found = GROUP_SEPARATOR.exec(name) ?? ALWAYS_ON.exec(name);
    return { category, name, title: found?.[1], rest: found?.[2] };
  });
  const sizes = new Map<string, number>();
  split.forEach(({ title }) => title && sizes.set(title, (sizes.get(title) ?? 0) + 1));
  const groups = new Map<string, CategoryGroup<T>>();
  const result: CategoryGroup<T>[] = [];
  for (const { category, name, title, rest } of split) {
    if (!title || sizes.get(title)! < SMALLEST_GROUP) {
      result.push({ categories: [{ category, label: name.replace(/\s*\|\s*/g, " ") }] });
      continue;
    }
    let group = groups.get(title);
    if (!group) {
      group = { title, categories: [] };
      groups.set(title, group);
      result.push(group);
    }
    group.categories.push({ category, label: rest! });
  }
  return result;
}
