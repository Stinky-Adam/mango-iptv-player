import { Injectable } from "@angular/core";
import { NgbModal } from "@ng-bootstrap/ng-bootstrap";
import { ConfirmModalComponent, Question } from "./confirm-modal/confirm-modal.component";
import { MemoryService } from "./memory.service";

@Injectable({ providedIn: "root" })
export class ConfirmService {
  constructor(
    private modal: NgbModal,
    private memory: MemoryService,
  ) {}

  /** Esc and a click next to it mean no. */
  async ask(question: Pick<Question, "title" | "text" | "ok"> & Partial<Question>): Promise<boolean> {
    const modal = this.modal.open(ConfirmModalComponent, { keyboard: false, centered: true });
    Object.assign(modal.componentInstance.question, question);
    this.memory.addModal(modal);
    return modal.result.then(
      (answer) => answer === true,
      () => false,
    );
  }
}
