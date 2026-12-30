import { Injectable } from "@angular/core";
import { invoke } from "@tauri-apps/api/core";
import { smallImage } from "../names";

/** The picture is shrunk to this many pixels a side, as only its main colour matters. */
const SIZE = 64;
/** The glow meets the top of the picture, so what is up there counts first. */
const TOP = 26;
/** Neighbouring colours, such as two shades of blue, are counted together. */
const HUES = 24;
/** Always as dark as the orange, so the text on top stays easy to read. */
const LIGHTNESS = 0.4;
const MAX_CHROMA = 0.1;
/** Below this a colour looks grey. */
const GREY = 0.025;
/** A picture with less colour than this counts as black and white. */
const MIN_COLOURED = 0.03;

/** Gives the glow at the top of the page the colour of a film's or show's artwork. */
@Injectable({ providedIn: "root" })
export class GlowService {
  private found = new Map<string, Promise<string | undefined>>();
  private latest = 0;

  /** Uses the first picture that works, or else the normal orange. */
  async match(pictures: (string | undefined)[]) {
    const turn = ++this.latest;
    let colour: string | undefined;
    for (const url of pictures) {
      if (url && !colour) colour = await this.get(url);
      // Another page may have been opened in the meantime.
      if (turn !== this.latest) return;
    }
    this.show(colour);
  }

  reset() {
    this.latest++;
    this.show(undefined);
  }

  private show(colour?: string) {
    const { style } = document.documentElement;
    if (colour) style.setProperty("--glow", colour);
    else style.removeProperty("--glow");
  }

  private get(url: string): Promise<string | undefined> {
    let colour = this.found.get(url);
    if (!colour) {
      colour = this.find(url).catch(() => {
        // Tried again the next time.
        this.found.delete(url);
        return undefined;
      });
      this.found.set(url, colour);
    }
    return colour;
  }

  private async find(url: string): Promise<string> {
    const small = smallImage(url)!;
    // Pages may show pictures of other websites but not look at their colours, so the app gets it.
    const data = await invoke<ArrayBuffer>("get_picture", { url: small });
    const picture = await createImageBitmap(new Blob([data]), {
      resizeWidth: SIZE,
      resizeHeight: SIZE,
      resizeQuality: "medium",
    });
    const context = new OffscreenCanvas(SIZE, SIZE).getContext("2d")!;
    context.drawImage(picture, 0, 0);
    picture.close();
    const find = (height: number) => getMainColour(context.getImageData(0, 0, SIZE, height).data);
    return find(TOP) ?? find(SIZE) ?? `oklch(${LIGHTNESS} 0 0)`;
  }
}

/** The colour that stands out most, as a dark CSS colour. Nothing when it's black and white. */
export function getMainColour(pixels: Uint8ClampedArray): string | undefined {
  const groups = Array.from({ length: HUES }, () => ({ weight: 0, a: 0, b: 0, count: 0 }));
  for (let i = 0; i < pixels.length; i += 4) {
    const { lightness, a, b } = toOklab(pixels[i], pixels[i + 1], pixels[i + 2]);
    const chroma = Math.hypot(a, b);
    if (chroma < GREY || lightness < 0.12) continue;
    const hue = Math.atan2(b, a) / (2 * Math.PI) + 1;
    const group = groups[Math.floor(hue * HUES) % HUES];
    // Bright, strong colours are what people notice.
    const weight = chroma * lightness;
    group.weight += weight;
    group.a += a * weight;
    group.b += b * weight;
    group.count++;
  }
  const near = (i: number) => [groups.at(i - 1)!, groups[i], groups[(i + 1) % HUES]];
  const sum = (i: number, key: "weight" | "a" | "b" | "count") =>
    near(i).reduce((total, group) => total + group[key], 0);
  const best = groups.reduce((top, _, i) => (sum(i, "weight") > sum(top, "weight") ? i : top), 0);
  if (sum(best, "count") < (pixels.length / 4) * MIN_COLOURED) return undefined;
  const a = sum(best, "a") / sum(best, "weight");
  const b = sum(best, "b") / sum(best, "weight");
  const chroma = Math.min(MAX_CHROMA, Math.hypot(a, b));
  const hue = ((Math.atan2(b, a) * 180) / Math.PI + 360) % 360;
  return `oklch(${LIGHTNESS} ${chroma.toFixed(3)} ${hue.toFixed(1)})`;
}

/** Oklab describes colours the way eyes see them. See https://bottosson.github.io/posts/oklab */
function toOklab(red: number, green: number, blue: number) {
  const [r, g, b] = [red, green, blue].map((x) => {
    const value = x / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  });
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return {
    lightness: 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    a: 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    b: 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
  };
}
