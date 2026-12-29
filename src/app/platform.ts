/** The Mac version leaves some things out. In the pages, `windows-only` and `mac-only` in styles.css do that. */
export const ON_MAC = navigator.userAgent.includes("Macintosh");

if (ON_MAC) document.documentElement.classList.add("on-mac");
