const HIDDEN = "unmatched";
const FIRST = "first-match";
/** From this length on, "fullscreen" also finds "full screen". */
const LONG_WORD = 5;

const simplify = (text: string) =>
  text
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, " ")
    .trim();

/** Also with the words in "data-words": what else people call it. */
function getText(element: HTMLElement): string {
  const named = [element, ...Array.from(element.querySelectorAll<HTMLElement>("[data-words]"))];
  return simplify([...named.map((x) => x.dataset["words"]), element.textContent].join(" "));
}

/** "Subtitles" also finds "subtitle". */
const getWords = (query: string) =>
  simplify(query)
    .split(" ")
    .filter(Boolean)
    .map((x) => (x.length > 3 ? x.replace(/s$/, "") : x));

function matches(text: string, words: string[]): boolean {
  const joined = text.replace(/ /g, "");
  return words.every((x) => ` ${text}`.includes(` ${x}`) || (x.length >= LONG_WORD && joined.includes(x)));
}

/**
 * Only shows the settings that have every word, below their own heading. They're hidden instead of removed, so nothing that is
 * being filled in gets lost. Returns whether there are any.
 */
export function searchSettings(page: HTMLElement, query: string): boolean {
  const words = getWords(query);
  page.querySelectorAll(`.${HIDDEN}, .${FIRST}`).forEach((x) => x.classList.remove(HIDDEN, FIRST));
  if (words.length === 0) return true;

  let found = false;
  let heading: HTMLElement | undefined;
  let headingText = "";
  let headingUsed = false;
  const finishHeading = () => heading?.classList.toggle(HIDDEN, !headingUsed);
  /** Things that this computer doesn't have are hidden already. */
  const show = (item: HTMLElement, matched: boolean) => {
    const shown = matched && item.offsetParent !== null;
    item.classList.toggle(HIDDEN, !shown);
    found ||= shown;
    return shown;
  };

  for (const part of Array.from(page.children) as HTMLElement[]) {
    if (part.matches("h2, .heading")) {
      finishHeading();
      heading = part;
      headingText = getText(part);
      headingUsed = matches(headingText, words) && !part.nextElementSibling?.matches(".box");
      found ||= headingUsed;
    } else if (part.matches(".box")) {
      const items = Array.from(part.querySelectorAll<HTMLElement>(".setting"));
      const shown = items.filter((x) => show(x, matches(`${headingText} ${getText(x)}`, words)));
      shown[0]?.classList.add(FIRST);
      part.classList.toggle(HIDDEN, shown.length === 0);
      headingUsed ||= shown.length > 0;
    } else if (part.matches("app-source-tile")) {
      if (show(part, headingUsed || matches(getText(part), words))) headingUsed = true;
    } else if (part.matches("footer")) {
      finishHeading();
      show(part, matches(getText(part), words));
    }
  }
  return found;
}
