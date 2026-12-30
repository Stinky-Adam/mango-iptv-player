import { Component, OnDestroy, ViewChild } from "@angular/core";
import { MatMenuTrigger } from "@angular/material/menu";
import { Subscription } from "rxjs";
import { ChannelActionsService } from "../channel-actions.service";
import { ReminderQuestion, ReminderService } from "./reminder.service";

/** When to be reminded of a programme. There is one, for every bell in the app. */
@Component({
  selector: "app-reminder-menu",
  template: `
    <div
      style="visibility: hidden; position: fixed"
      [style.left.px]="question?.x"
      [style.top.px]="question?.y"
      [matMenuTriggerFor]="menu"
    ></div>
    <mat-menu #menu="matMenu">
      <ng-template matMenuContent>
        @if (question; as asked) {
          <div class="title">Remind me</div>
          @for (minutes of reminders.getChoices(asked.programme); track minutes) {
            <button mat-menu-item (click)="reminders.set(asked.channel, asked.programme, minutes)">
              <span class="choice">
                {{ reminders.describe(minutes) }}
                @if (reminders.get(asked.channel, asked.programme) === minutes) {
                  <app-icon name="check"></app-icon>
                }
              </span>
            </button>
          }
          @if (reminders.getMost(asked.programme); as most) {
            <!-- The menu otherwise closes with a click, and takes the keys -->
            <form ngNoForm (click)="$event.stopPropagation()" (keydown)="onKey($event)" (submit)="setOwn($event, own, asked)">
              <input
                #own
                type="number"
                class="form-control"
                required
                min="1"
                step="1"
                placeholder="10"
                aria-label="Your own number of minutes"
                [max]="most"
                [value]="reminders.getOwn(asked.channel, asked.programme) ?? ''"
              />
              minutes before
              <button type="submit" class="btn btn-primary" title="Set this reminder">Set</button>
            </form>
          }
          @if (reminders.has(asked.channel, asked.programme)) {
            <mat-divider></mat-divider>
            <button mat-menu-item (click)="reminders.remove(asked.channel, asked.programme)">Remove reminder</button>
          }
        }
      </ng-template>
    </mat-menu>
  `,
  styles: `
    .title {
      padding: 0.35rem 0.7rem 0.3rem;
      color: var(--muted);
      font-size: 0.82rem;
    }

    .choice {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 1rem;
    }

    .choice app-icon {
      color: var(--accent);
    }

    form {
      display: flex;
      align-items: center;
      gap: 0.5rem;
      padding: 0.35rem 0.7rem;
      font-size: 0.92rem;
      white-space: nowrap;
    }

    input {
      width: 4.4rem;
      padding: 0.25rem 0.45rem;
      font-size: inherit;
    }

    form .btn {
      padding: 0.25rem 0.7rem;
      font-size: inherit;
    }
  `,
})
export class ReminderMenuComponent implements OnDestroy {
  question?: ReminderQuestion;
  @ViewChild(MatMenuTrigger, { static: true }) trigger!: MatMenuTrigger;
  private subscription: Subscription;

  constructor(
    public reminders: ReminderService,
    actions: ChannelActionsService,
  ) {
    this.subscription = reminders.asked.subscribe((question) => {
      this.question = question;
      // The menu opens at a spot that has to move there first.
      setTimeout(() => actions.openMenu(this.trigger));
    });
  }

  onKey(event: KeyboardEvent) {
    if (event.key !== "Escape") event.stopPropagation();
  }

  /** The browser only submits it with a number that is possible, and otherwise says why not. */
  setOwn(event: Event, own: HTMLInputElement, { channel, programme }: ReminderQuestion) {
    event.preventDefault();
    this.trigger.closeMenu();
    this.reminders.set(channel, programme, own.valueAsNumber);
  }

  ngOnDestroy() {
    this.subscription.unsubscribe();
  }
}
