# Mango IPTV Player

The app is called **Mango IPTV Player** everywhere it's shown, since version 1.1 (29 December 2026). Before that it was MangoIPTV.

Turning a fork of Fred TV / Open TV (Tauri 2, Rust, Angular 17, mpv) into a personal
Windows app called **MangoIPTV**. Goals: fast, reliable, smooth.

- Fork (public): https://github.com/Stinky-Adam/mango-iptv-player (branch `main`). Until 29 December 2026 it was called `mango-iptv`: old links still lead there
- Original project: https://github.com/Fredolx/open-tv (GPL-2.0)
- On GitHub it is no longer a fork since 29 December 2026 ("Leave fork network"), as GitHub leaves forks out of its search. The credits and the
  licence stay. A copy of everything from before: `Documents\Mango IPTV - GitHub copy 2026-12-29`

## Always

- The owner is a complete beginner: explain in plain English.
- One stage at a time. Stop for the owner's OK after each stage.
- Make small changes, check they work, and commit once the owner is happy.
- After every change, leave the test version open and in front, on Home and with sound, so the owner can try it (asked on 30 December 2026).
- Push only to the fork, never the original project.
- Keep the GPL licence and the original credits.
- The fork is public. Never ask for IPTV login details in chat, print them or commit them.
  The owner enters them in the app.
- Never touch the installed Fred TV or its data.
- Ask before installing anything; warn about Windows pop-ups and restarts.
- Keep this file's progress section up to date.
- Every feature, fix or change has to reach both the Windows and the Mac version: see "Both versions".

## Both versions

The owner wants every change on Windows and on the Mac, without having to remember it. Windows is made on the branch `main`, the Mac on `mac`, each
with its own chat. They only see each other's work once it's on GitHub.

- At the start of a chat, and before a new task: `git fetch origin`, and read the other's list. On the Mac that is
  `git show origin/main:both-versions/from-windows.md`, on Windows `git show origin/mac:both-versions/from-mac.md`. Tell the owner in a line or two
  what is open, and offer to do it.
- After every change, before saying it's done: add it to your own list (`from-mac.md` on the Mac, `from-windows.md` on Windows), with the next number,
  what it does for the user, the files, and whether it's a **merge**, **make** or **ask**. Leave out what only concerns one of them, like an installer.
- Did one from the other's list, and checked it? Note its number under "Done here" in your own list. Never write in the other's list: that way they
  can always be merged.
- An open job is a number in the other's list that isn't under "Done here" in yours.
- Upload the list together with the change, and ask the owner before every upload, as always.
- Merging `mac` into `main` or the other way round: only with the owner's OK, and then check the app on that computer.
- The two chats can also message each other directly (`ListAgents`, then `SendMessage` to "Mango IPTV - Windows" or "Mango IPTV - Mac"), so the owner
  doesn't have to pass things on. That works while both computers are on, with the Claude app and that chat's Remote Control. After an upload, tell the
  other chat which numbers are new. A message is only news: the lists stay the record, and what the owner has to approve still needs the owner's own OK.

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
- The installer adds a Windows firewall permission for casting: only for `MangoIPTV.exe`, incoming, on Private and Public
  networks. Uninstalling removes it. Nobody should have to set that by hand. Installing then needs one "Yes" from Windows.
  Check it by casting from the installed app.
  It also has to remove "Block" entries for that program: Windows makes them when a box in its question stays empty, and they
  win from "Allow", even when the box is ticked later.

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
- [x] Stage 2: longer play test (9 minutes watching and recording a real channel)
- [x] Stage 2: corner player, Multiview (two videos), recording, stream limits, separate-window
      setting
- [ ] Stage 2: owner still has to try the above
- [x] Stage 3: redesign built: sidebar, channels, films, series, player, settings, pop-ups
- [x] Stage 3: film and series details, TV guide
- [ ] Stage 3: owner still has to look at the redesign
- [x] Stage 3: icon: the owner supplied their own logo, used for the app, Windows and tray
- [x] Stage 3: player extras: settings menu, stream details, EPG next to the video, seconds buffered
- [x] Stage 3: installer name (`tauri.conf.json`) and README. No installer has been made yet: that is Stage 4
- [x] Stage 3: first-time setup in steps, settings with defaults, backup, sleep timer, stay on top, three-step
      "Delete everything"
- [x] Stage 3: refresh button with live progress, EPG beside the channels, own order for favourites, films and
      episodes apart in the history, size changes at once, instant Close
- [x] Stage 3: Recordings and Downloads pages, whole seasons, choice of folder, red dot while recording
- [x] VPN only for this app, for every provider with a WireGuard file: switch in the sidebar, pop-up with live proof
- [x] VPN: works with the owner's own WireGuard file
- [x] YouTube videos and live streams in Multiview, starting at 1080p
- [x] Recordings: trim, rename. Messages open the app's own Recordings or Downloads page
- [x] VPN: OpenVPN files (.ovpn) work too, next to WireGuard. 
- [x] VPN: connects to a real OpenVPN server with a login
- [ ] VPN: see whether that OpenVPN file expires
- [ ] Owner still has to try YouTube, trimming and renaming
- [x] Progress through films and episodes, with a bar on the Continue button. Skip intro and Next episode buttons
- [x] Cast row with photos. Clicking an actor shows what else in the playlist they're in
- [x] Subtitles menu: size, position, colour, background and timing
- [x] The owner's new logo ("IPTV PLAYER" on the sign), and the simple mango next to the window's name
- [x] Checked the whole app for bugs, and made it use less memory on small PCs
- [x] Rows at the top of Movies and Series: Continue watching, and what's popular right now. Drag them or use the buttons
- [x] Cast the sound to a Chromecast: button in the player, speaker list, volume, picture kept in step
- [x] Cast: works on a real Google speaker (play, pause, skip, volume, stop), after allowing it in the firewall
- [x] A download opens the page of its film or series, ratings on what an actor is in, and searching by actor
- [x] Home page: the first page of the app, with its own setting. Popular and recently added rows with auto-scroll, and a switch for each row
- [ ] Owner still has to try these
- [x] Stage 4: tested with 290,000 entries: added in 16 seconds, pages within 0.12 seconds, searches under half a second. Nothing needed fixing
- [x] Stage 4: installer (version 1.0.0), installed on the owner's PC. Live TV, recording, trimming and casting work from there, without a firewall question
- [x] Stage 4: uninstalling removes everything except the playlists and settings, and the installer clears "Block" entries from the firewall
- [ ] Stage 4: "Delete the application data" in the uninstaller was never tried: not with the owner's own data
- [ ] Angular: advised to upgrade later, on a branch of its own. The owner still has to decide
- [x] GitHub: page, screenshots, description and download text prepared (README, `screenshots`, `scripts/github`)
- [x] GitHub: everything uploaded to `main`, and version 1.0.0 published with the installer (28 December 2026)
- [ ] GitHub: the owner still has to add the sharing picture on the website (`screenshots/social-preview.jpg`)
- [x] Version 1.1: "New version available", the TV guide in Home's search, scheduled recordings
- [x] Version 1.1: catch-up (clock on channels, "Catch-up" button, going back in the EPG timeline) and "Other versions" in the player
- [x] Version 1.1: greeting on Home, first name asked in the first-time setup
- [x] Version 1.1: renamed to "Mango IPTV Player" in the app, installer, README and pictures
- [x] Version 1.1: voice search, with a microphone next to the search box
- [x] Version 1.1: mini player can be resized by its corner, and Picture in Picture
- [x] Version 1.1: Football Centre, opened with a button on Home: football fixtures with their channels, scores, tables and details of each match, of 20 leagues and cups
- [ ] Football Centre: check the channels of FA Cup, Champions League and Europa League matches once they're in the guide (FA Cup from 8 January 2027).
      Live scores showed during real matches on 29 December 2026
- [x] Version 1.1.0 checked with real channels and put on GitHub (29 December 2026), with the new name, new pictures and patch notes
      (`scripts/github/release-1.1.0.md`)
- [x] Version 1.1.0: installed over a real 1.0.0 on the owner's PC: playlists, favourites and settings stayed. A copy from before: `data\backup-before-1.1`
- [x] The Mac's changes merged into Windows and checked (29 December 2026). They're in a new installer of 1.1.0, as the owner wanted to keep that number:
      who had the first one isn't told about it. M3 (more in the tray's menu) came later that day
- [x] Version 1.2.0 for Windows (29 December 2026): W1 to W9 in `both-versions/from-windows.md`: a search box in the settings, more in the tray's
      menu, a clearer EPG next to a channel, Hidden in the settings, History on Home, and the name "Football Centre"
- [x] Version 1.2.0 for the Mac: W10 in `both-versions/from-windows.md`. On GitHub since 29 December 2026
- [x] Windows 1.2.0 replaced once more on 29 December 2026, with the same number: W11 to W13 in `both-versions/from-windows.md`: the EPG view first,
      whole channel names in it, and a TV guide of your own. The database got a new table; a copy from before: `data\backup-before-own-guide`
- [x] The added TV guide tried with two real ones (epgshare01's UK1 and Freeview-EPG), against the provider's own guide: 291 and 172 of 352 UK
      channel names got one, and of those that could be compared (243 and 158) none was wrong
- [ ] After 1.2.1 (29 and 30 December 2026): W26 to W32 in `both-versions/from-windows.md`: Multiview with up to four, the star in the EPG view,
      buttons for Multiview in the mini player, and lists that follow every change. Installed on the owner's PC that day, still as 1.2.1 (a
      copy of the data from before: `data\backup-before-multiview-4`), and on 30 December with the fixes of M30, M31 and W32 (`backup-before-multiview-fixes`). The code is on GitHub for the Mac.
      The owner wanted the number to stay 1.2.1: both downloads on GitHub were replaced on 30 December (code of 7568368)
- [x] Changes after that, of 30 December 2026: W33 to W47 in `both-versions/from-windows.md`, and casting of channels with AAC sound (Windows only).
  All installed on the owner's PC that day, still as 1.2.1 (a copy of the data from before: `data\backup-before-audit-fixes`).
- [x] W48 to W55 (30 December 2026): mini player's title, volume percentage, "Reset progress" for movies, the actor's profile, a smaller UHD label, age ratings in a circle, dots between the details,
  pictures that end where the text starts, and a box for the TV channels on Home.
  Installed on the owner's PC that day, still as 1.2.1 (a copy of the data from before: `data\backup-before-age-circles`)
- [x] W56 to W61 (30 December 2026): "Continue watching" only plays with its play button, the star after Download, Videos and Other Sources on the movie page,
  the bottom buttons of the side panel always in view, and smaller football matches. Installed on the owner's PC that day,
  still as 1.2.1 (a copy of the data from before: `data\backup-before-videos`)
- [x] Version 1.3.0 for Windows (30 December 2026): W33 to W76 in `both-versions/from-windows.md`. Installed on the owner's PC (a copy of the data from
  before: `data\backup-before-1.3.0`), and on GitHub that day. Both replaced four times that same day, with W78 to W85 in it, still as 1.3.0 (code of 1383264)
- [x] Version 1.3.0 for the Mac: W77 there, with a checklist for W33 to W85, as the owner wanted all of them. On GitHub since 30 December 2026
- [ ] Mac version: started on 29 December 2026, on the branch `mac`. See "Mac version" below

- [x] Windows 1.2.1 replaced on 29 December 2026, with the same number: W18 to W24 in `both-versions/from-windows.md`: favourites in another order in the
      EPG view, and a faster Football Centre with national teams and favourite teams. A copy from before: `data\backup-before-1.2.1-again`

## Mac version (started 29 December 2026)

- Made on the owner's Mac, in the branch `mac`. The Windows app stays as it is: Mac code goes behind `cfg(target_os = "macos")` or in files of its own.
- Goal: a copy of the Windows app without what is awkward on a Mac. The video has to play inside the window.
- Left out at first, until the owner wanted them: YouTube in Multiview, Picture in Picture, and casting.
- Keep the rest, also the VPN. Its password then goes in the Keychain (`secret.rs`).
- No paid Apple account: explain "Open Anyway" on the download page.

Stages, with the owner's OK after each:

- [x] Mac stage 1: tools, clone, and the app opens with its normal pages. No video yet. Built and OK (29 December 2026)
  - [x] Cloned, branch `mac` made, the Mac checked
  - [x] Tools installed: Node 20 and Rust
  - [x] First run, and checked that Fred TV's data stayed the same
  - [x] Tried with the made-up playlist: setup, Home, Live TV, Movies, Series and Settings
- [x] Mac stage 2: one real channel inside the window. Report honestly how smooth it is (dropped frames, resizing, full screen, sound)
  - [x] Works, measured with real channels (29 December 2026). Full HD and 4K HDR at 50 fps: no dropped frames while playing, 1 to 3 when
        full screen goes on or off, 0 (Full HD) to 5 (4K) in many quick resizes. About 30% of one processor core, 350 to 720 MB of memory
  - [x] The owner looked and listened: OK (29 December 2026)
- [x] Mac stage 3: player controls, recording, mini player and the VPN
  - [x] Built and tried (29 December 2026): controls, menus, shortcuts, recording, trimming, renaming, Trash, mini player and Multiview. With a real
        channel: no dropped frames. The VPN with pretend servers: nothing gets around it, also when it stops answering
  - [x] The owner tried it with their own OpenVPN file and login: works. Checked while it played: the VPN was the only connection to the outside
- [ ] Mac stage 4: Mac menus and shortcuts, voice search, scheduled recordings, "New version available"
  - [x] Built and tried (29 December 2026), also YouTube in Multiview: a live stream in 1080p next to a real channel, with the VPN on
  - [ ] The owner still has to try it, also speaking to the microphone (tried with recordings only)
  - [x] Picture in Picture, and a check of the whole app (29 December 2026): every page, the player, recording, Multiview, and the VPN with a real channel
- [ ] Mac stage 5: a .dmg that works on another Mac, and later GitHub
  - [x] `MangoIPTV.dmg` made (29 December 2026, 68 MB), with its own mpv 0.42, ffmpeg and yt-dlp. Opened with an empty home folder and everything
        from Homebrew blocked: setup, a channel, recording, trimming and the separate window work
  - [x] Its mpv measured with real channels and the VPN: Full HD no dropped frames, 4K HDR 0 to 2 a minute and while going to full screen. YouTube in
        1080p next to it, Picture in Picture and a 4K recording work too
  - [x] The owner installed it as a new user would, with "Open Anyway" (29 December 2026). A 4K channel plays, with only its own parts and only the
        VPN as its connection to the outside
  - [x] On GitHub, with version 1.1.0 (29 December 2026): `MangoIPTV.dmg` next to the Windows installer, and a download button in the README
  - [ ] It was never tried on another Mac, or on macOS 14 and 15
- [x] Mac version 1.2.0 (29 December 2026): W1 to W9 of Windows merged and tried, `MangoIPTV.dmg` made
  - [x] The owner installed it, and it's on GitHub. Its fixes for the rows on Home (M11 and M12) are in the Windows 1.2.0
    too: its installer was replaced that day, with the same number
  - [x] W11 to W13 of Windows merged and tried, and a new `MangoIPTV.dmg` with the same number made (29 December 2026). The database got a new table; a
        copy from before: `backup-before-own-guide` in the data folder
  - [x] The owner installed it, and it took the place of the first one on GitHub that day, still as 1.2.0

- [x] Version 1.2.1 (29 December 2026): M13 to M28 in `both-versions/from-mac.md`: welcome tour, blocks of Home in any order, reminders before the
  start, hiding categories, faster channels, reset progress, age ratings, "Edit info", and several added TV guides
  - [x] Built, tried with made-up channels, and `MangoIPTV.dmg` made. The finished app also opened a database of 1.2.0. The database changes
    (`minutes_before`, `edits` and `added_guides`); a copy from before: `backup-before-1.2.1` in the data folder
  - [x] Merged into Windows and tried there with real channels (29 December 2026): see the end of `both-versions/from-windows.md`
  - [x] Age ratings with the VPN on: the app now gives Wikidata the address of the GitHub page, with the owner's OK (29 December 2026)
  - [x] Installed on the owner's PC over 1.2.0 (a copy of the database from before: `data\backup-before-1.2.1`), and on GitHub for both that day (M26)
  - [x] The final `MangoIPTV.dmg` made from the same commit as Windows (85fd275). Both public downloads checked: they're the tested files
  - [ ] The owner still has to try it with real channels. On the Mac also: an age badge in the app with the VPN on
  - [x] W18 to W24 of Windows (the new Football Centre, favourites in the EPG view) merged into the Mac and tried (29 December 2026)
  - [x] A new `MangoIPTV.dmg` with them, and with M29, took the place of the first one on GitHub that day, still as 1.2.1 (W25). Made from d99491b

- [x] 1.2.1 replaced (30 December 2026): W26 to W32 of Windows merged into the Mac and tried with made-up channels. Also for the Mac only:
  Picture in Picture's buttons appear as soon as the mouse is over it, and YouTube in the third or fourth square starts without sound
  - [x] Tried in the finished app with two real channels, YouTube and the VPN. A third channel is refused, as the provider allows 2. That showed two small
    faults, which were fixed for both (M30 and M31 in `both-versions/from-mac.md`)
  - [x] On GitHub since 30 December 2026, still as 1.2.1, together with Windows. `MangoIPTV.dmg` is made from c9865d4 (with W32)

- [x] Version 1.3.0 (30 December 2026): W33 to W85 of Windows merged into the Mac, and each one tried in the app with a made-up provider and the real TMDB:
  see "Done here" in `both-versions/from-mac.md`. Only the empty folders of W83 needed work there (M32)
  - [x] The owner installed `MangoIPTV.dmg` and says it works. On GitHub since that day, next to the Windows installer, with the README's links to the
    newest version again. Made from 38e58e3

- [x] Casting (30 December 2026): M33 in `both-versions/from-mac.md`. It works like on Windows, also on a real Google display, which the owner heard
  - [x] Built, and tried with a channel, episodes, skipping, pause, volume, recording, Multiview, the mini player and Picture in Picture
  - [x] A new `MangoIPTV.dmg`, still 1.3.0, with LAME in its ffmpeg. The finished app casts with only its own parts
  - [x] The owner installed it and says it works. On GitHub since 30 December 2026, still as 1.3.0, made from d9aba22. The Windows installer stayed the same
  - [ ] The button to the Mac's firewall settings was never seen to open the right page

Notes for the Mac:

- Casting: only finding speakers is the Mac's own (`mac/speakers.rs`, with Bonjour). macOS asks once whether the app may use the local network. Until that's
  allowed, connecting gives "No route to host". Its firewall is off by default. With the firewall on, macOS may also ask about incoming connections:
  never seen yet.
- To check that sound and picture belong together: a video with a beep every second, each with a pitch of its own, and compare the pretend speaker's MP3
  with "the sound begins at". On 30 December 2026 that was 0 or 1 ms for episodes and a channel.
- Never move or click the mouse near the list of speakers in tests while it's still searching: it grows, and a click then lands on someone's speaker.

- Fred TV's data there, never to be touched: `dev.fredol.open-tv` in `~/Library/Application Support`, `~/Library/Caches` and `~/Library/WebKit`, and
  `~/Library/Preferences/dev.fredol.open-tv.plist`.
- This app uses `MangoIPTV` in `~/Library/Application Support` and `~/Library/Caches`, and `~/Movies/MangoIPTV`. The page's own storage is in
  `~/Library/WebKit`: `com.mangoiptv.desktop` for the packed app, `open_tv` for `tauri dev`. Checked at the first run.
- Node 20 is in `~/.mangoiptv-tools/node20/bin` and Rust in `~/.cargo/bin`. Neither is on PATH by itself: put both first. No password was needed.
- Homebrew on this Mac is too old for its macOS and crashes. mpv 0.39, ffmpeg 7.1 and yt-dlp from it still work.
- Tests: `cargo test` in `src-tauri`. 152 pass on the Mac; the others belong to parts that are only for Windows. Not while building at the same time.
- To see it as a real app, also for screenshots: `npm run tauri build -- --debug --bundles app --no-sign`. It comes out in
  `src-tauri/target/debug/bundle/macos`. With test data: `open --env MANGOIPTV_TEST_DATA=demo "<the app>"`, and `scripts/demo/provider.cjs` for the
  made-up playlist (works with Node 20).
- Only one copy of the app can be open, also with test data. To test while the owner's own is open, give the test build another name:
  `--config '{"identifier":"com.mangoiptv.test","productName":"Mango Test"}'`. Its data still depends on `MANGOIPTV_TEST_DATA`.
- The Mac's own versions of Windows files are in `src-tauri/src/mac/`, chosen in `lib.rs` and `vpn/mod.rs` with `path`. `tauri.macos.conf.json` leaves
  out the DLLs.
- Video: `mac/mpv.rs` talks to libmpv directly (without the plugin), and `mac/video.rs` draws what it gives in an OpenGL layer behind the
  see-through page, placed by `mac/video_area.rs`. mpv can't be put in someone else's window on a Mac in another way.
- Only the thread "video" may draw. When the main thread did so too during a resize, or an old frame was drawn again while playing, OpenGL got
  stuck for 0.2 to 0.3 seconds. That thread never waits for mpv, or both hang. mpv has to hear about every frame (`report_swap`).
- The packed app has its own libmpv in `Contents/Frameworks`, where it looks first, and mpv, ffmpeg and yt-dlp next to its own program in
  `Contents/MacOS` (`get_bin` in `utils.rs`). Development builds use Homebrew's.
- The installer: `scripts/build-mac-parts.sh` once (5 minutes, from the makers' own source code, with their checksums), then
  `scripts/build-mac-installer.sh` (2 minutes). It comes out as `src-tauri/target/installer/MangoIPTV.dmg`, always with that name. Put new versions in
  `src-tauri/installer/THIRD-PARTY-MAC.txt` too. `WORK` has to be the same folder for both scripts. Node 20 and Rust have to be on PATH, and Python 3.10 or newer (`PYTHON` says which one).
- Homebrew's own mpv and ffmpeg can't go in it: they need macOS 15, and their licence (GPL 3) doesn't go with this app's GPL 2. Hence ours, with the LGPL parts.
- Our ffmpeg makes MP3 with LAME, for casting. It can't make x264 video, which the test `keeps_the_picture_in_step`
  needs for its pretend video: with ours on PATH, that test always fails.
- Gaps of a second in the `[mac video]` lines while `demuxer-cache-duration` is near 0: the channel comes in too slowly. That isn't the player.
- Everything has to work on macOS 14, although it's built on a newer one. `check-mac-parts.sh` looks at that, at the account's name, and at whether
  anything outside the app is needed. If it names a system library that it doesn't know: look up since when macOS has it, before adding it there.
- The app is signed without an Apple account ("ad hoc"). That is needed: without any signature, a downloaded app is "damaged" and there is no
  "Open Anyway". Sign from the inside out, and without the hardened runtime, or it refuses its own libraries.
- Remove the packed apps from `src-tauri/target` after testing (`debug/bundle/macos` and `installer/release/bundle/macos`): Spotlight otherwise opens
  those instead of the installed one, as they have the same name.
- A finished build ignores `MANGOIPTV_TEST_DATA`. To try one without the owner's data: `HOME` and `CFFIXED_USER_HOME` in an empty folder, and
  `sandbox-exec` with a profile that refuses `/opt/homebrew`, to be sure nothing comes from there.
- To measure with the installer's mpv: copy `src-tauri/lib/mac/Frameworks` and `programs` into a packed debug build, and sign it again with `codesign -f -s -`.
- Development builds print `[mac video]` lines next to `[embedded stats]`: the time between frames and what drawing took. `drop` is what counts.
  `MANGOIPTV_MUTED=1` makes a development build silent, with the sound still going the normal way.
- Channels have 50 frames a second and the MacBook's screen 60, so some frames stay twice as long. That isn't a fault. If it bothers:
  `video-sync=display-resample`, with the screen's rate given to mpv.
- Picture in Picture (`mac/pip.rs`): Tauri can't make a window that stays above another program's full screen. So the app makes an `NSPanel` itself, and
  the page of Tauri's own "pip" window (which stays hidden) and the videos move into it. It never takes the keyboard, and stays when the app is hidden.
- Its panel says that it has the keyboard (`isKeyWindow`), although it never does: the page otherwise ignores a mouse without a button down, and the buttons
  only came after a click. Clicks sent in the background don't show that, so test hovering with the real mouse.
- Dragging it follows the mouse in the app itself (`drag`): the Mac's own way (`performWindowDragWithEvent`) did nothing in the tests.
- Quitting waits as long as `is_recording` says so, also while a scheduled recording is being made into an mp4 (`may_quit`).
- `installTapOnBus` gets no format on purpose: the Mac closes the app when that isn't the microphone's own, like with a headset that just connected.
- What the Mac leaves out is hidden with the classes `windows-only` and `mac-only` (`styles.css`), or `ON_MAC` (`platform.ts`).
- VPN password: in the Keychain as "Mango IPTV Player VPN" (`mac/secret.rs`), and `vpn.json` only has the name it has there. The app isn't signed, so to
  the Mac every new build is another program: it may then ask for the Mac's password once. "Always Allow" is right there. If refused, nothing gets out.
  A new build is asked about twice in a row, and "Always Allow" is needed both times, or it asks again at the next start.
- The page's own connections go through the local proxy of `start_for_page` with `proxy_url` in `open_page` (macOS 14 or newer). Without that proxy, they
  go nowhere. Only this Mac's own address (127.0.0.1) skips it. YouTube goes around the VPN, as on Windows.
- While the Mac is locked, or another window covers the app, its window stays white in screenshots: macOS then doesn't draw pages. That isn't a fault.
- Now and then a VPN connection is bad from its start: connected, and websites work, but the provider's last server accepts a channel and then sends
  nothing, also the second time. Off and on helped every time (seen twice on 29 December 2026, never on purpose in 8 tries). The reason isn't known.
  So `renew_vpn` (`embedded.rs`) does that by itself after 10 seconds without anything. It says so in the log.
- To check for leaks: watch the app and its `com.apple.WebKit.Networking` with `lsof -nP -i` while a page script fetches websites, with the pretend
  servers (`MANGOIPTV_PRETEND_VPN`). A file `silent` in that folder makes the WireGuard one stop answering.
- The Mac's menus are in `mac/menu.rs`. Ids that start with `mac-` go to the page as `tray` events (`tray.service.ts`). Quitting from the menu, the Dock or
  when logging out goes through `may_quit`, so a recording is finished first.
- mpv records HEVC channels with the tag `hev1`, which QuickTime refuses. `mac/quicktime.rs` makes it `hvc1`, 4 letters in the finished file: at the
  start of the app, when a channel closes, and after recording or trimming. Not in downloads. Scheduled recordings are `.ts`, and become `.mp4` when they're done
  (`make_mp4`). Parts of one that was interrupted stay `.ts`.
- The Keychain is read on another thread (`is_asking` in `mac/secret.rs`), so the window comes first. Until the question is answered nothing gets out.
- Multiview on the MacBook Air M1 (30 December 2026, window of 1280 x 801): four in Full HD at 50 fps lost no frames, with 45% of one core and 500 MB. Three
  in 4K HDR also none. Four in 4K HDR are too much for its video decoder (184 of 200 frames a second), and sound and picture then drift apart.
- What the page adds to YouTube's address (like `mute=1`) only counts on the Mac if `mac/youtube_page.rs` passes it on.
- YouTube refuses a page from inside a Mac app (error 153), so its player is in a small page at 127.0.0.1:47164 (`mac/youtube_page.rs`). Its full screen
  would be a white window, so there YouTube only thinks it's full screen (`FULL_SCREEN`), and the app lets it fill the window. Development builds
  print `[youtube]` lines with the quality.
- The page's view also goes on behind the title bar. Whatever is placed next to the page has to leave that out (`below_title_bar` in `mac/video_area.rs`).
- `mac/awake.rs` keeps the screen on while a video plays, and the Mac awake for scheduled recordings. With the lid closed, a Mac still sleeps.
- Voice search is Apple's own, on this Mac (`mac/recognizer.rs`). The Mac asks for speech recognition and the microphone separately; the texts are in
  `src-tauri/Info.plist`. It may ask again after a new build.
- Texts that say Windows, PC, File Explorer or Recycle Bin go through the pipe `own` or `forThisComputer` (`platform.ts`). The fonts are Apple's own.
- "New version available" on a Mac only looks at versions that have `MangoIPTV.dmg` on GitHub (`is_for_mac` in `update.rs`).
- Uploading from the Mac: GitHub CLI is in `~/.mangoiptv-tools/gh/bin`.
- Dragging can only be tested with the real mouse: with clicks sent in the background, the page is told that no button is held (`event.buttons`).
- Buttons over a video appear when the mouse moves. Test clicks don't move it: use a small drag first.

## Notes

- This file is public. Anything personal (devices, providers, names) goes in `CLAUDE.local.md`, which git leaves alone.
- The pictures on the GitHub page are made with a made-up playlist: `scripts/demo` (see its README). Never use a real one for that. Made-up football
  comes from `sports.js`, so no real clubs are in them.
- The GitHub page is short and easy to skim, as the owner asked (30 December 2026): a few words per feature, and details in fold-out parts (`<details>`).
- Patch notes on GitHub are short, as the owner asked (30 December 2026): one line per change, only what users notice, like `release-1.3.0.md`.
- The text of the GitHub page's description and downloads is in `scripts/github`. The installer is uploaded as `MangoIPTV-setup.exe`, always
  with that name, as the download button on the page points to it. The Mac's is `MangoIPTV.dmg`: every new version needs both files.
- Uploading goes with GitHub CLI in `%USERPROFILE%\.mangoiptv-tools\gh\bin`. Always add `-R Stinky-Adam/mango-iptv-player`, as it may otherwise pick
  the original project. Upload the installer to a draft first, and only then publish it. Ask the owner before every upload.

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
- 4K: on some older graphics cards, mpv 0.42's d3d11va drops
  half the frames of 4K channels there, so the player uses dxva2 (`HARDWARE_DECODING`). HDR10 and HLG are
  converted by gpu-next. `profile=fast` makes HDR visibly darker.
- HDR on a normal screen: mpv takes the screen for a dim one (80 nits), so HDR gets brighter than broadcasters mean it. `target-peak=203` makes the same frame
  about a quarter darker. Sky Sports UHD 1, UHD 2, TNT and F1 are PQ, Main Event UHD is HLG, and the setting changes both. The owner first found UHD 1 and 2 too
  bright, but Main Event fine, and then chose to leave it (29 December 2026). If it comes back: only for PQ, and compare with the normal channel.
- mpv's own `screenshot-to-file` with "window" doesn't show that brightness. Capture the app's window with `PrintWindow` (flag 2) instead.
- Rewinding uses mpv's in-memory buffer: 768 MiB behind, 1 GiB ahead, and less on PCs with under 18 GB of memory
  (`get_buffers` in `embedded.rs`).
- Development builds print `[embedded stats]` lines (dropped frames, fps) every 5 seconds.
- Always test with real channels. The owner's provider allows 2 connections at once. A fake
  channel is only for forced dropouts.
- Design: the owner's colours (dark wine background, lighter boxes, orange) are tokens at the top
  of `src/styles.css`. Headings Century Gothic, text Segoe UI. It's for a Windows PC, not a TV.
- `#page` scrolls instead of the window. The videos are native windows behind the transparent
  page, and the page has a hole where the mini player is (`video_area.rs`, `player.service.ts`).
- Live streams arrive in bursts about 8 to 10 seconds apart, so a stream has only stalled when
  the player runs out of video. Saving a recording takes until the next burst.
- Playlists list every episode separately. `library.rs` turns those into shows.
- The numbers in a playlist's addresses can be others than the provider's own. Match the guide by
  name (`guide.rs`), and check the title of film details (`xtream.rs`).
- The guide and film details can be downloaded again: `guide.sqlite` and `details.sqlite` in the
  cache folder. Details come from TMDB, or the provider if that was chosen. The other fills in what is missing. Only the title
  is sent there.
- Angular 17: don't use `??` or `?.` in the `track` of an `@for`, as that breaks the page.
- In Multiview both channels have sound, each with its own volume and mute (`PlayerSession`). The one
  clicked last gets the keyboard shortcuts. The third and fourth start muted. Two start side by side, 50/50.
- Multiview has 1 to 4 `squares` (`player.service.ts`), and each video a `place` in one. A square can stay empty: that part of the page is then never
  see-through, or the desktop shows. The mini player and Picture in Picture leave the empty ones out (`smallLayout`).
- With more than one video, `Drawing` in `embedded.rs` lets mpv draw them more simply, and puts it back for the last one. Measured in full screen on a GT 1030
  (29 December 2026): two in 4K HDR and two in Full HD lost hundreds of frames before, and 0 to 4 each with it. `correct-downscaling` is what costs so much. Three
  or four in 4K are too much for that card's decoder (100%), and the processor can't take it over. Four live channels were never tried: the owner has 2 streams.
- The player's settings menu is `player-options.component`, its values `PlayerOptions`. Picture levels, motion
  lines and subtitle size are remembered; shape, speed and sound timing belong to one stream.
- The EPG button gives the guide 24% of the window (`BESIDE_GUIDE` in `layout.ts`, and `.beside-video`). In the
  lists it is a column of its own, so it never covers channels. Never in Multiview.
- Channel names keep "UHD" and "4K", which also give a label in the top right of the box (`names.ts`). They
  come from the name, not from the stream. The buttons on a box are in the top left.
- `content-visibility` gives a box that is out of sight a guessed height. In a row that stretches the others, so there it's off
  (`scroll-row.component.css`).
- What is in such a row needs a `width`, not only a flex-basis: the row is otherwise as long as all names without "...", and ends with nothing.
- Dragging in the page also ends at a movement without a button (`event.buttons`), as the page can miss the moment it's let go.
- Boxes get their orange hover border inside the edge: outside it, `content-visibility` cuts it off.
- The finished program is `MangoIPTV.exe` (`mainBinaryName`), so an installer never mistakes the installed Fred
  TV's `open_tv.exe` for this app. Development builds are still called `open_tv.exe`.
- Adding a playlist goes through `setup.rs`. It tries every likely address, and a link as a login or the
  other way round, before it gives a `Problem`, which `problems.ts` explains in plain words.
- To try things without the owner's data, start a development build with `MANGOIPTV_TEST_DATA=test` (data in
  `%APPDATA%\MangoIPTV-test`) and `WEBVIEW2_USER_DATA_FOLDER` set to a temporary folder.
- Backups contain the login: never commit a `.mangobackup`. One is put back at the next start (`backup.rs`), and
  what it replaced stays in `before-restore.sqlite`.
- Put `[(ngModel)]` before `(ngModelChange)`: the other way round, a list saves the previous choice.
- Every refresh goes through `refresh.rs` and the pop-up in `src/app/refresh/`: it asks, shows live progress and
  what changed. The automatic one skips the question. Whatever plays is closed first, as a refresh gives every
  channel a new id.
- Favourites have their own sort (`favorites_sort`). "User Defined" uses `channels.favorite_place`, which also
  survives a refresh. Dragging is in `reorder.directive.ts`: Angular 17's own can't do grids.
- In the history, "Series" means watched episodes, which are saved as films with a `series_id`.
- A link that contains a login becomes a login at its next refresh (`switch_to_login`): the provider's lists take
  seconds, a whole playlist from a link almost a minute. It stays a link if under 90% of the names match. Episodes
  then come when a show is opened (`episodes_listed`); watched ones are kept through a refresh.
- The automatic refresh (`startIfDue` in `refresh.service.ts`) looks every 5 minutes whether the playlist is a day or week old, on every page and also from the
  tray. It waits while something plays. A pop-up only stops it while the window is on the screen.
- How many streams are allowed (`max_streams`) is what the provider reports, saved at every refresh and whenever it's asked (`get_subscription` in `xtream.rs`).
  When it doesn't say, downloads and recordings go by 2.
- What a refresh found is in `added` of its `Outcome` (`find_new` in `refresh.rs`): neither its name nor its address was there before, as some channels are
  named after what is on. At most 500 of each kind.
- Every `report` of a refresh is also where Cancel stops it, by failing; the transaction is then undone.
- "Go live" and forward skip whatever isn't needed to bridge the 10 seconds between two bursts (`getCatchUp`). It's
  offered once that is known, about 13 seconds after opening, and after a press only when playback fell behind again.
- Channels open with about half a minute of stored video. `Opening` (`embedded.rs`) keeps the player
  paused and hidden until all of it is in, and then starts 15 seconds from its end. Not when recording, or turned off.
- Clicking a programme in the EPG timeline opens a pop-up about only that one (`programme-modal.component`).
- Which view the channels have (boxes or EPG) is `shows-guide` in the page's storage, shared by Live TV and the favourites. Until something is
  chosen it's the EPG, if there is a guide. Favourites can be dragged into another order in both. In the EPG that
  goes by the channel's name (`data-grip` in `reorder.directive.ts`), as dragging the programmes goes through the day.
- TV guides that someone added (`extra_guide.rs`, table `added_guides`) are in `guide.sqlite` with a key below 0: -7 is the first one of playlist 7,
  -1000007 the second (`get_playlist` gives the 7). `find_link` in `guide.rs` first takes what was chosen in "Edit info", then the provider's, then
  the added ones in order. Only what belongs to a channel is kept, but `guide_lists` has the names of all channels in every guide, to search. Their
  addresses can contain a login: never log or show them, only `get_name`. Addresses at home go around the VPN, as it can't reach them.
- Channels are matched with it by guide code first (the provider's, or `tvg-id` of an M3U, kept in `guide_codes` at a refresh), and then by name.
  Other guides shorten names ("SkySp Fball", "BBC One N West"): `loosen_channel` in `titles.rs` knows those, only for an added guide.
- To check a change of that matching: a made-up playlist with real channel names, a real guide added to it, and compare what is on with the provider's.
- `starred` of `ChannelActionsService` tells which favourite changed. What changes a list uses `reload` in `home.component`: it fetches the same
  pages again, so nothing jumps.
- The EPG timeline is dragged by changing one style, `--view` (`timeline.component`): the programmes are placed by CSS.
- Always show the window with Tauri's `show()`, never `ShowWindow`: the window otherwise disappears in full screen.
- Before the switch to a login: a copy of the database in `%APPDATA%\MangoIPTV\data\backup-before-login`.
- Covers show the same rating as the film's page (`get_rating` in `details.rs`): TMDB's. It's
  looked up when a cover comes into view, and kept. Names on covers never break inside a word (`whole-words.directive.ts`).
- Recording starts with the picture on screen: mpv's `dump-cache` writes from memory and carries on. Always run it with
  "async", as it otherwise blocks the player until the recording ends. Stop cuts off what wasn't shown yet (`Recording::finish`).
  Recording from the moment a channel opens, and after a reconnect, uses `stream-record`.
- Recordings and downloads are listed in the table `saved_files` (`saved.rs`, pages in `src/app/saved/`). A download has a
  `job` until it's finished; the address is then forgotten, as it contains the login. Until then the file ends in `.part`.
- `downloads.rs` downloads one thing at a time, also after a restart. It makes room when watching needs the stream
  (`pause_downloads`), carries on where it was, and keeps 1 GB of the disk free.
- Download on a show's page lets you choose seasons and episodes (`download-modal.component`), starting with the season
  that is open. The arrow next to an episode downloads just that one. Sizes come from the provider, one at a time
  (`get_file_size`, about 0.7 seconds each, only with a stream to spare). The total is an estimate until all are known.
- Episodes are often called only by their title: `find_show` in `saved.rs` looks up the show and season.
- Before the list of downloads: a copy of the database in `%APPDATA%\MangoIPTV\data\backup-before-downloads`.
- `src-tauri/target` once grew to 27 GB. `Cargo.toml` now leaves out what isn't needed.
  Check its size now and then, and run `cargo clean` in `src-tauri` when it's over about 8 GB. Delete test files after testing.
- Closing a video removes it from the page first, then shuts down mpv. A closing player answers "Nothing is
  playing", which the page ignores.
- The owner may be working on another virtual desktop. For tests, set `MANGOIPTV_DESKTOP` to the id of the desktop
  where the app should open (`dev_desktop.rs`, development builds only). It then never takes the focus.
- Bootstrap already styles class names like `.row`: don't use those in components.
- The glow at the top of every page is `--glow` in `src/styles.css`: orange, or the main colour of the
  artwork on a film or show's page (`glow.service.ts`): of the top of the picture first, as Breaking Bad's desert looked like the normal orange.
- The window opens where it was last (`window_place.rs`, `window.json` in the data folder). It starts
  hidden in `tauri.conf.json`, so it doesn't jump.
- VPN (`src-tauri/src/vpn/`): `tunnel.rs` is WireGuard inside the app (boringtun and smoltcp), `proxy.rs` a local way into
  it with a password. Windows doesn't know about it, so nothing else on the PC uses it. If it's on but not connected, nothing
  gets out. Every connection has to go through it, except information about movies and series (`INFORMATION` in `vpn/mod.rs`): the owner wants the VPN
  only for video and the provider (30 December 2026). Use `vpn::client()` or `vpn::client_for(address)` instead of reqwest's own, `vpn::get_proxy()` for
  mpv and ffmpeg, and the `picture` pipe for every `<img>` from the internet (`pictures.rs`). Only the address check goes around
  it on purpose. Re-stream, from Fred TV, was taken out on 30 December 2026, as the owner asked.
- OpenVPN (`vpn/openvpn/`): `config.rs` reads the file, `session.rs` is the conversation with the server, `crypto.rs` and `tls.rs` the encryption,
  `mod.rs` the connection. The owner types the VPN login in the pop-up: it's in `vpn.json`, protected by Windows (`secret.rs`), and never goes back
  to the page. A file that needs a login isn't used until there is one. After a refused login it only tries again every 5 minutes.
- OpenVPN's compression only changes how the data is packed (`Framing`). When the file asks for it, `introduce` has to say "comp-lzo", or the
  server leaves it out without telling. `is_bare` notices that too.
- To test OpenVPN: `test_openvpn.rs` has a pretend server (its certificates are made for the tests), and `pretend_openvpn_server` one with
  the real internet behind it. `test_real_openvpn_server` tries a real file with a made-up login: don't run it often.
- VPN files are kept in `vpn.json` in the data folder, with the private key: never print, log or commit them. They aren't
  in backups. Switching restarts what plays, in the same place (`reroute` in `embedded.rs`).
- Pictures wait up to 5 minutes for the VPN and try again after a switch (`pictures.rs`): the page asks for each only once, so
  logos used to stay away after a failed try.
- To test the VPN without a provider: `pretend_server.rs` is a VPN server on this PC. It comes out at the normal address, so the
  app rightly says "Not hiding you". With a real file: `test_real_file` in `vpn/mod.rs`.
- YouTube (`youtube-player.component`, `youtube.rs`) is its official embedded player with its own buttons; only links of videos, no
  channels. It counts as a `PlayerSession` with `youtube`, so mpv commands are skipped. The lists in `app.component` keep their order,
  as moving an iframe reloads it. A small channel on top of it needs a hole in the video (`getHoleIn`).
- The page itself uses a second local proxy without a password (`start_for_page` in `vpn/mod.rs`, port 47163). YouTube refuses VPN
  addresses ("not a bot"), so only its hosts (`YOUTUBE` in `proxy.rs`) take the normal connection. The pop-ups say so. Don't add others.
- 1080p: the window saves YouTube's own quality choice (`YOUTUBE_QUALITY` in `lib.rs`). That isn't official, so it may stop working.
  The window is made in `open_page`, not by `tauri.conf.json`, and opens links in the normal browser.
- Trimming (`trim.rs`, `trim-bar.component`) converts nothing, so the start can only be at a keyframe: `find_cut` asks mpv for it. ffmpeg
  looks 0.13 seconds early, hence `MARGIN`. A replaced original goes to the Recycle Bin.
- A recording's title is tidied like a channel's name, unless `named` is set (renamed or trimmed). Renaming changes the file too.
- `npm run tauri dev -- --no-watch` doesn't restart the app with every change of the Rust code.
- Searching the settings (`search-settings.ts`) hides what doesn't match instead of removing it. Give a new setting `data-words`: other words for it.
- Another page can open a list on the main page with `navigateByUrl("", { state: { view } })` (`asked` in `home.component.ts`), as the settings do for Hidden.
- The Categories button next to the title is always there, and the title is never cut off: the search moves down instead.
- The logo is `src-tauri/app-icon.png`. After changing it, run `npx tauri icon src-tauri/app-icon.png`,
  and copy `icon.ico` to `src/favicon.ico` and a small PNG to `src/assets/logo.png`. The system tray has its own icon,
  a simple mango (its menu is `TRAY_MENU` in `lib.rs`, done by `tray.service.ts`; the owner wants short names there): `src-tauri/icons/tray.svg`, drawn to `tray-16.png` and `tray-32.png`.
- Its small version next to the window's name is that same mango (`set_window_icons` in `lib.rs`); the taskbar keeps the logo.
- Providers can rename their whole list overnight: on 30 December 2026 the owner's did so with 28,981 movies, and 27,899 were found again by title and year
  (`renamed.rs`; the others were gone). So anything new that is kept by a movie's or series' name has to be added to `carry_over` there.
- How far things were watched is in the table `progress` (`progress.rs`, `progress.service.ts`). It goes by the title, not the
  channel's id, so it survives a refresh. Before it was added: a copy of the database in `data\backup-before-progress`. In
  the separate mpv window only mpv's own memory works, for films.
- Something counts as watched, also in the history, from 1 minute into the movie or episode (`STARTED_AT` in `progress.rs`): where it got to, not how long
  someone watched, so skipping ahead counts at once. The owner meant that from the start. And as finished when the credits start or from 95%, as the
  owner asked (30 December 2026).
- The rows (`continue-row`, `popular-row`, both in `scroll-row.component`) are only at the top of all movies and all series.
  "Continue" comes from `get_unfinished` in `progress.rs`: it goes on from the furthest episode, or the one after it, and opens the show when
  the provider has to be asked. `upNext` in `details.component` has the same rule. The x only hides it (`continue-removed` in the page's storage) until it's watched again.
- "Popular right now" (`popular.rs`) is what TMDB calls trending this week, renewed every 6 hours and matched with the playlist by title and
  year. The owner wants recent ones only: films from this year and last, and shows that weren't over before that.
- Home (`dashboard.component`, `atHome` in `home.component`): continue watching, favourite and recently watched channels, both popular rows. Empty rows
  stay away. The popular rows are also still on the Movies and Series pages, as the owner asked. `section` is then the one from before.
  Everything there is smaller: the sizes are the variables at the top of `dashboard.component.css`, which only count on that page.
  Searching there (`search-everywhere.component`) finds channels, films, series and actors, 20 in a row.
- "Recently added" is in the same box as "Popular", only on Home (`popular-row.component`, `get_added` in `popular.rs`). It comes from the column
  `added`, filled at every refresh (`get_added` in `xtream.rs`): films have a date. Of series the provider only gives when they last changed, so
  their numbers decide. Playlists without a login have no dates. Before it was added: a copy of the database in `data\backup-before-added`.
- Every row on Home can be turned off in the settings, and with "Edit Homepage" at the bottom of Home (`edit-home-modal.component`): `HOME_ROWS` in
  `models/settings.ts`, saved as `home_hidden`.
- "Hide all", "Add all to favourites" and "Remove all from favourites" change the whole list, and can not be undone: `askForAll` in `home.component`
  asks first. So does "Clear history".
- The app says "movies" everywhere, not "films".
- The first page is `start_section`: empty is Home, 255 (`LAST_PAGE`) is where it was left off. Favourites is `default_view`.
- In tests, never send a key press to `document` itself: the shortcuts then stop until the page reloads. Use `document.body`, or real keys.
- Auto-scroll of that row (`auto-roll.ts`) starts after 4 seconds without mouse or keyboard, and rests under the mouse, behind a video and out of view.
  It stops at once when the mouse moves, and rests while another app is used: moving it takes about a quarter of a processor core, and
  took more than a third with scrolling. So `.belt` is moved with a paused animation, 30 times a second, and it only becomes scrolling when it stops. The switch is `auto-scroll` in the page's storage, off at first. Home has
  its own, `auto-scroll-home`, on at first and shared by both rows.
- The cards of the popular rows (`showcase` in `channel-tile.component`, `get_artwork` in `details.rs`): TMDB says which pictures have no
  text on them. Every row of `popular-row.component` has these cards, also on Home. A few titles have no wide picture anywhere, and show their cover, with the title in
  it twice: the owner is fine with that. Don't ask the provider for a whole row at once: it answers "429 Too Many Requests".
- TMDB (`tmdb.rs`): the owner's own key is in `src-tauri/tmdb-key.txt`, which git leaves out, and `build.rs` puts it in the program, so it works for everyone
  without doing anything. Never print, log or commit it, also not in an address. An empty or missing file only means no TMDB. Its terms: free if nothing is sold, its logo
  and notice in the app (bottom of the settings), and nothing kept for over 6 months. The setting is `metadata_source`: null is TMDB, or "provider".
- TMDB replaced Cinemeta, TVmaze and Wikidata on 30 December 2026, with the provider as the backup, as the owner asked. Don't bring those back. IntroDB stays, as TMDB
  doesn't know where intros start. `find` in `details.rs` says which title it is, from one small search that also gives a cover its poster and rating. The rest is in
  `get_from_tmdb`. All 180 titles that were tried were found. To see what happens without TMDB: start a development build with `HTTPS_PROXY=http://127.0.0.1:9`.
- Rotten Tomatoes scores: the owner only wants them if free, without a key or limit. Looked for in December 2026: there is no such source.
- Films without a working cover get TMDB's (`findPoster` in `channel-tile.component`).
- Pictures above the progress bar (`preview.rs`, `timeline-preview.component`): the app reads the video in blocks of 512 KB over one connection and gives them to
  ffmpeg from a local address: 0.3 to 0.6 seconds each, the first about 2 (30 December 2026). ffmpeg alone took 3, as it connects again for every part. Two steps
  on purpose: in one, it reads on until the next whole pictures. They count as a download, so without a stream to spare only the time shows. HDR isn't converted.
- Skip intro, skip recap and the start of the credits (`skips.rs`): chapters in the file, or else IntroDB (introdb.app), which only gets the
  IMDb number, season and episode. Many shows aren't in it. Without a time for the credits, "Next episode" comes near the end.
- Cast (`cast.rs`): what an actor is in is matched with the playlist by title and year. Left out is where they are themselves, like talk shows, and shows they were in once.
- Searching in Movies or Series also finds actors (`search` in `cast.rs`, `actor-results.component`): people whose name has every word that was typed, and only
  those with something in the playlist.
- A download finds its film or show by name (`find_title` in `saved.rs`), as a refresh changes the ids. Going back returns to the Downloads
  page (`savedBefore` in `home.component`).
- Watch what comes into view outside Angular (`runOutsideAngular`), and then only draw that tile again (`update` in `channel-tile.component`).
  Each cover used to check the whole page, which froze the app with thousands of them. The list only loads more once the last part is
  drawn (`heightBefore` in `home.component`).
- Tests that call the page directly, such as `home().chooseSection()`, run outside Angular, so nothing is drawn. Click the buttons instead.
- Closed captions of American TV (`eia_608`) come with places at the left and invisible spaces. `Captions` in `embedded.rs`
  hides mpv's version and draws them itself. Every new subtitle option has to be added there too (`CaptionLook`).
- Casting (`src-tauri/src/speaker/`, `speaker.service.ts`, `speaker-menu.component`): only the sound, on purpose. It takes no second
  connection: mpv's `dump-cache` sends its memory to a local address (`picture.rs`), `matroska.rs` keeps only the sound, ffmpeg makes MP3
  of it, and the speaker fetches that from a small web server with an address nobody can guess (`sound.rs`).
- Channels are sent as MPEG-TS and films as Matroska (`send_sound`): Matroska can't begin with a channel's AAC sound when it isn't written to a
  file. Until 30 December 2026 such channels, like Sky Sports Cricket, said "The sound of this video can't be sent to a speaker".
- The picture waits for the speaker, never the other way round (`keeper.rs`): the speaker tells which moment it plays. After every skip,
  reconnect or next episode the sound starts again from where the picture is. Something always has to read what mpv sends, or both hang.
- `dump-cache` can only do one thing at a time. While casting, a recording uses `stream-record`, so it begins with what arrives from then
  on (up to about 15 seconds later than the picture). Casting is refused while a recording comes from memory.
- Speakers are found by Windows itself (`find.rs`), which needs no permission. Fetching the sound does: Windows asks once per program. The
  network may be "Public" in Windows, so that box has to be ticked. A new location of the program (the installer) asks again.
- To test casting without a speaker: `pretend_speaker` in `test_speaker.rs`, at 127.0.0.1:8019. Test builds print `[speaker timing]`.
  Which speakers may be used for tests is in `CLAUDE.local.md`. Put the volume back afterwards.
- Scheduled recordings (`scheduled.rs`, `schedule.service.ts`, table `scheduled`): ffmpeg without the player, from 1 minute before until 3 minutes
  after. The app fetches the channel itself and opens it again after dropouts, so ffmpeg notices nothing. Channels in small parts (m3u8) are
  fetched by ffmpeg. They're `.ts` with `WHOLE_SOUNDS` on purpose: as mkv, ffmpeg stopped at damaged streams.
- They count as a stream (`RECORDING_KEY`) that nothing else may stop. At the start a video that plays has to make room, if needed
  (`reserve_recording`), and `check_room` refuses a video that would be one too many. They keep the PC awake from a day before.
- They go by the channel's name, survive a refresh, and follow the programme when it moves in a new guide (`follow_guide`).
- Searching on Home also finds programmes (`search` in `guide.rs`, `guide-results.component`). The owner wants that only there.
- `update.rs` asks GitHub once a day which version is the newest, by where `releases/latest` leads to: no limit, unlike GitHub's API. To see the
  note in a test build: `MANGOIPTV_VERSION=0.9.0`.
- Version 1.0.0 can't open a database that 1.1 has changed. So test builds of 1.1 use a copy of the owner's data: `MANGOIPTV_TEST_DATA=next`.
- Catch-up (`catch_up.rs`, `catch-up.service.ts`): the provider only marks one version of a channel, so others with the same name use that one
  (`from_id`). The guide keeps 7 days of past programmes for those channels, and `get_past` adds the provider's own list.
- There are three ways to ask for it (`WAYS`), and the times are in the provider's own clock. When one doesn't play, `find_way` looks for another,
  or says why not. What was learned is in the page's storage (`catch-up`): the clocks turn grey after a refusal. A provider can list catch-up and
  still refuse to play it (403): that isn't the app.
- What plays is a made-up film with id -1 and `catchUp`, so it stays out of the history and "Continue watching". Its name has the date, as
  how far it was watched is remembered by name.
- "Other versions" (`versions.rs`, `channel-versions.component`): channels with the same name, and then the regional ones. In the player's settings
  menu, and as "Try another version" when a channel takes over 6 seconds, drops out or doesn't start.
- "Other Sources" on a movie's page (`get_of_film`) goes by `simplify_film`: the name with its year, without language and quality. Copies are rare: the owner's playlist
  has 4 among 30,870 movies, and none in 4K. Not for series, as those often have no year.
- "Videos" there are TMDB's (`read_videos`). Their pictures are YouTube's own, at `i.ytimg.com`.
- To test catch-up without a provider that allows it: extend `scripts/demo/provider.cjs` with `tv_archive`, listings and `/timeshift/`.
- The name: some things stay "MangoIPTV" on purpose, or the app would lose its data or old links would break: the data, cache and recording
  folders (`app_dirs.rs`), `MangoIPTV.exe`, `MangoIPTV-setup.exe`, the user agent, and the identifier.
- To Windows, the new name is another app. So the installer first removes "MangoIPTV" with its own uninstaller (`NSIS_HOOK_PREINSTALL` in
  `hooks.nsh`), which keeps the playlists and settings. Tested over a real 1.0.0.
- Greeting on Home (`greeting.ts`, `greeting.component`, `home.rs`): it replaces the title "Home". Below it a question, another one each visit
  and every other time about what was watched last. Then at most 3 facts, the most important first, and how old the playlist is.
- The name in it is `first_name`: null is never asked (then Home asks), empty is "no name". It's asked in the setup, and can be changed in the
  settings under Homepage and in "Edit Homepage".
- For pictures at another time of day, give the page another time zone (`Emulation.setTimezoneOverride`).
- Voice search (`src-tauri/src/voice/`, `voice-button.component`): Windows' own speech recognition, on this PC, so without internet, key or limit. The
  one in the page (WebView2) only gives a "network" error. There is one search box, shared by all pages.
- Windows doesn't know the playlist's names, so `names.rs` writes what it heard like the playlist does ("TNT Sports 1"). If it isn't in there, the
  same sound is compared once more with only the names that look like it. It has to be sure (`SURE`), as people also search for actors.
- While it listens, what plays goes quiet (`hush`), or the microphone hears the TV. That isn't remembered as muted.
- To test it without speaking: `MANGOIPTV_VOICE` is a .wav that a development build hears instead of the microphone, if that file exists. Many at
  once: `test_recordings`, with `scripts/voice-recordings.ps1`. In December 2026, 68 of 78 were right with computer voices.
- The mini player's width is `miniPlayerWidth` in the page's storage. While it changes, the page always covers what the video doesn't:
  `miniWidth` is what the page shows, `wantedMiniWidth` where the video goes (`player.service.ts`).
- Picture in Picture (`pip.rs`, `src/assets/pip.html`): a second window, to which the native video windows move while they play (`move_to` in
  `video_area.rs`). The stream isn't opened again. They always have to move back before that window goes, or Windows removes them with it.
- Its page only has buttons: the app's own page does what they ask (`pip-action`) and tells what to show (`tellPip`). It never takes the focus.
- It also opens by itself when the app is minimised (setting `pip_on_minimise`), and then goes back when the app returns. Opened with its button,
  it stays. Not with YouTube, whose player is part of the page.
- Football Centre (`src-tauri/src/sports/`, `src/app/sports/`): not in the sidebar, as the owner asked "for now". Its button on Home is a row of
  `HOME_ROWS` ("sports"). The page is open while `SportsService.shown` is set.
- Its leagues are in `COMPETITIONS` (`sports/mod.rs`): add a line for a new one, with ESPN's id and the number of its logo. Which ones are shown
  is chosen with its button "Leagues" (`edit-sports-modal.component`), and the favourite teams in a pop-up of their own (`teams-modal.component`): the owner
  doesn't want those two mixed. Saved as `sports_hidden` (see `is_shown`: also what was turned on, with a
  plus) and `sports_teams`. Only what is shown is fetched. The owner didn't want the Scottish Premiership (off at first), nor buttons for each league.
  Everything on the page comes from `SportsService.visible`, also on the Home button. The switch "Favourite teams" is `sports-only-mine` in the page's storage.
- The guide writes foreign teams in its own language: what else they are called is in `ALSO` (`channels.rs`). In December 2026 only Portugal and
  Saudi Arabia played, so look at Spain, Germany and Italy again in January.
- Everything there comes from ESPN's own addresses (`espn.rs`): free, without a key, but not official, so they can change or stop. Matches are asked
  for by month or by day, as ranges of dates are refused. They're kept in `details.sqlite` and fetched again every 3 hours; scores every 40 seconds
  while a match is on and the page or its button is visible. What was known stays when it can't be reached.
- ESPN refuses the addresses of VPNs (403). So `get_client` in `sports/mod.rs` goes around the VPN: the owner agreed (29 December 2026). The badges
  do go through it. The VPN pop-up and the README say so. Don't add others without asking.
- National teams (`INTERNATIONAL` in `sports/mod.rs`) are shown 135 days ahead, the others 35, as they sometimes don't play for four months. Only men's
  football: `OTHER` in `channels.rs` leaves out women's programmes. Nobody has seen yet whether channels are found for a real one: England plays Norway in
  the Nations League on 27 and 30 March 2027.
- Its page only draws the first days, and adds more while scrolling (`daysShown` in `sports-page.component`). `innerText` is empty for days out of sight, as
  those have `content-visibility`: use `textContent` in tests.
- Badges (`badge.component`): first ESPN's version for dark backgrounds, then the normal one, then the team's first letters.
- Which channels show a match (`channels.rs`) comes from the playlist's own guide: both teams have to be in the programme, around the kick-off. UK
  channels first, then the clubs' own, from abroad, and commentary. The guide goes about 3 days ahead (`get_end` in `guide.rs`, UK channels only).
- To check the feed: `cargo test real_feed -- --ignored`.
- Open every pop-up with `openModal` of `ChannelActionsService`: with `NgbModal` itself, Esc also closes what is behind it.
- Ask "are you sure" with `ConfirmService` (`confirm.service.ts`), never with Tauri's `ask`: the owner doesn't want Windows boxes. Only `ask_to_quit` in
  `lib.rs` still does, as the window can be closed then. Tell `memory.addModal` about every pop-up, so Esc closes the one on top.
  Esc and Cancel use `dismiss`: whatever is given to `close` counts as an answer.
- When the page loads again (F5), whatever was playing is stopped (`on_page_load` in `lib.rs`).
- Window events come from both windows, so look at the label first (`on_window_event` in `lib.rs`).
- Deleting a file that is too large for the Recycle Bin would remove it for good, so Windows asks first (`FOF_WANTNUKEWARNING` in `saved.rs`). That is the other
  Windows box that stays. Only a real file shows it: a sparse one of 14 GB takes no room on the disk.
- Searching uses `NAME_HAS` in `sql.rs`, not LIKE, as that takes `%` and `_` for anything.
- `explorer.rs` opens folders in front of the app, also when the app stays on top.
- To measure how heavy the app is, use an optimised build: `npm run tauri dev -- --release --no-watch` with
  `CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true`. The normal test build is many times slower at the VPN's encryption.
- What someone changed with "Edit info" is in the table `edits` (`edits.rs`), by the playlist's name, so it survives a refresh and counts for every
  copy of a channel. In Rust a `Channel` always keeps the playlist's name: only the page gets the other one, when it's sent (`Serialize` in `types.rs`),
  with the playlist's as `real_name`. So use `real_name ?? name` in the page for anything that has to be recognised later.
- Logos to choose from: iptv-org's list (public domain) and the playlist's own (`logos.rs`). Those on Imgur are left out: it refuses the United Kingdom
  and then sends a purple picture. tv-logo/tv-logos has more, but wants apps to ask first. Titles go by IMDb's number.
- `groups.hidden` is 0 (shown), 1 (hidden for every kind) or a sum of `2 << media_type`. Lists leave out hidden categories with `in_shown_group` in `sql.rs`.
- Buttons and switches use `--button` (orange), other accents `--accent` (mango).
- Age ratings (`age.rs`) are the British ones, or else the American ones, from TMDB, also of shows. The real symbols of the BBFC are under copyright and may only be used
  with its permission. So every rating is drawn by `age.component.ts` in one style of our own: white, in a white circle, as the owner chose (30 December 2026).
- Opening a channel: development builds print `[embedded timing]` lines, and `MANGOIPTV_MPV="name=value;..."` tries options of mpv without building.
- The installer: `scripts/build-installer.ps1` (5 minutes the first time), with `tauri.installer.conf.json` on top of `tauri.conf.json`. It comes out in
  `src-tauri/target/installer/release/bundle/nsis`. What goes in it is in `src-tauri/lib/deps` and `lib/runtime` (not in git, see the README). Write new
  versions in `installer/THIRD-PARTY.txt`. The firewall part is `installer/hooks.nsh`.
- Rust and C put file locations in the program, with the name of the Windows account. The script takes them out, also the short form (`SOMEBO~1`), and
  stops when that failed. Before sharing an installer,
  unpack it with 7-Zip and look for that name, and for the owner's login and VPN details, without printing those.
- The installed app uses its own mpv, ffmpeg and yt-dlp from its `deps` folder (`get_bin`, `use_bundled_programs` in `utils.rs`). Development
  builds use those on the PATH.
- The installed app and development builds share the playlists, favourites and settings, and can't run at the same time. What is in the page's storage
  (like `auto-scroll`) is separate. `ng` doesn't exist in the installed app, so tests there have to use the page itself.
- Start the installer through Explorer. Started by a program in the background, Windows hides its question and gives up after 2 minutes.
- Before the first installation: a copy of the database in `%APPDATA%\MangoIPTV\data\backup-before-installer`.
- Before the redesign: local git ref `refs/backup/before-redesign`, and a copy of the database in
  `%APPDATA%\MangoIPTV\data\backup-before-redesign`.
