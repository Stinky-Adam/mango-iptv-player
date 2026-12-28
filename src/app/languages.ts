const CODES = "ar bg bn cs da de el en es fa fi fr hi hr hu it nl no pa pl pt ro ru so sq sr sv ta tr uk ur".split(" ");
const NAMES = new Intl.DisplayNames(["en"], { type: "language" });

/** For the sound and the subtitles. */
export const LANGUAGES = CODES.map((code) => ({ code, name: NAMES.of(code)! })).sort((a, b) => a.name.localeCompare(b.name));
