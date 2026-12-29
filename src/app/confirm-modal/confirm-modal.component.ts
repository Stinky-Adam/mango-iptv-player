import { Component } from "@angular/core";
import { NgbActiveModal } from "@ng-bootstrap/ng-bootstrap";
import { IconName } from "../icon/icon.component";

export class Question {
  title!: string;
  text!: string;
  /** What the buttons do, such as "Delete" and "Keep". */
  ok!: string;
  cancel = "Cancel";
  icon: IconName = "trash";
  /** When something is lost: the button is then red. */
  danger = true;
}

/** Opened with ConfirmService. */
@Component({
  selector: "app-confirm-modal",
  templateUrl: "./confirm-modal.component.html",
  styleUrl: "./confirm-modal.component.css",
})
export class ConfirmModalComponent {
  question = new Question();

  constructor(public activeModal: NgbActiveModal) {}
}
