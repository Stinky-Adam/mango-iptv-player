import { Injectable, NgZone } from "@angular/core";
import { NgbModal } from "@ng-bootstrap/ng-bootstrap";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { downloadDir } from "@tauri-apps/api/path";
import { open } from "@tauri-apps/plugin-dialog";
import { ErrorService } from "../error.service";
import { MemoryService } from "../memory.service";
import { VpnModalComponent } from "./vpn-modal.component";

export interface VpnFile {
  id: number;
  name: string;
  /** Two letters, once it has worked. */
  country: string | null;
  /** Otherwise it's for WireGuard. */
  openvpn: boolean;
  needs_login: boolean;
  has_login: boolean;
}

export interface VpnLocation {
  ip: string;
  country: string;
}

/** Matches `Status` in src-tauri/src/vpn/mod.rs. Sizes are in bytes, times in seconds. */
export interface VpnStatus {
  on: boolean;
  connected: boolean;
  chosen: number | null;
  files: VpnFile[];
  problem: string | null;
  /** The username and password weren't accepted. */
  refused: boolean;
  received: number;
  sent: number;
  /** Per second. */
  speed: number;
  /** What was received in each of the last seconds. */
  graph: number[];
  delay_ms: number | null;
  last_answer: number | null;
  connected_for: number | null;
  /** Where the rest of the PC seems to be. */
  direct: VpnLocation | null;
  /** Where Mango IPTV Player seems to be. */
  through: VpnLocation | null;
}

export type VpnState = "none" | "off" | "connecting" | "connected" | "failing";

const regions = new Intl.DisplayNames(["en"], { type: "region" });
const shortRegions = new Intl.DisplayNames(["en"], { type: "region", style: "short" });

export function getCountry(code: string, short = false): string {
  try {
    return (short ? shortRegions : regions).of(code) ?? code;
  } catch {
    // Not every answer is a country.
    return "Unknown country";
  }
}

export function formatSpeed(bytes: number): string {
  const speed = (bytes * 8) / 1e6;
  return `${speed >= 10 || speed < 0.05 ? Math.round(speed) : speed.toFixed(1)} Mbps`;
}

/** The VPN that only this app uses. */
@Injectable({ providedIn: "root" })
export class VpnService {
  status: VpnStatus = {
    // Until it's known, nothing may go around it.
    on: true,
    connected: false,
    chosen: null,
    files: [],
    problem: null,
    refused: false,
    received: 0,
    sent: 0,
    speed: 0,
    graph: [],
    delay_ms: null,
    last_answer: null,
    connected_for: null,
    direct: null,
    through: null,
  };
  busy = false;

  constructor(
    private error: ErrorService,
    private memory: MemoryService,
    private modal: NgbModal,
    private zone: NgZone,
  ) {}

  /** Before the page shows anything. */
  async start() {
    try {
      listen<VpnStatus>("vpn", ({ payload }) => this.zone.run(() => this.update(payload)));
      this.status = await invoke<VpnStatus>("get_vpn");
    } catch (e) {
      this.error.handleError(e, "The VPN can't be checked");
    }
  }

  private update(status: VpnStatus) {
    const before = this.state;
    this.status = status;
    if (before !== "failing" && this.state === "failing" && !this.memory.ModalRef) {
      this.error.info("The VPN isn't connected. Nothing plays until it's back, or until you turn it off");
    }
  }

  get state(): VpnState {
    const { on, connected, files, problem } = this.status;
    if (on) return connected ? "connected" : problem ? "failing" : "connecting";
    return files.length === 0 ? "none" : "off";
  }

  /** It works, but websites still see the normal address. */
  get exposed(): boolean {
    const { direct, through } = this.status;
    return this.state === "connected" && !!direct && direct.ip === through?.ip;
  }

  /** Where it seems to be, or else the name of the file. */
  get place(): string {
    const file = this.status.files.find((x) => x.id === this.status.chosen);
    const code = this.status.through?.country ?? file?.country;
    return code ? getCountry(code, true) : (file?.name ?? "VPN");
  }

  get summary(): string {
    switch (this.state) {
      case "none":
        return "Not set up";
      case "off":
        return "Off";
      case "connecting":
        return "Connecting";
      case "failing":
        return "Not connected";
      case "connected":
        if (this.exposed) return "Not hiding you";
        return `${this.place} · ${formatSpeed(this.status.speed)}`;
    }
  }

  /** The address to show a picture from. While the VPN is on, the app gets it (pictures.rs). */
  getPicture<T extends string | undefined>(address: T): T | string {
    return this.status.on && address?.startsWith("http") ? convertFileSrc(address, "picture") : address;
  }

  open() {
    const modal = this.modal.open(VpnModalComponent, { keyboard: false });
    modal.componentInstance.name = "VpnModal";
    this.memory.ModalRef = modal;
    const forget = () => (this.memory.ModalRef = undefined);
    modal.result.then(forget, forget);
  }

  async setOn(on: boolean) {
    await this.change("set_vpn", { on });
  }

  /** Also turns it on, unless that file needs a login first. Then it returns that file. */
  async add(): Promise<VpnFile | undefined> {
    const path = await open({
      title: "Pick the file from your VPN provider",
      multiple: false,
      defaultPath: await downloadDir().catch(() => undefined),
      filters: [{ name: "VPN file", extensions: ["conf", "ovpn"] }, { name: "All files", extensions: ["*"] }],
    });
    if (!path || !(await this.change("add_vpn", { path }))) return undefined;
    // The newest one is last.
    return this.status.files.filter((x) => x.needs_login && !x.has_login).pop();
  }

  /** Also turns it on. True when it's saved, which doesn't say whether it's right. */
  async setLogin(id: number, username: string, password: string): Promise<boolean> {
    return this.change("set_vpn_login", { id, username, password });
  }

  async choose(id: number) {
    await this.change("choose_vpn", { id });
  }

  async rename(id: number, name: string) {
    await this.change("rename_vpn", { id, name });
  }

  async remove(id: number) {
    await this.change("remove_vpn", { id });
  }

  /** Looks again where the app and the PC seem to be. */
  async check() {
    await this.change("check_vpn");
  }

  private async change(command: string, args?: Record<string, unknown>): Promise<boolean> {
    if (this.busy) return false;
    this.busy = true;
    try {
      this.status = await invoke<VpnStatus>(command, args);
      return true;
    } catch (e) {
      // These are in plain words already.
      this.error.handleError(e, String(e).split("\n")[0]);
      return false;
    } finally {
      this.busy = false;
    }
  }
}
