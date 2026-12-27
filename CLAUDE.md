# MangoIPTV

Turning a fork of Fred TV / Open TV (Tauri 2, Rust, Angular 17, mpv) into a personal
Windows app called **MangoIPTV**. Goals: fast, reliable, smooth.

- Fork (public): https://github.com/Stinky-Adam/mango-iptv (branch `main`)
- Original project: https://github.com/Fredolx/open-tv (GPL-2.0)

## Always

- The owner is a complete beginner: explain in plain English.
- One stage at a time. Stop for the owner's OK after each stage.
- Make small changes, check they work, and commit once the owner is happy.
- Push only to the fork, never the original project.
- Keep the GPL licence and the original credits.
- The fork is public. Never ask for IPTV login details in chat, print them or commit them.
  The owner enters them in the app.
- Never touch the installed Fred TV or its data.
- Ask before installing anything; warn about Windows pop-ups and restarts.
- Keep this file's progress section up to date.

## Plan

### Stage 1: Setup
- Check for Git, Node 20, Rust, Microsoft C++ Build Tools, mpv, ffmpeg, yt-dlp. Install
  what's missing, asking first.
- Clone the fork into this folder.
- BEFORE the first run, change the app identifier and all data, cache and log paths to
  MangoIPTV ones, so it never touches the installed Fred TV.
- Run `npm install`, then `npm run tauri dev`, and keep it running for live changes.

### Stage 2: Video inside the app
- On a new git branch, test `tauri-plugin-libmpv` so streams play in the app window.
- Video resizes smoothly with the window and keeps its shape. Full screen on double-click
  or F, Esc to exit.
- Start with one channel. Report honestly how smooth and stable it is before going further.
- If it works: play, volume, subtitle and audio controls that fade out, and a corner player
  while browsing. Recording, reconnecting and stream limits must still work.
- Keep the separate mpv window as a fallback setting.

### Stage 3: Redesign
- Ask for the mockup images, then match them: dark purple, mango orange accent, left
  sidebar, large channel cards, side panel with now/next, Watch, Record and reminders, and
  a poster page for movies and series.
- Mockups say "YourTV"; use "MangoIPTV".
- Original icon: a mango with a play button cut into it. Show a few options first.
- Replace the Fred TV name in the window title, installer, menus and README, but keep the
  original credits.
- Handle missing logos, posters and guide data neatly.
- Keep search, favourites, history, categories, hidden channels, sorting, settings and
  keyboard shortcuts.

### Stage 4: Finish
- Test with a large playlist and fix anything slow.
- Suggest whether to upgrade Angular, but don't start without asking.
- Build a Windows installer that works without Claude Code.

## Progress

- [x] Stage 1: checked which tools are installed
- [x] Stage 1: installed Node 20 and Rust
- [x] Stage 1: installed Microsoft C++ Build Tools
- [x] Stage 1: cloned the fork
- [x] Stage 1: separate identifier and data, cache, log and recording paths
- [x] Stage 1: first run; database confirmed in `%APPDATA%\MangoIPTV`
- [x] Stage 1: owner added their login and confirmed a channel plays
- [x] Stage 2: one-channel test on branch `stage2-embedded-video`: a real 1080p50 channel
      plays in the window (first ~20 seconds: no dropped frames).
- [x] Stage 2: owner confirmed smooth resizing, sound and no buffering
- [x] Stage 2: full screen and fading play, volume, subtitle, audio and rewind controls.
      Keys: F and Esc full screen, left/right skip 10 seconds, up/down volume
- [ ] Stage 2: longer play test
- [ ] Stage 2: corner player, recording, reconnecting, stream limits, fallback setting

## Notes

- This project's Node 20 is in `%USERPROFILE%\.mangoiptv-tools\node20`. Put it first on
  PATH before running npm. Rust is in `%USERPROFILE%\.cargo\bin`.
- All app folders come from `src-tauri/src/app_dirs.rs`; never call `ProjectDirs::from`
  anywhere else.

- `Cargo.toml` needs Rust 1.95 or newer.
- The system Node is v24 and other projects on this PC use it: don't replace it. Use a
  separate Node 20 for this project only.
- Fred TV's existing data folders, never to be touched: `%APPDATA%\fredol`,
  `%LOCALAPPDATA%\fredol`, `%LOCALAPPDATA%\dev.fredol.open-tv`.
- In-window video: `src-tauri/src/embedded.rs` and `src/app/embedded-player/`. It uses the
  same mpv options as the separate window (`mpv::get_play_args`).
- The build needs `libmpv-2.dll` and `libmpv-wrapper.dll` in `src-tauri/lib/` (not in git).
  Sources: zhongfly/mpv-winbuild `mpv-dev-lgpl-x86_64` (2026-12-27-5338090dfa) and
  nini22P/libmpv-wrapper v0.1.1. Ask before downloading and verify the checksums.
- Never log stream addresses or mpv arguments: they contain the owner's login.
- Never read or observe an mpv property in the "node" format: libmpv-wrapper 0.1.1 overwrites
  memory and crashes the app. Ask for "string" and parse the JSON.
- Rewinding uses mpv's in-memory buffer: 768 MiB behind, 1 GiB ahead (`embedded.rs`).
- Development builds print `[embedded stats]` lines (dropped frames, fps) every 5 seconds.
