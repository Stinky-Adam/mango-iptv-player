import { Component, EventEmitter, Output } from "@angular/core";
import { NgbActiveModal } from "@ng-bootstrap/ng-bootstrap";
import { invoke } from "@tauri-apps/api/core";
import { ErrorService } from "../error.service";
import { MemoryService } from "../memory.service";
import { getHomeRows, HomeRow, MAX_NAME, setHomeOrder, setHomeRow, showsHomeRow } from "../models/settings";

/** Turns the rows of the home page on and off and puts them in another order, which changes right behind it. The settings have the same switches. */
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
      <div class="order">
        <span>Drag to change the order</span>
        @if (memory.Settings.home_order) {
          <button (click)="resetOrder()">Back to the normal order</button>
        }
      </div>
      <div class="rows" [appReorder]="true" (move)="move($event.from, $event.to)" (dropped)="saveOrder()" (cancelled)="undoMoves()">
        @for (row of rows; track row.id; let i = $index) {
          <div class="item">
            <span
              class="grip"
              role="button"
              tabindex="0"
              title="Drag to move, or use the up and down keys"
              [attr.aria-label]="'Move ' + row.name"
              (keydown.arrowup)="step($event, i, -1)"
              (keydown.arrowdown)="step($event, i, 1)"
            ><app-icon name="grip"></app-icon></span>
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
          </div>
        }
      </div>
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

    .order {
      display: flex;
      justify-content: space-between;
      padding: 0.9rem 0 0.35rem;
      border-top: 1px solid var(--line);
      color: var(--muted);
      font-size: 0.86rem;
    }

    .order button {
      padding: 0;
      border: 0;
      color: var(--accent);
      background: none;
    }

    .order button:hover {
      text-decoration: underline;
    }

    /* Where the rows are is measured from here, also when it's scrolled */
    .rows {
      position: relative;
    }

    .item {
      display: flex;
      align-items: center;
      gap: 0.35rem;
      border-bottom: 1px solid var(--line);
    }

    .item:last-child {
      border-bottom-color: transparent;
    }

    .item label {
      flex: 1;
      min-width: 0;
    }

    .item.reorder-copy {
      border-color: transparent;
      background: var(--raised-hover);
    }

    .grip {
      display: flex;
      align-self: stretch;
      align-items: center;
      margin-left: -0.5rem;
      padding: 0 0.4rem;
      border-radius: 8px;
      color: var(--faint);
      font-size: 1.15rem;
      cursor: grab;
      touch-action: none;
    }

    .item:hover .grip {
      color: var(--text);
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
  readonly maxName = MAX_NAME;
  @Output() changed = new EventEmitter<void>();
  /** One after the other, so the last choice is the one that's kept. */
  private saving = Promise.resolve();
  rows = getHomeRows(this.memory.Settings);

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

  move(from: number, to: number) {
    const rows = [...this.rows];
    rows.splice(to, 0, ...rows.splice(from, 1));
    this.rows = rows;
  }

  /** With the keyboard. */
  step(event: Event, from: number, by: -1 | 1) {
    event.preventDefault();
    event.stopPropagation();
    if (!this.rows[from + by]) return;
    const grip = event.target as HTMLElement;
    this.move(from, from + by);
    this.saveOrder();
    // It loses the focus when it moves in the page.
    setTimeout(() => grip.focus());
  }

  undoMoves() {
    this.rows = getHomeRows(this.memory.Settings);
  }

  saveOrder() {
    setHomeOrder(
      this.memory.Settings,
      this.rows.map((x) => x.id),
    );
    this.save();
  }

  resetOrder() {
    this.memory.Settings.home_order = null;
    this.undoMoves();
    this.save();
  }

  private save() {
    const settings = { ...this.memory.Settings };
    this.saving = this.saving
      .then(() => invoke<void>("update_settings", { settings }))
      .catch((e) => this.error.handleError(e));
  }
}
