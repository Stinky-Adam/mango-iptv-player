import { invoke } from "@tauri-apps/api/core";

/** Wide enough for a sharp one in a box, also with Windows at 200%. */
const WIDTH = 400;
/** Nearly see-through is a shadow or a glow. */
const VISIBLE = 40;

/** Titles come as pictures with empty space around them, some with much more than others. This gives the address of one without. */
export async function trimLogo(url: string): Promise<string> {
  // Pages may show pictures of other websites but not look at what is in them, so the app gets it.
  const data = await invoke<ArrayBuffer>("get_picture", { url });
  const picture = await createImageBitmap(new Blob([data]), { resizeWidth: WIDTH, resizeQuality: "high" });
  const { width, height } = picture;
  const canvas = new OffscreenCanvas(width, height);
  const context = canvas.getContext("2d", { willReadFrequently: true })!;
  context.drawImage(picture, 0, 0);
  picture.close();
  const { data: pixels } = context.getImageData(0, 0, width, height);
  let [left, top, right, bottom] = [width, height, -1, -1];
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      if (pixels[(y * width + x) * 4 + 3] < VISIBLE) continue;
      left = Math.min(left, x);
      right = Math.max(right, x);
      top = Math.min(top, y);
      bottom = y;
    }
  }
  if (bottom < 0) throw new Error("There is nothing in this logo");
  const part = context.getImageData(left, top, right - left + 1, bottom - top + 1);
  canvas.width = part.width;
  canvas.height = part.height;
  context.putImageData(part, 0, 0);
  return URL.createObjectURL(await canvas.convertToBlob());
}
