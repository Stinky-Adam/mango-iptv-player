import { Injectable } from "@angular/core";
import { NgbModal } from "@ng-bootstrap/ng-bootstrap";
import { MemoryService } from "../memory.service";
import { Source } from "../models/source";
import { RefreshModalComponent } from "./refresh-modal.component";

/** Gets the newest version of the playlists. The pop-up asks first and shows how far it is. */
@Injectable({ providedIn: "root" })
export class RefreshService {
  constructor(
    private memory: MemoryService,
    private modal: NgbModal,
  ) {}

  /** All playlists, or only one. */
  ask(source?: Source) {
    this.open(source);
  }

  /** For when the user chose in the settings that it happens by itself. Resolves when it's done. */
  async startByItself() {
    const modal = this.open();
    modal.componentInstance.byItself = true;
    await modal.componentInstance.start();
  }

  private open(source?: Source) {
    const modal = this.modal.open(RefreshModalComponent, { backdrop: "static", keyboard: false });
    modal.componentInstance.name = "RefreshModal";
    modal.componentInstance.source = source;
    this.memory.ModalRef = modal;
    const forget = () => (this.memory.ModalRef = undefined);
    modal.result.then(forget, forget);
    return modal;
  }
}
