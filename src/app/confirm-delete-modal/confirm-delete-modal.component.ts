import { Component, ElementRef, OnDestroy } from "@angular/core";
import { NgbActiveModal } from "@ng-bootstrap/ng-bootstrap";
import { invoke } from "@tauri-apps/api/core";
import { BackupService } from "../backup.service";
import { ErrorService } from "../error.service";
import { MemoryService } from "../memory.service";

const WAIT_SECONDS = 5;

/** Asks three times, in three different ways, so it can't happen by accident. */
@Component({
  selector: "app-confirm-delete-modal",
  templateUrl: "./confirm-delete-modal.component.html",
  styleUrl: "./confirm-delete-modal.component.css",
})
export class ConfirmDeleteModalComponent implements OnDestroy {
  readonly word = "DELETE";
  step = 1;
  typed = "";
  /** Seconds until the last button works. */
  wait = WAIT_SECONDS;
  loading = false;
  private timer?: ReturnType<typeof setInterval>;

  constructor(
    public activeModal: NgbActiveModal,
    public backup: BackupService,
    public memory: MemoryService,
    private error: ErrorService,
    private el: ElementRef<HTMLElement>,
  ) {}

  ngOnDestroy() {
    clearInterval(this.timer);
  }

  get typedRight(): boolean {
    return this.typed.trim().toUpperCase() === this.word;
  }

  askWord() {
    this.step = 2;
    // After the box is on the page.
    setTimeout(() => this.el.nativeElement.querySelector<HTMLElement>("#word")?.focus());
  }

  askLast() {
    if (!this.typedRight) return;
    this.step = 3;
    this.timer = setInterval(() => {
      if (--this.wait === 0) clearInterval(this.timer);
    }, 1000);
  }

  async delete() {
    if (this.step !== 3 || this.wait > 0) return;
    this.loading = true;
    try {
      await invoke("delete_database");
    } catch (e) {
      this.error.handleError(e);
    }
    this.loading = false;
  }
}
