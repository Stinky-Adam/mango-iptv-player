import { Component, EventEmitter, Input, NgZone, OnDestroy, Output } from "@angular/core";
import { Channel as News, invoke } from "@tauri-apps/api/core";
import { PlayerService } from "../embedded-player/player.service";
import { ErrorService } from "../error.service";
import { MediaType } from "../models/mediaType";
import { ON_MAC } from "../platform";

/** Matches `News` in src-tauri/src/voice/mod.rs */
type VoiceNews = { kind: "listening" } | { kind: "words"; text: string } | { kind: "level"; level: number };
/** Matches `Heard` in the same file. */
type Heard = { kind: "search"; text: string } | { kind: "nothing" | "no_microphone" | "not_installed" };

const WINDOWS_PROBLEMS = {
  nothing: "I didn't hear anything. If you did speak, check which microphone is chosen in Windows, under Settings > System > Sound",
  no_microphone:
    "Windows can't open a microphone. Is one connected? If so, check Settings > Privacy > Microphone in Windows",
  not_installed: "Voice search needs speech recognition, and this PC doesn't have it. You can add it in Windows, under Settings > Time & Language > Speech",
};
const MAC_PROBLEMS: typeof WINDOWS_PROBLEMS = {
  nothing: "I didn't hear anything. If you did speak, check which microphone is chosen in System Settings > Sound > Input",
  no_microphone:
    "Your Mac doesn't let the app listen. Look in System Settings > Privacy & Security, and turn on Mango IPTV Player under both Microphone and Speech Recognition",
  not_installed: "Voice search needs your Mac's speech recognition. Turn on Dictation in System Settings > Keyboard, and try again in a minute",
};
const PROBLEMS = ON_MAC ? MAC_PROBLEMS : WINDOWS_PROBLEMS;

/** Fills a search box with what somebody says. The computer does that itself, without the internet. */
@Component({
  selector: "app-voice-button",
  template: `
    <button
      type="button"
      [class.on]="on"
      [class.listening]="listening"
      [style.--level]="level"
      [title]="on ? 'Stop listening' : 'Search with your voice'"
      [attr.aria-pressed]="on"
      (click)="toggle()"
    >
      <app-icon name="microphone"></app-icon>
    </button>
  `,
  styles: `
    button {
      display: flex;
      align-items: center;
      justify-content: center;
      width: 2.5rem;
      height: 2.5rem;
      border: 0;
      border-radius: 10px;
      color: var(--muted);
      background: var(--box);
      transition: box-shadow 0.12s linear;
    }
    button:hover {
      color: var(--text);
      background: var(--box-hover);
    }
    .on,
    .on:hover {
      color: var(--accent);
      background: var(--box-hover);
    }
    /* The ring grows with how loud it is. */
    .listening,
    .listening:hover {
      color: var(--on-accent);
      background: var(--accent);
      box-shadow: 0 0 0 calc(2px + var(--level) * 5px) color-mix(in srgb, var(--accent) 38%, transparent);
    }
  `,
})
export class VoiceButtonComponent implements OnDestroy {
  /** What the search box looks through, so that names from there are understood better. */
  @Input() mediaTypes: MediaType[] = [];
  @Input() withGuide = false;
  /** Everything that was said so far, again and again while somebody speaks. */
  @Output() words = new EventEmitter<string>();

  on = false;
  /** The microphone is on. */
  listening = false;
  level = 0;
  private turn = 0;

  constructor(
    private zone: NgZone,
    private error: ErrorService,
    private player: PlayerService,
  ) {}

  ngOnDestroy() {
    this.cancel();
  }

  toggle() {
    if (this.on) this.stop();
    else this.listen();
  }

  /** Forgets whatever still comes. */
  cancel() {
    if (!this.on) return;
    this.turn++;
    this.stop();
    this.finish();
  }

  /** What was said so far still counts. */
  private stop() {
    this.listening = false;
    invoke("stop_listening").catch(() => undefined);
  }

  private async listen() {
    const turn = ++this.turn;
    this.on = true;
    // The microphone would hear the TV as well.
    this.player.hush(true);
    const news = new News<VoiceNews>();
    news.onmessage = (x) => this.zone.run(() => this.handle(x, turn));
    let stopped = false;
    try {
      const heard = await invoke<Heard>("listen", { mediaTypes: this.mediaTypes, withGuide: this.withGuide, news });
      if (turn !== this.turn) return;
      stopped = !this.listening;
      if (heard.kind === "search") this.words.emit(heard.text);
      else if (heard.kind !== "nothing" || !stopped) this.error.info(PROBLEMS[heard.kind], 9000);
    } catch (e) {
      if (turn === this.turn) this.error.handleError(e);
    } finally {
      if (turn === this.turn) this.finish();
    }
  }

  private handle(news: VoiceNews, turn: number) {
    if (turn !== this.turn || !this.on) {
      // It was stopped before it had really started.
      if (news.kind === "listening") invoke("stop_listening").catch(() => undefined);
      return;
    }
    if (news.kind === "listening") this.listening = true;
    else if (news.kind === "words") this.words.emit(news.text);
    else this.level = Math.min(1, news.level / 60);
  }

  private finish() {
    this.on = false;
    this.listening = false;
    this.level = 0;
    this.player.hush(false);
  }
}
