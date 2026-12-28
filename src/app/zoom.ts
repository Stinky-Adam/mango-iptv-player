import { getCurrentWebview } from "@tauri-apps/api/webview";

/** The sizes to choose from, in percent. */
export const ZOOMS = [70, 80, 90, 100, 110, 120, 130, 140, 150, 175, 200];

/** Changes the size of everything in the app. */
export async function applyZoom(percent: number) {
  await getCurrentWebview().setZoom(Math.trunc(percent * 100) / 10000);
}
