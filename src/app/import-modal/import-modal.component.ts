import { Component } from "@angular/core";
import { NgbActiveModal } from "@ng-bootstrap/ng-bootstrap";
import { open } from "@tauri-apps/plugin-dialog";
import { invoke } from "@tauri-apps/api/core";
import { MemoryService } from "../memory.service";

@Component({
  selector: "app-import-modal",
  templateUrl: "./import-modal.component.html",
  styleUrl: "./import-modal.component.css",
})
export class ImportModalComponent {
  source_id?: number;
  nameOverride?: string;
  constructor(
    public activeModal: NgbActiveModal,
    public memory: MemoryService,
  ) {}

  async selectFile() {
    const file = await open({
      multiple: false,
      directory: false,
      canCreateDirectories: false,
      title: "Choose the file to import",
      filters: [{ name: "extension", extensions: ["otv", "otvg"] }],
    });
    if (file == null) {
      return;
    }
    this.nameOverride = this.nameOverride?.trim();
    if (this.nameOverride == "") this.nameOverride = undefined;
    let fail = await this.memory.tryIPC("The file has been imported", "The file couldn't be imported", () =>
      invoke("import", { sourceId: this.source_id, path: file, nameOverride: this.nameOverride }),
    );
    this.memory.RefreshSources.next(true);
    if (!fail) this.activeModal.close("close");
  }
}
