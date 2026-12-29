import { MediaType } from "./mediaType";

export class Channel {
  id?: number;
  name?: string;
  group_id?: number;
  image?: string;
  url?: string;
  media_type?: MediaType;
  source_id?: number;
  favorite?: boolean;
  stream_id?: number;
  tv_archive?: boolean;
  hidden?: boolean;
  /** Set for episodes. */
  series_id?: number;
  episode_num?: number;
  /** Set for a programme that was on earlier: what the player calls it. */
  catchUp?: { title: string; about: string };
}
