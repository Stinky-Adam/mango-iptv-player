import { Component, EventEmitter, Input, Output } from "@angular/core";
import { getSortTypeText, SORT_TYPES, SortType } from "../../models/sortType";

@Component({
  selector: "app-sort-button",
  templateUrl: "./sort-button.component.html",
})
export class SortButtonComponent {
  getText = getSortTypeText;
  @Input() sortTypes = SORT_TYPES;
  @Input({ required: true }) current!: SortType;
  @Output() choose = new EventEmitter<SortType>();
}
