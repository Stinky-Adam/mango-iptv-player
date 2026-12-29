import { Component, OnDestroy } from "@angular/core";
import { NgbActiveModal } from "@ng-bootstrap/ng-bootstrap";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { ToastrService } from "ngx-toastr";
import { ErrorService } from "../error.service";
import { ConfirmService } from "../confirm.service";
import { AddedGuide, GuideInfo } from "../models/library";
import { Source } from "../models/source";

/** Adds TV guides to a playlist, by link or file, and removes them. */
@Component({
  selector: "app-extra-guide-modal",
  templateUrl: "./extra-guide-modal.component.html",
  styleUrl: "./extra-guide-modal.component.css",
})
export class ExtraGuideModalComponent implements OnDestroy {
  source!: Source;
  address = "";
  /** Those the playlist has. */
  guides: AddedGuide[] = [];
  busy = false;
  problem?: string;
  /** What it did, once it works. */
  added?: AddedGuide;
  private closed = false;

  constructor(
    public activeModal: NgbActiveModal,
    private toast: ToastrService,
    private error: ErrorService,
    private confirm: ConfirmService,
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
      const known = this.guides;
      await this.load();
      // One that was there already is only fetched again.
      const address = this.address.trim();
      this.added = this.guides.find((x) => !known.some((y) => y.key === x.key)) ?? this.guides.find((x) => x.address === address);
      this.address = "";
      // It carries on when this is closed.
      if (this.closed) this.toast.success("Your own TV guide is added");
    } catch (e) {
      this.problem = String(e);
      if (this.closed) this.toast.error(this.problem, "Your own TV guide isn't added");
    }
    this.busy = false;
  }

  private async load() {
    this.guides = (await invoke<GuideInfo>("get_guide_info", { sourceId: this.source.id })).guides;
  }

  /** Asks, as the next one moves to the place of the one that is gone. */
  async remove(guide: AddedGuide) {
    const sure = await this.confirm.ask({
      title: "Remove this TV guide?",
      text: `Channels that use "${guide.name}" go back to another guide, if there is one. You can add it again later.`,
      ok: "Remove",
    });
    if (!sure) return;
    this.busy = true;
    this.added = undefined;
    try {
      await invoke("remove_extra_guide", { key: guide.key });
      await this.load();
      this.toast.success(`"${guide.name}" is removed`);
    } catch (e) {
      this.error.handleError(e, "The guide couldn't be removed");
    }
    this.busy = false;
  }
}
