import { Injectable } from "@angular/core";
import { NgbModal } from "@ng-bootstrap/ng-bootstrap";
import { ToastrService } from "ngx-toastr";
import { ErrorModalComponent } from "./error-modal/error-modal.component";
import { take } from "rxjs";
import { publicDir } from "@tauri-apps/api/path";

/** Problems and explanations take longer to read than a confirmation. */
export const PROBLEM_MS = 5000;
const WITH_BUTTON = { toastClass: "ngx-toastr with-button", timeOut: 10000 };

@Injectable({
  providedIn: "root",
})
export class ErrorService {
  constructor(
    private toastr: ToastrService,
    private modal: NgbModal,
  ) {}

  public handleError(e: any, message?: string) {
    let error = e as string;
    console.error(error);
    this.toastr
      .error(
        message
          ? message + ". Click here for more info"
          : "Something went wrong. Click here for more info",
        undefined,
        { timeOut: PROBLEM_MS },
      )
      .onTap.pipe(take(1))
      .subscribe(() => this.showError(error));
  }

  private showError(error: string) {
    const modalRef = this.modal.open(ErrorModalComponent, { backdrop: "static", size: "xl" });
    modalRef.componentInstance.name = "ErrorModal";
    modalRef.componentInstance.error = error;
  }

  public info(message: string, timeOut = PROBLEM_MS) {
    this.toastr.info(message, undefined, { timeOut });
  }

  /** Takes away the messages, which can cover buttons. */
  public clear() {
    this.toastr.clear();
  }

  public success(message: string) {
    this.toastr.success(message);
  }

  /** A message with a button under it. Clicking anywhere on it works too. */
  public successWithButton(message: string, button: string, onClick: () => void) {
    this.toastr.success(button, message, WITH_BUTTON).onTap.pipe(take(1)).subscribe(onClick);
  }

  public problemWithButton(message: string, button: string, onClick: () => void) {
    this.toastr.error(button, message, WITH_BUTTON).onTap.pipe(take(1)).subscribe(onClick);
  }
}
