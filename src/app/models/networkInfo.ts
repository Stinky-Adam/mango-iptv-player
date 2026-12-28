export class NetworkInfo {
  port!: number;
  local_ips!: Array<string>;
  /** Nothing when that couldn't be found out. */
  wan_ip?: string;
}
