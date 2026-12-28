import { Directive, ElementRef, EventEmitter, NgZone, OnDestroy, OnInit, Output } from "@angular/core";

/** Tells once that something comes into view, or almost. */
@Directive({ selector: "[appSeen]" })
export class SeenDirective implements OnInit, OnDestroy {
  @Output("appSeen") seen = new EventEmitter<void>();
  private watcher?: IntersectionObserver;

  constructor(
    private element: ElementRef<HTMLElement>,
    private zone: NgZone,
  ) {}

  ngOnInit() {
    this.zone.runOutsideAngular(() => {
      this.watcher = new IntersectionObserver(
        ([entry]) => {
          if (!entry.isIntersecting) return;
          this.watcher?.disconnect();
          this.zone.run(() => this.seen.emit());
        },
        { rootMargin: "300px" },
      );
      this.watcher.observe(this.element.nativeElement);
    });
  }

  ngOnDestroy() {
    this.watcher?.disconnect();
  }
}
