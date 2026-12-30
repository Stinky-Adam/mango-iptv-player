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
  /** Set when the user edited it, see edit-info-modal.component. */
  edited?: boolean;
  /** The playlist's name, when the user chose another one. */
  real_name?: string;
  /** Whether the picture is the one that the user chose. */
  own_image?: boolean;
  /** Only of what is popular: wide artwork, the title as a picture, and its year and main genre. */
  wide?: string;
  logo?: string;
  tmdb?: number;
  about?: string;
  /** Set for episodes. */
  series_id?: number;
  episode_num?: number;
  /** Set for a programme that was on earlier: what the player calls it. */
  catchUp?: { title: string; about: string };
}
