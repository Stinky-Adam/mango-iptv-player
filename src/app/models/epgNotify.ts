export class EPGNotify {
  epg_id!: string;
  title!: string;
  channel_name!: string;
  start_timestamp!: number;
  /** When to tell: this many minutes before the start. */
  minutes_before!: number;
}
