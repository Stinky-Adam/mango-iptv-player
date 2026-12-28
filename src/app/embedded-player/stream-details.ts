/** Matches `StreamDetails` in src-tauri/src/embedded.rs. Anything unknown is null. */
export interface StreamDetails {
  width: number | null;
  height: number | null;
  fps: number | null;
  interlaced: boolean | null;
  /** How brightness is stored, such as "pq" and "hlg" for HDR. */
  gamma: string | null;
  /** What it is turned into for the screen. */
  screen_gamma: string | null;
  pixels: string | null;
  video_codec: string | null;
  /** Bits per second. */
  video_bitrate: number | null;
  audio_codec: string | null;
  audio_bitrate: number | null;
  channels: number | null;
  sample_rate: number | null;
  /** Bytes per second. */
  download_speed: number | null;
  /** Seconds. */
  buffer: number | null;
  /** Null or "no" when the processor does it. */
  decoder: string | null;
  dropped: number;
}

const HDR: Record<string, string> = { pq: "HDR10", hlg: "HLG" };
const VIDEO: Record<string, string> = {
  hevc: "H.265 (HEVC)",
  h264: "H.264 (AVC)",
  mpeg2video: "MPEG-2",
  av1: "AV1",
  vp9: "VP9",
};
const AUDIO: Record<string, string> = { eac3: "Dolby Digital Plus", ac3: "Dolby Digital", truehd: "Dolby TrueHD" };
const SPEAKERS: Record<number, string> = { 1: "mono", 2: "stereo", 6: "5.1", 8: "7.1" };

const round = (value: number, decimals: number) => String(Number(value.toFixed(decimals)));

function getQuality(width: number, height: number): string {
  if (width >= 3200 || height >= 1800) return "4K Ultra HD";
  if (width >= 2400 || height >= 1300) return "Quad HD";
  if (width >= 1800 || height >= 1000) return "Full HD";
  if (width >= 1200 || height >= 700) return "HD";
  return "Standard";
}

function getBitrate(bits: number): string {
  return bits >= 1_000_000 ? `${round(bits / 1_000_000, 1)} Mbps` : `${Math.round(bits / 1000)} kbps`;
}

const join = (...parts: (string | undefined | false | null | 0)[]) => parts.filter((x) => !!x).join(", ");

/** In plain words, leaving out what isn't known. */
export function describeStream(x: StreamDetails): { name: string; value: string }[] {
  const rows: [string, string | undefined | false | null | 0][] = [];
  if (x.width && x.height) {
    const hdr = x.gamma ? HDR[x.gamma] : undefined;
    const converted = hdr && x.screen_gamma && !HDR[x.screen_gamma];
    const depth = /p0?(10|12)(le|be)?$/.exec(x.pixels ?? "")?.[1] ?? "8";
    rows.push(
      ["Quality", getQuality(x.width, x.height)],
      ["Resolution", `${x.width} × ${x.height}`],
      ["Frame rate", x.fps && `${round(x.fps, 2)} frames a second${x.interlaced ? ", interlaced" : ""}`],
      ["Colour", join(hdr ?? "Standard (SDR)", `${depth}-bit`, converted && "converted for your screen")],
      ["Video", join(x.video_codec && (VIDEO[x.video_codec] ?? x.video_codec.toUpperCase()), x.video_bitrate && getBitrate(x.video_bitrate))],
    );
  }
  rows.push(
    [
      "Sound",
      join(
        x.audio_codec && (AUDIO[x.audio_codec] ?? x.audio_codec.toUpperCase()),
        x.channels && (SPEAKERS[x.channels] ?? `${x.channels} channels`),
        x.sample_rate && `${round(x.sample_rate / 1000, 1)} kHz`,
        x.audio_bitrate && getBitrate(x.audio_bitrate),
      ),
    ],
    ["Download speed", x.download_speed !== null && getBitrate(x.download_speed * 8)],
    ["Buffer", x.buffer !== null && `${Math.round(x.buffer)} seconds ready`],
  );
  if (x.width) {
    rows.push(
      ["Decoded by", x.decoder && x.decoder !== "no" ? "Graphics card" : "Processor"],
      ["Dropped frames", String(x.dropped)],
    );
  }
  return rows.flatMap(([name, value]) => (value ? [{ name, value }] : []));
}
