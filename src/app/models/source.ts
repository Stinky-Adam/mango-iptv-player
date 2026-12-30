import { SourceType } from "./sourceType";

export class Source {
  id?: number;
  name?: string;
  url?: string;
  username?: string;
  password?: string;
  source_type?: SourceType;
  enabled?: boolean;
  use_tvg_id?: boolean;
  user_agent?: string;
  stream_user_agent?: string;
  last_updated?: number;
}

/** What the provider says about a login. Matches `Subscription` in src-tauri/src/xtream.rs */
export interface Login {
  /** In seconds since 1970. */
  expires: number | null;
  /** How many connections are allowed at a time, if there is a limit. */
  streams: number | null;
}
