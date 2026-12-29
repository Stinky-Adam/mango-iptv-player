import { Injectable } from "@angular/core";
import { Source } from "./models/source";
import { Subject } from "rxjs";
import { MatMenuTrigger } from "@angular/material/menu";
import { ToastrService } from "ngx-toastr";
import { ErrorService } from "./error.service";
import { NgbModalRef } from "@ng-bootstrap/ng-bootstrap";
import { invoke } from "@tauri-apps/api/core";
import { EPGNotify } from "./models/epgNotify";
import { Settings } from "./models/settings";
import { LAST_SEEN_VERSION } from "./models/localStorage";

@Injectable({
  providedIn: "root",
})
export class MemoryService {
  constructor(
    private toastr: ToastrService,
    private error: ErrorService,
  ) {
    invoke("is_container").then((val) => (this.IsContainer = val as boolean));
  }

  /** The pop-up that is on top. */
  get ModalRef(): NgbModalRef | undefined {
    return this.modals.at(-1);
  }

  /** Until it closes. A question can be on top of another pop-up. */
  addModal(modal: NgbModalRef) {
    this.modals.push(modal);
    const forget = () => (this.modals = this.modals.filter((x) => x !== modal));
    modal.result.then(forget, forget);
  }

  public Sources: Map<number, Source> = new Map();
  public currentContextMenu?: MatMenuTrigger;
  public Loading = false;
  public Refresh: Subject<boolean> = new Subject();
  public RefreshSources: Subject<boolean> = new Subject();
  public AddingAdditionalSource = false;
  public Playing: Set<string> = new Set();
  public CustomSourceIds: Set<number> = new Set();
  public XtreamSourceIds: Set<number> = new Set();
  private modals: NgbModalRef[] = [];
  /** How many minutes before the start, by the id that ReminderService gives them. */
  public reminders = new Map<string, number>();
  public LoadingNotification: boolean = false;
  public AppVersion?: string;
  public IsContainer?: boolean;
  public Settings = new Settings();

  async tryIPC<T>(
    successMessage: string,
    errorMessage: string,
    action: () => Promise<T>,
  ): Promise<boolean> {
    this.Loading = true;
    let error = false;
    try {
      await action();
      this.toastr.success(successMessage);
    } catch (e) {
      this.error.handleError(e, errorMessage);
      error = true;
    }
    this.Loading = false;
    return error;
  }

  async loadReminders() {
    const reminders = await invoke<EPGNotify[]>("get_reminders");
    this.reminders = new Map(reminders.map((x) => [x.epg_id, x.minutes_before]));
  }

  updateVersion() {
    if (this.AppVersion) localStorage.setItem(LAST_SEEN_VERSION, this.AppVersion);
  }
}
