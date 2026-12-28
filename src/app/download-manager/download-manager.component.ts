import { Component } from "@angular/core";
import { SavedFile, SavedService } from "../saved/saved.service";

/** Shows how far the downloads are while something else is on the page. */
@Component({
  selector: "app-download-manager",
  templateUrl: "./download-manager.component.html",
  styleUrl: "./download-manager.component.css",
})
export class DownloadManagerComponent {
  constructor(public saved: SavedService) {}

  /** The one that is busy, or else the next. */
  get current(): SavedFile | undefined {
    const files = this.saved.unfinished;
    return files.find((x) => x.id === this.saved.progress?.id) ?? files[0];
  }
}
