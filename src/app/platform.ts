/** The Mac version leaves some things out. In the pages, `windows-only` and `mac-only` in styles.css do that. */
export const ON_MAC = navigator.userAgent.includes("Macintosh");

/** What things are called on a Mac. */
const MAC_WORDS: [RegExp, string][] = [
  [/\bPC\b/g, "Mac"],
  [/\byour Recycle Bin\b/g, "the Trash"],
  [/\bFile Explorer\b/g, "the Finder"],
];

export function forThisComputer(text: string): string {
  return ON_MAC ? MAC_WORDS.reduce((x, [from, to]) => x.replace(from, to), text) : text;
}

if (ON_MAC) {
  document.documentElement.classList.add("on-mac");
  // The Mac draws a question mark for a picture that can't be shown, where Windows draws nothing.
  const mark = (event: Event) => {
    if (event.target instanceof HTMLImageElement) event.target.classList.toggle("broken", event.type === "error");
  };
  document.addEventListener("error", mark, true);
  document.addEventListener("load", mark, true);
}
