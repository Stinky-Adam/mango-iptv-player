import { Component, Input } from "@angular/core";
import { getInitials } from "../names";

const SMALL = "https://a.espncdn.com/combiner/i?img=";

/** From large to small, and first the one for dark backgrounds: some badges are dark blue or black. */
function getAddresses(address: string | null | undefined): string[] {
  const path = address?.match(/^https:\/\/a\.espncdn\.com(\/i\/[\w/.-]+)$/)?.[1];
  if (!path) return address ? [address] : [];
  const normal = path.replace("/500-dark/", "/500/");
  return [normal.replace("/500/", "/500-dark/"), normal].map((x) => `${SMALL}${x}&w=128&h=128`);
}

/** The badge of a team or the logo of a competition, or else its first letters. */
@Component({
  selector: "app-badge",
  template: `
    @if (addresses[0]; as address) {
      <img [src]="address | picture" alt="" loading="lazy" decoding="async" draggable="false" (error)="addresses.shift()" />
    } @else {
      <span>{{ initials }}</span>
    }
  `,
  styles: `
    :host {
      display: inline-flex;
      flex-shrink: 0;
      align-items: center;
      justify-content: center;
      width: var(--badge, 1.5rem);
      height: var(--badge, 1.5rem);
    }
    img {
      width: 100%;
      height: 100%;
      object-fit: contain;
      /* Some have no version for dark backgrounds, and would disappear */
      filter: drop-shadow(0 0 1px rgba(255, 244, 238, 0.55));
    }
    span {
      display: flex;
      align-items: center;
      justify-content: center;
      width: 100%;
      height: 100%;
      border-radius: 50%;
      color: var(--muted);
      background: var(--box-hover);
      font-size: calc(var(--badge, 1.5rem) * 0.36);
      font-weight: 600;
    }
  `,
})
export class BadgeComponent {
  addresses: string[] = [];
  initials = "";
  private last?: string | null;

  @Input() set src(src: string | null | undefined) {
    if (src === this.last) return;
    this.last = src;
    this.addresses = getAddresses(src);
  }

  @Input() set name(name: string) {
    this.initials = getInitials(name);
  }
}
