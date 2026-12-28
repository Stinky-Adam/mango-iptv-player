import { Component, Input } from "@angular/core";

@Component({
  selector: "app-loading",
  template: `<div class="circle"></div>
    @if (text) {
      <p>{{ text }}</p>
    }`,
  styleUrl: "./loading.component.css",
})
export class LoadingComponent {
  @Input() text = "";
}
