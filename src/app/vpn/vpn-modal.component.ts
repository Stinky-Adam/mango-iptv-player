import { Component, ElementRef, OnInit } from "@angular/core";
import { NgbActiveModal } from "@ng-bootstrap/ng-bootstrap";
import { ConfirmService } from "../confirm.service";
import { formatSize } from "../saved/saved.service";
import { formatSpeed, getCountry, VpnFile, VpnService } from "./vpn.service";
import { forThisComputer } from "../platform";

const GRAPH_SECONDS = 60;
/** So a few bytes don't look like a lot. In bytes per second. */
const SMALLEST_SCALE = 125_000;

/** "The Netherlands", but not "the France". */
function withArticle(country: string): string {
  return /^(United|Netherlands|Philippines|Bahamas|Maldives|Dominican)/.test(country) ? `the ${country}` : country;
}

/** Sets up the VPN and shows, with real data, whether it works. */
@Component({
  selector: "app-vpn-modal",
  templateUrl: "./vpn-modal.component.html",
  styleUrl: "./vpn-modal.component.css",
})
export class VpnModalComponent implements OnInit {
  renaming?: number;
  /** The file that a username and password are typed for. */
  loggingIn?: number;
  username = "";
  password = "";
  checking = false;
  /** Whose IP address can be read: hidden at first, for when someone else can see the screen. */
  revealed = new Set<"direct" | "through">();
  getCountry = getCountry;
  formatSpeed = formatSpeed;
  formatSize = formatSize;

  constructor(
    public activeModal: NgbActiveModal,
    public vpn: VpnService,
    private element: ElementRef<HTMLElement>,
    private confirm: ConfirmService,
  ) {}

  ngOnInit() {
    // Not during this check of the page, as the switch in the sidebar changes too.
    setTimeout(() => this.check());
  }

  reveal(address: "direct" | "through") {
    if (!this.revealed.delete(address)) this.revealed.add(address);
  }

  async check() {
    if (this.checking || this.vpn.state === "none") return;
    this.checking = true;
    await this.vpn.check();
    this.checking = false;
  }

  async toggle(box: HTMLInputElement) {
    await this.vpn.setOn(box.checked);
    // If it didn't work, the box has to go back too.
    box.checked = this.vpn.status.on;
  }

  /** Both addresses are known, and they differ. */
  get proven(): boolean {
    const { direct, through } = this.vpn.status;
    return this.vpn.state === "connected" && !!direct && !!through && direct.ip !== through.ip;
  }

  get title(): string {
    switch (this.vpn.state) {
      case "connected":
        return this.vpn.exposed ? "Not hiding you" : "Connected";
      case "connecting":
        return "Connecting";
      case "failing":
        return "Not connected";
      default:
        return "The VPN is off";
    }
  }

  get explanation(): string {
    const { problem, direct, through } = this.vpn.status;
    switch (this.vpn.state) {
      case "connected":
        if (this.vpn.exposed) return "Websites still see your normal address. Try another VPN file";
        if (this.checking) return "Checking where Mango IPTV Player seems to be";
        if (!this.proven) return "Data gets through, but its location couldn't be checked. Press Check again";
        return direct!.country === through!.country
          ? forThisComputer("Websites see a different address for Mango IPTV Player than for the rest of your PC")
          : `Websites think Mango IPTV Player is in ${withArticle(getCountry(through!.country))}`;
      case "connecting":
        return "This usually takes a second";
      case "failing":
        return problem!;
      default:
        return "Mango IPTV Player uses your normal internet connection";
    }
  }

  get lastAnswer(): string {
    const seconds = this.vpn.status.last_answer;
    if (seconds === null) return "None yet";
    return seconds < 2 ? "Just now" : `${seconds} s ago`;
  }

  /** From the oldest second on the left to now on the right, in a box of 60 by 20. */
  get line(): string {
    const { graph } = this.vpn.status;
    const highest = Math.max(SMALLEST_SCALE, ...graph);
    const start = GRAPH_SECONDS - graph.length;
    return graph.map((x, i) => `${start + i + 1},${(19 - (x / highest) * 18).toFixed(2)}`).join(" ");
  }

  get area(): string {
    const { graph } = this.vpn.status;
    return graph.length === 0 ? "" : `${GRAPH_SECONDS - graph.length + 1},20 ${this.line} ${GRAPH_SECONDS},20`;
  }

  async add() {
    const file = await this.vpn.add();
    if (file) this.startLogin(file);
  }

  choose(file: VpnFile, box: HTMLInputElement) {
    if (!file.needs_login || file.has_login) {
      this.vpn.choose(file.id);
      return;
    }
    // The other one stays in use until there's a login.
    box.checked = false;
    const current = this.element.nativeElement.querySelector<HTMLInputElement>(`#vpn-file-${this.vpn.status.chosen}`);
    if (current) current.checked = true;
    this.startLogin(file);
  }

  /** Also when the last one was wrong. */
  asksLogin(file: VpnFile): boolean {
    return this.loggingIn === file.id || (this.vpn.status.refused && file.id === this.vpn.status.chosen);
  }

  startLogin(file: VpnFile) {
    if (this.loggingIn !== file.id) this.username = this.password = "";
    this.loggingIn = file.id;
    // Once the box is there.
    setTimeout(() => this.element.nativeElement.querySelector<HTMLInputElement>(".login input")?.focus());
  }

  async logIn(file: VpnFile) {
    if (!this.username.trim() || !this.password) return;
    if (await this.vpn.setLogin(file.id, this.username, this.password)) {
      this.loggingIn = undefined;
      this.password = "";
    }
  }

  startRenaming(file: VpnFile) {
    this.renaming = file.id;
    // Once the box is there.
    setTimeout(() => this.element.nativeElement.querySelector<HTMLInputElement>(".new-name")?.select());
  }

  async rename(file: VpnFile, name: string) {
    // Leaving the box also ends it.
    if (this.renaming !== file.id) return;
    this.renaming = undefined;
    if (name.trim() && name !== file.name) await this.vpn.rename(file.id, name);
  }

  async remove(file: VpnFile) {
    const sure = await this.confirm.ask({
      title: `Remove "${file.name}"?`,
      text: "You can add its file again later.",
      ok: "Remove",
      cancel: "Keep",
    });
    if (sure) await this.vpn.remove(file.id);
  }
}
