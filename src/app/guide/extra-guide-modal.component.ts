import { Component, OnDestroy } from "@angular/core";
import { NgbActiveModal } from "@ng-bootstrap/ng-bootstrap";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { ToastrService } from "ngx-toastr";
import { ErrorService } from "../error.service";
import { GuideInfo } from "../models/library";
import { Source } from "../models/source";

/** Adds a TV guide to a playlist, by link or file. */
@Component({
  selector: "app-extra-guide-modal",
  templateUrl: "./extra-guide-modal.component.html",
  styleUrl: "./extra-guide-modal.component.css",
})
export class ExtraGuideModalComponent implements OnDestroy {
  source!: Source;
  address = "";
  /** Whether the playlist already has one. */
  saved = false;
  busy = false;
  problem?: string;
  /** What it did, once it works. */
  added?: GuideInfo;
  private closed = false;

  constructor(
    public activeModal: NgbActiveModal,
    private toast: ToastrService,
    private error: ErrorService,
  ) {}

  ngOnDestroy() {
    this.closed = true;
  }

  async browse() {
    const file = await open({
      multiple: false,
      directory: false,
      title: "Choose a TV guide",
      filters: [{ name: "TV guides", extensions: ["xml", "gz", "xmltv"] }],
    });
    if (!file) return;
    this.address = file;
    await this.add();
  }

  async add() {
    if (this.busy || !this.address.trim()) return;
    this.busy = true;
    this.problem = this.added = undefined;
    try {
      await invoke("add_extra_guide", { sourceId: this.source.id, address: this.address });
      this.saved = true;
      this.added = await invoke<GuideInfo>("get_guide_info", { sourceId: this.source.id });
      // It carries on when this is closed.
      if (this.closed) this.toast.success("Your own TV guide is added");
    } catch (e) {
      this.problem = String(e);
      if (this.closed) this.toast.error(this.problem, "Your own TV guide isn't added");
    }
    this.busy = false;
  }

  async remove() {
    this.busy = true;
    try {
      await invoke("remove_extra_guide", { sourceId: this.source.id });
      this.toast.success("Your own TV guide is removed");
      this.activeModal.close();
    } catch (e) {
      this.error.handleError(e, "The guide couldn't be removed");
    }
    this.busy = false;
  }
}
