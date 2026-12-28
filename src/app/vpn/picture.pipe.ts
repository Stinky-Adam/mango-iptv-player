import { Pipe, PipeTransform } from "@angular/core";
import { VpnService } from "./vpn.service";

/** Use this for every picture from the internet, so it goes through the VPN when that's on (pictures.rs). */
@Pipe({ name: "picture", pure: false })
export class PicturePipe implements PipeTransform {
  constructor(private vpn: VpnService) {}

  transform<T extends string | undefined>(address: T): T | string {
    return this.vpn.getPicture(address);
  }
}
