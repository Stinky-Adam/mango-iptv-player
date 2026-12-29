import { Component, ElementRef, EventEmitter, Input, Output, ViewChild } from "@angular/core";
import { Router } from "@angular/router";
import { MatMenuTrigger } from "@angular/material/menu";
import { ChannelActionsService } from "../channel-actions.service";
import { IconName } from "../icon/icon.component";
import { Category } from "../models/library";
import { MediaType } from "../models/mediaType";
import { ViewMode } from "../models/viewMode";
import { CategoryGroup, groupCategories } from "../names";
import { UpdateService } from "../update.service";
import { VpnService } from "../vpn/vpn.service";
import { SavedPage, SavedService } from "../saved/saved.service";

interface Section {
  type: MediaType;
  name: string;
  /** Above its categories. */
  heading: string;
  icon: IconName;
}

export const SECTIONS: Section[] = [
  { type: MediaType.livestream, name: "Live TV", heading: "Live TV Categories", icon: "tv" },
  { type: MediaType.movie, name: "Movies", heading: "Movie Categories", icon: "film" },
  { type: MediaType.serie, name: "Series", heading: "Series Categories", icon: "series" },
];

@Component({
  selector: "app-sidebar",
  templateUrl: "./sidebar.component.html",
  styleUrl: "./sidebar.component.css",
})
export class SidebarComponent {
  sections = SECTIONS;
  /** At the bottom, two next to each other. */
  pages: { page: SavedPage; name: string; icon: IconName }[] = [
    { page: "recordings", name: "Recordings", icon: "record" },
    { page: "downloads", name: "Downloads", icon: "download" },
  ];
  views: { view: ViewMode; name: string; icon: IconName }[] = [
    { view: ViewMode.History, name: "History", icon: "history" },
    { view: ViewMode.Hidden, name: "Hidden", icon: "hidden" },
  ];
  viewMode = ViewMode;
  groups: CategoryGroup<Category>[] = [];
  /** Titles of the groups that are unfolded. */
  unfolded = new Set<string>();
  clicked?: Category;
  position = { x: 0, y: 0 };

  @Input() atHome = false;
  @Input({ required: true }) section!: MediaType;
  @Input({ required: true }) view!: ViewMode;
  @Input() category?: number;
  @Input() totals: Record<number, number> = {};
  @Output() chooseHome = new EventEmitter<void>();
  @Output() chooseSection = new EventEmitter<MediaType>();
  @Output() chooseView = new EventEmitter<ViewMode>();
  @Output() chooseCategory = new EventEmitter<Category>();
  @Output() hideCategory = new EventEmitter<Category>();
  @Output() refresh = new EventEmitter<void>();
  @ViewChild(MatMenuTrigger, { static: true }) menu!: MatMenuTrigger;

  constructor(
    public router: Router,
    public saved: SavedService,
    public vpn: VpnService,
    public update: UpdateService,
    private actions: ChannelActionsService,
    private element: ElementRef<HTMLElement>,
  ) {}

  @Input() set categories(categories: Category[]) {
    this.groups = groupCategories(categories);
    this.element.nativeElement.querySelector(".categories")?.scrollTo({ top: 0 });
  }

  get heading(): string {
    return SECTIONS.find((x) => x.type === this.section)?.heading ?? "Categories";
  }

  async toggleVpn(box: HTMLInputElement) {
    await this.vpn.setOn(box.checked);
    // If it didn't work, the box has to go back too.
    box.checked = this.vpn.status.on;
  }

  isOpen(group: CategoryGroup<Category>): boolean {
    return !group.title || this.unfolded.has(group.title);
  }

  toggle(title: string) {
    if (!this.unfolded.delete(title)) this.unfolded.add(title);
  }

  /** A folded group still shows that the category in use is inside. */
  holdsCurrent(group: CategoryGroup<Category>): boolean {
    return group.categories.some(({ category }) => category.id === this.category);
  }

  isView(view: ViewMode): boolean {
    return !this.saved.page && !this.atHome && this.view === view;
  }

  isSection(type: MediaType): boolean {
    return (
      !this.saved.page &&
      !this.atHome &&
      this.section === type &&
      (this.view === ViewMode.All || this.view === ViewMode.Categories)
    );
  }

  openMenu(event: MouseEvent, category: Category) {
    event.preventDefault();
    this.clicked = category;
    this.position = { x: event.clientX, y: event.clientY };
    setTimeout(() => this.actions.openMenu(this.menu));
  }

  // Not written in the template itself, as Angular 17 can't use ?? there.
  getKey(group: (typeof this.groups)[number]) {
    return group.title ?? group.categories[0].category.id;
  }
}
