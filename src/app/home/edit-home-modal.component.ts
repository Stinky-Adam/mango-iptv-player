import { Component, EventEmitter, Output } from "@angular/core";
import { NgbActiveModal } from "@ng-bootstrap/ng-bootstrap";
import { invoke } from "@tauri-apps/api/core";
import { ErrorService } from "../error.service";
import { MemoryService } from "../memory.service";
import { HOME_ROWS, HomeRow, MAX_NAME, setHomeRow, showsHomeRow } from "../models/settings";

/** Turns the rows of the home page on and off, which changes right behind it. The settings have the same switches. */
@Component({
  selector: "app-edit-home-modal",
  template: `
    <div class="modal-header">
      <h4 class="modal-title">Edit Homepage</h4>
      <button class="round" title="Close (Esc)" (click)="activeModal.close('close')"><app-icon name="close"></app-icon></button>
    </div>
    <div class="modal-body">
      <label>
        <span>Your first name<small>For the greeting. {{ 'It stays on this PC' | own }}</small></span>
        <input
          #nameBox
          class="form-control"
          autocomplete="off"
          spellcheck="false"
          [maxLength]="maxName"
          [value]="memory.Settings.first_name ?? ''"
          (input)="rename(nameBox.value)"
          (keydown.enter)="activeModal.close('close')"
        />
      </label>
      @for (row of rows; track row.id) {
        <label>
          <span>{{ row.name }}<small>{{ row.about }}</small></span>
          <span class="form-switch">
            <input
              #rowBox
              class="form-check-input"
              type="checkbox"
              [checked]="shows(row.id)"
              (change)="toggle(row.id, rowBox.checked)"
            />
          </span>
        </label>
      }
    </div>
    <div class="modal-footer">
      <button class="btn btn-primary" (click)="activeModal.close('close')">Done</button>
    </div>
  `,
  styles: `
    .modal-title {
      flex: 1;
    }

    .modal-body {
      padding-bottom: 0;
    }

    label {
      display: flex;
      align-items: center;
      gap: 1.5rem;
      padding: 0.6rem 0;
      cursor: pointer;
    }

    label + label {
      border-top: 1px solid var(--line);
    }

    label > span:first-child {
      flex: 1;
    }

    small {
      display: block;
      color: var(--muted);
    }

    .form-control {
      width: 11rem;
    }

    .form-switch {
      display: flex;
      padding: 0;
    }

    .form-check-input {
      float: none;
      margin: 0;
    }
  `,
})
export class EditHomeModalComponent {
  readonly rows = HOME_ROWS;
  readonly maxName = MAX_NAME;
  @Output() changed = new EventEmitter<void>();
  /** One after the other, so the last choice is the one that's kept. */
  private saving = Promise.resolve();

  constructor(
    public activeModal: NgbActiveModal,
    public memory: MemoryService,
    private error: ErrorService,
  ) {}

  shows(row: HomeRow): boolean {
    return showsHomeRow(this.memory.Settings, row);
  }

  rename(name: string) {
    this.memory.Settings.first_name = name.trim();
    this.save();
  }

  toggle(row: HomeRow, shown: boolean) {
    setHomeRow(this.memory.Settings, row, shown);
    this.changed.emit();
    this.save();
  }

  private save() {
    const settings = { ...this.memory.Settings };
    this.saving = this.saving
      .then(() => invoke<void>("update_settings", { settings }))
      .catch((e) => this.error.handleError(e));
  }
}
