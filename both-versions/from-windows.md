# From the Windows version to the Mac version

Only the chat on the Windows PC writes here, on the branch `main`. How it works is in `CLAUDE.md`, under "Both versions".
What **merge**, **make** and **ask** mean is in `from-mac.md`.

## For the Mac

Version 1.1.0 is where the Mac version started. These came after it, on 29 December 2026:

- W1, **merge**: "Search", "Shortcuts" and "Check for Updates" in the menu of the icon next to the clock (`TRAY_MENU` in `lib.rs`). The Mac's icon
  uses the same list, so it gets them too.
- W2, **merge**: "Search" from a menu while a video fills the window now also puts the cursor in the search box (`doTrayChoice` in
  `home.component.ts`). Check on the Mac: Cmd + F while a channel plays.
- W3, **merge**: the EPG next to a channel (`guide-panel.component`): what's on now has its own box, another day starts with a clear bar, and the bell and
  record buttons no longer cover the name of a programme.
- W4, **merge**: a search box in the settings (`search-settings.ts`), also with Ctrl + F. What else people may type is in `data-words`, in
  `settings.component.html`. Check on the Mac: Cmd + F there goes to the search on Home, as its menu catches it first. Settings that only Windows has
  shouldn't be found.
- W5, **merge**: the menu on the left: "Hidden" is now in the settings, "History" is a button at the top of Home, and the VPN is above Recordings and
  Downloads. History and Hidden have a Back button. The categories have a box of their own, with a heading that opens all of them.
  The star of Favourites is gold (`--gold`), also on Home and on the channels. Favourites follows right after Series, without the glow.
  In a low window the menu can be scrolled.
- W6, **merge**: "Sports Centre" is now called "Football Centre" everywhere. The release text of 1.1.0 still has the old name, as that version does.
- W7, **merge**: the pop-up about one programme (`programme-modal.component`) has a new look: the logo of the channel, a badge with when it starts, and how
  far it is when it's on now.
- W8, **merge**: a match in the Football Centre says "Kick off in 5 hr" instead of "In 5 hr" (`match-card.component.ts`).
- W9, **merge**: questions such as "Delete this recording?" are asked in the app's own style (`confirm.service.ts`, `confirm-modal/`) instead of in a
  Windows box, with a red button. Only the question when quitting from the tray's menu is still the computer's own, as the window can be closed then.
  `memory.service.ts` now knows which pop-up is on top (`addModal`), and the player leaves the keys alone while there is one.
- W10, **make**: version 1.2.0. On Windows it has W1 to W9, and it's on GitHub since 29 December 2026 without a file for the Mac. For the Mac: merge
  `main`, check W1 to W9, make `MangoIPTV.dmg` with version 1.2.0 and add it to the release `v1.2.0`. Until then, the two links to the Mac's file in
  the README go to version 1.1.0, with a line that says so. After that: back to `releases/latest/download/MangoIPTV.dmg`, that line out, and the Mac's
  part of `release-1.2.0.md` (how to install it, and its SHA-256), like in `release-1.1.0.md`. Its app won't tell people about 1.2.0 before the
  file is there.
- W11, **merge**: Live TV, its categories and the favourites open in the EPG view, and the app remembers when someone chooses the boxes or the EPG
  (`chooseTimeline` in `home.component.ts`). A playlist without any guide starts with the boxes (`has_guide` in `lib.rs`).
- W12, **merge**: channel names in the EPG view use two lines when they need to, and are no longer cut off (`timeline.component`). The few that
  still don't fit get slightly smaller letters (`smallest` in `whole-words.directive.ts`).
- W13, **merge**: someone can add a TV guide of their own to a playlist, by link or file: "Add your own TV guide" in the box of a playlist in the
  settings (`extra_guide.rs`, `extra-guide-modal.component`, `guide.rs`). It only fills in channels that the provider has nothing for. It also
  knows the short names of public guides (`loosen_channel` in `titles.rs`). Tried on Windows with epgshare01's UK1 and Freeview-EPG. Check that
  choosing a file works on the Mac, also a `.xml.gz`. New in `Cargo.toml`: `flate2`, which was already used by others. The database gets a new
  table, so versions before this one can't open it anymore.
  Once the Mac has it, take out "soon on the Mac" in `README.md` (twice), and the two lines in `release-1.2.0.md`.
- W14, **merge**: age ratings also show with a VPN on. Wikidata refuses programs from a VPN that don't say how to reach their maker, so it now gets the
  address of the GitHub page (`DESCRIPTION` in `age.rs`). The owner agreed. The README says so, under Privacy.
- W15, **merge**: making the window wider while a row on Home was scrolling near its end left up to 150 empty pixels for some seconds. Resizing now stops
  the row (`auto-roll.ts`).
- W16, **merge**: Esc now means the same as Cancel in every pop-up (`dismiss` instead of `close("close")` in `home.component.ts` and `settings.component.ts`).
  It counted as an answer: "Reset progress" of a series then said "Failed to reset", and "Edit info" lost its pencil until the next refresh of the list.
- W17, **merge**: a movie in "Continue watching" had no "Reset progress" in its right-click menu, unless its cover had been on the screen
  (`channel-menu.component.ts`).
- W18, **merge**, after 1.2.1: favourites can be put in another order in the EPG view too, by dragging a channel's name. It only worked in the boxes. Dragging
  the programmes still goes through the day (`timeline.component`, `reorder.directive.ts` with `data-grip`, `home.component`).
- W19, **merge**: the Football Centre shows the first 7 days with matches, and adds later ones while scrolling (`sports-page.component`). All 429 matches at
  once made it slow on small PCs: opening now takes 0.4 instead of 1.2 seconds with the processor slowed down 4 times.
- W20, **merge**: the channel buttons on the matches have a bigger logo in a box of its own and are equally wide, and those of live matches are orange, with
  a play sign under the mouse (`match-card.component`).
- W21, **merge**: "My teams" in the Football Centre is now "Select favourite teams", which opens a pop-up with only teams (`teams-modal.component`, new). With a
  team chosen it's "Favourite teams", which shows only their matches or all again, with a pencil to change them. "Edit" is now "Leagues", with only those.
- W22, **merge**: "Where to watch the game" above the channels of a match in the Football Centre, and smaller boxes (`match-card.component`).
- W23, **merge**: the boxes no longer show the last 5 results and the goalscorers. Those are in the pop-up of the match (`match-card.component`).
- W24, **merge**: national teams in the Football Centre: World Cup, Euros, Nations League, both European qualifiers and friendlies, and four more that are off at
  first. Their matches are shown 135 days ahead (`sports/mod.rs`), country names of TV guides are known (`sports/channels.rs`), and "National teams" are
  together in the pop-up with favourite teams. 136 tests pass.
- W25, **make**: W18 to W24 are in the Windows installer of 1.2.1, which was replaced with the same number (29 December 2026). The Mac needs a new
  `MangoIPTV.dmg` with them, also as 1.2.1. Then change its checksum in `scripts/github/release-1.2.1.md`, and take out there that they are only on Windows.
- W26, **merge**: a favourite that is removed leaves the Favourites page at once, in both views (`updateFavorites` in `home.component`). It used to stay until
  the page was opened again. A double click never removes two (`press` in `channel-tile.component`, `toggleFavorite` in `timeline.component`).
- W27, **merge**: a star at the top right of a channel in the EPG view: gold for a favourite, and otherwise only there under the mouse. The clock of catch-up is
  below it, with the pencil of "Edit info" next to that (`timeline.component`). Check on the Mac: names never reach them, and dragging a favourite by its name.
- W28, **merge**: lists follow what changes, and stay where they were scrolled to (`reload` in `home.component`): after hiding or showing something
  again, "Edit info", and in the History after watching. The star is the same in every list that has the channel. Reminders of a channel that was renamed
  are found again (`reminder.service`), and the name in the player and in the EPG next to it changes at once.
- W29, **merge**: Multiview in the mini player has buttons on each video: pause, sound, stop recording and close. In a very small one only close
  (`.small-buttons` in `embedded-player.component`, `getMiniCorner` in `player.service`). There were none at all.
- W30, **merge**: Multiview with up to four. The button shows drawings of 2, 3 or 4 squares (`split-menu.component`). Empty squares have "Add a stream" and
  "Add YouTube video". Dragging a video onto another square swaps them, and the menu has layouts for each number (`layout.ts`, `multiview.component`,
  `player.service`). The third and fourth start without sound. When the provider's limit is reached, it says so before anything closes
  (`get_stream_limit` in `xtream.rs`). In `embedded.rs`: four players, and `Drawing`, which draws more simply while more than one plays. Check on the Mac:
  whether its mpv takes the names in `Drawing::SIMPLE` and is smooth with it, four videos in `mac/video.rs`, dragging, the mini player and Picture in Picture.
- W31, **merge**: the times above the EPG no longer run into each other in a narrow window (`timeline.component.css`).
- W32, **merge**: in a square at the top right of about 290 to 370 pixels wide, the channel's name went 16 pixels under the window's buttons, since
  Picture in Picture got one there (`.under-buttons .top` in `embedded-player.component.css`).
- W33, **merge**: a small button next to the logo makes the menu small: only its pictures, as in a small window. It's remembered (`small-menu` in the page's
  storage). The menu looks at its own width now (`@container` in `sidebar.component.css`), and its width is `--menu` in `home.component.css`. Check on the Mac
  that the button doesn't come too close to the window's own buttons.
- W34, **merge**: on Home, the question sits right below the greeting (the last rule of `styles.css`), unless something else was put above it.
- W35, **merge**: buttons at the top of the Football Centre and of the lists start on the left when they need a line of their own, instead of hanging on the
  right (`sports-page.component.css`, `home.component.css`).
- W36, **merge**: the VPN pop-up hides both IP addresses until its eye button is pressed (`vpn-modal.component`).
- W37, **merge**: "Popular right now" on the pages Movies and Series is much lower, with wide artwork (Cinemeta's `background`, the small size) instead
  of covers, the name on one line and "2026 · Drama, Romance" below it. Home keeps the covers. An edited title has its pencil at the end of its last line
  now (`popular.rs`, `Credit` in `cast.rs`, `popular-row.component`, `wide` of `channel-tile.component`).
- W38, **merge**: the popular rows of W37 are cards now: wide artwork that fades to black, the title as a picture (its empty space cut off, `trim-logo.ts`), and
  "2026 · Horror" below it. The artwork is TMDB's (W41).
- W39, **merge**: auto-scroll starts after 2 seconds, and goes on for 5 minutes while another app is used (`auto-roll.ts`).
- W40, **merge**: information about movies, series and actors, with its pictures, takes the normal connection, also with the VPN on (`INFORMATION` and `client_for` in
  `vpn/mod.rs`). The VPN pop-up says what the VPN is for. Check on the Mac that nothing else gets around it.
- W41, **merge**, and an **ask**: all information about movies, series and actors comes from TMDB (`tmdb.rs`): descriptions, casts, ratings, artwork, trailers, age
  ratings, episodes and what is popular. Cinemeta, TVmaze and Wikidata are gone, and the provider is the backup. The setting "Movie and series information" puts the
  provider first. It needs a key in `src-tauri/tmdb-key.txt`, which is not in git: `build.rs` puts it in the program. The owner has to put that file on the
  Mac too, before a `MangoIPTV.dmg` is made. Never print or commit it. The age badges have the British colours (`age.component.ts`).
- W42, **merge**: on those cards, the star and the three dots are small and below each other, and the orange outline goes all the way round.
- W43, **merge**: "Popular" and "Recently added" on Home have those cards too (`get_artwork` in `details.rs`).
- W44, **merge**: a playlist file or link with letters that aren't UTF-8 keeps every channel with its own address (`read_lines` in `m3u.rs`). Such a line used to
  be left out, so the channel before it got the wrong address. And a refresh stops when the favourites, history or hidden channels can't be read, instead of
  going on without them (`get_preserve` in `sql.rs`).
- W45, **merge**: searching takes `%` and `_` as normal text, with one function instead of five copies (`get_keywords` in `sql.rs`, and `find` in `edits.rs`).
- W46, **merge**: when a network never answers for TMDB, the provider's information comes after 3 seconds instead of 12 (`CONNECT_TIMEOUT` in `details.rs`).
- W47, **merge**: leftovers of the original project are gone: GitHub's two automatic jobs, the `Dockerfile`, `flatpak`, old fonts, page tests that never fitted,
  the lock file of pnpm, unused functions and 8 packages. Run `npm install` once after merging.
- W48, **merge**: the player: a small title on two lines in the mini player, with a cross instead of "Close", and the volume as a percentage next to its slider
  (`embedded-player.component`). The logo in "Opening ..." was taken out again: the owner didn't like it.
- W49, **merge**: a movie's page has "Reset progress" instead of "Start again". It asks first, and it's the same one as in the menu (`details.component`).
- W50, **merge**: an actor's profile has a bigger photo, when and where they were born, a description from TMDB, and a row each of movies and series
  (`actor-modal.component`, `get_person` in `cast.rs` and `tmdb.rs`).
- W51, **merge**: the UHD and 4K labels on channel boxes are about half the size (`channel-tile.component.css`).
- W52, **merge**: every age rating is now white, in a white circle, drawn by the page (`age.component.ts`): the coloured boxes are gone. "12A" is shown as that instead
  of as "12" (`age.rs`). It's one drawing (svg), and every text is centred by what is visible of its letters, both ways. Look at it on the Mac once.
- W53, **merge**: a dot between the details of a movie or series, such as the rating, age, year and length (`details.component.css`).
- W54, **merge**: the picture of a movie or series has faded into the page where the text starts, however long the text is (`details.component`). The page starts a bit lower.
- W55, **merge**: on Home, "Favourited TV Channels" and "Recently Viewed TV Channels" are the new names, and those two share a box when they follow each other, like the
  movies and the series do (`dashboard.component`, `settings.ts`, `.row-box` in `styles.css`).
- W56, **merge**: in "Continue watching", the play button only shows under the mouse, and only that plays. The rest of the card opens the page of the movie or series.
  A star for the favourites took the place of the (i) (`continue-row.component`).
- W57, **merge**: on the page of a movie or series, the star is between Download and the three dots (`details.component`).
- W58, **merge**: "Videos" under the cast: trailers, teasers, clips, behind the scenes and extras, at most 6 of each, with their pictures from YouTube. A click opens the
  browser (`read_videos` in `tmdb.rs`, `details.component`). `i.ytimg.com` is in `INFORMATION` now, so those pictures go around the VPN.
- W59, **merge**: "Other Sources" under that: the same movie elsewhere in the playlists, perhaps in 4K. A click plays it (`get_of_film` in `versions.rs`,
  `simplify_film` in `titles.rs`).
- W60, **merge**: VPN, Recordings, Downloads, Refresh and Settings always stay in view in the side panel. In a low window the categories make room
  (`sidebar.component`). The Mac's smallest window may be another size: check it there.
- W61, **merge**: smaller matches in the Football Centre, so more fit next to each other (`match-card.component.css`, `sports-page.component.css`).
- W62, **merge**: "Continue" offers the furthest episode, also after looking at an earlier one again. Only when nothing comes after it, the one watched last
  (`get_shows` and `find_next` in `progress.rs`, `upNext` in `details.component`).
- W63, **merge**: movies and episodes only count as started, also in the history, after playing for a minute without pauses. Channels still do at once
  (`STARTED_AFTER` in `embedded.rs`, `started` in `PlayerState`).
- W64, **merge**: finished is when the credits start, or from 95%. Going to the next episode at 80% doesn't count any more (`is_finished` in `progress.rs`,
  `set_credits` in `embedded.rs`).
- W65, **merge**: the setting's text now says that recaps can be skipped too. The button was already there (`settings.component.html`).
- W66, **merge**: with the mouse on the progress bar of a movie or episode, the time and a small picture of that moment show above it, and the controls stay
  (`preview.rs`, `timeline-preview.component`). It needs ffmpeg with the mjpeg and nut formats: check that the Mac's own ffmpeg has those.
- W67, **merge**: on a channel's box, the catch-up clock is under the UHD label instead of next to it, so it doesn't cover the logo (`.corner` in
  `channel-tile.component.css`).
- W68, **merge**: "Continue watching" is as small on Movies and Series as on Home (`continue-row.component.css`, `dashboard.component.css`).
- W69, **merge**: messages are smaller, only as wide as their text, and right in the top right corner (`.toast-container` in `styles.css`).
  Confirmations go away after 3 seconds instead of 5 (`app.module.ts`), problems still after 5 (`error.service.ts`).
- W70, **merge**: the glow on a movie or series takes its colour from the top of the picture first, where the two meet (`glow.service.ts`).
- W71, **merge**: a box for your own number of minutes in the reminder menu (`reminder-menu.component`, `reminder.service.ts`).
- W72, **merge**: after a refresh, "14 new" can be clicked to see what is new, also in the message of an automatic refresh and with the new movies in Home's
  greeting (`new-modal.component`, `showNew` in `channel-actions.service.ts`, `find_new` in `refresh.rs`, `popular.rs`, `sql.rs`).
- W73, **merge**: "Carry on with ..." on Home opens the page of the movie or series instead of playing it, and there are many more of those lines
  (`greeting.ts`, `greeting.component`).
- W74, **merge**: a playlist shows "Max connections", as the provider reports it, instead of the setting "Videos at the same time". The app goes by it for
  Multiview, downloads and recordings (`get_subscription` in `xtream.rs`, `close_oldest` in `utils.rs`, `source-tile.component`).
- W75, **merge**: the automatic refresh also comes when the app was left on the settings, or with a pop-up open in the background (`startIfDue` in
  `refresh.service.ts`, no longer in `home.component.ts`). Try it on the Mac with the window closed.
- W76, **merge**: gone are Re-stream (`restream.rs`, `restream-modal`, and `warp` and `if-addrs` in `Cargo.toml`) and "Volume in the separate window".
- W77, **make**: version 1.3.0, on GitHub for Windows only (30 December 2026), with W33 to W76. The Mac needs a `MangoIPTV.dmg` of 1.3.0, uploaded to the same
  `v1.3.0`. Until then the README's two Mac links go to 1.2.1. Once it's there: make them `releases/latest/download/MangoIPTV.dmg` again, and change the
  Mac's part and add its checksum in `scripts/github/release-1.3.0.md`. The owner wants patch notes short from now on.
- W78, **merge**, in the Windows 1.3.0 since its download was replaced that day: on the cards of the popular rows, the line of how far a movie was watched is at the bottom of the card. It went through
  the title (`.showcase .download` in `channel-tile.component.css`). The page on GitHub is much shorter too, with new pictures: keep it that way.
- W79, **merge**, like W80 and W81 in the Windows 1.3.0 since its download was replaced again: this replaces the rule of W63. A movie or episode counts, for its progress and the history, from 1 minute into it, not after a
  minute of watching. So skipping ahead counts at once (`STARTED_AT` and `has_begun` in `progress.rs`, `embedded.rs`).
- W80, **merge**: while an episode loads, it says "Loading Peep Show (Season 1 - Episode 5)", with the episode's name below. Everything else says "Loading"
  instead of "Opening" (`opening` in `embedded-player.component`).
- W81, **merge**: when the provider gives no episodes of a show, that isn't remembered as all there is any more (`fetch_episodes` in `xtream.rs`).
- W82, **merge**, like W83 and W84 also in the Windows 1.3.0 now: every pop-up is in the middle of the window (`NgbModalConfig` in `app.component.ts`).
- W83, **merge**: deleting the last episode also removes the folders of its season and show, when they're empty (`remove_empty_folders` in `saved.rs`). On a
  Mac, a hidden `.DS_Store` can keep a folder there: check that.
- W84, **merge**: the x in "Continue watching" first asks, and says that the progress is kept (`remove` in `continue-row.component.ts`).
- W85, **merge**, also in the Windows 1.3.0 now: when a provider writes its movies and series differently ("Heat - 1995" became "Heat (1995)"), progress,
  history, favourites, what was hidden, "Edit info" and downloads move to the new name at the next refresh. It goes by title and year (`renamed.rs`, `identify` in
  `titles.rs`), and those no longer count as new. A year that is in a name twice is shown once (`parse_title`, and `splitYear` in `names.ts`).

Only for Windows: it now asks before deleting a file that is too large for the Recycle Bin (`recycle` in `saved.rs`). The Mac refuses that by itself.

**W33 to W85 on the Mac: all 53 of them, as the owner asked (30 December 2026).** In this order, so none is missed:

1. The owner puts `src-tauri/tmdb-key.txt` on the Mac (W41). Without it, there is no artwork, and "Popular" and the actors stay empty.
2. Merge the whole of `origin/main`, not one by one. With c9865d4 and cb36376 of `mac` there are no conflicts, and nothing that `mac/` uses is gone.
3. `npm install` (W47), then `ngc` and `cargo test`.
4. Check every number in the app, and write each one under "Done here", with how it was checked. Extra attention, as the Mac can differ: W33 (its window
   buttons), W40 (the VPN), W48 (mini player), W58 (links open the browser), W60 (smallest window), W66 (its own ffmpeg) and W75 (window closed).
5. Then W77.

W33 to W76 are from 30 December 2026: in 1.3.0 for Windows, and not on the Mac yet. The same merge also brings a fix for casting (`speaker/`), which the Mac leaves out: nothing to do for that.

## Done here, from `from-mac.md`

Merged on 29 December 2026, up to 688b0ac. Checked on Windows 10 with real channels and the VPN on:

- M1: the pictures are level in every layout. The small player, and YouTube's full-screen button with Esc, work too.
- M2: everything in that list still works, and all texts still say Windows, PC, File Explorer and Recycle Bin.
- M4: with an address that never answers, it connected the VPN again once, after 10 seconds, and then gave up as usual.
- M5: the channel started by itself, both with the VPN switched on and switched off while it was opening.
- M6: opening, going back, and minimising the app.
- Not in the list, but shared too: covers are drawn again when their picture fails (`channel-tile.component.ts`). Fast scrolling through 1,180 of them
  stayed smooth.

Merged later that day, up to 813c0b9:

- M7: the new code, laid out like the installed app, started mpv, ffmpeg and yt-dlp from its own `deps` folder, with others on the PATH.
- M8: the texts about Windows are right, and both download buttons work.
- M9: "120" of the sleep timer is there. Nothing is cut off in the settings, subtitles and speaker menus, down to the smallest window (760 x 520).
  The speaker menu had no scroll bar even there. In Multiview at that size, the settings menu goes 5 pixels past the edge, with every word still there.

- M3: the owner said yes on 29 December 2026. It's W1 above. Each choice works with the window open, minimised and closed, and while a channel plays.

Merged on 29 December 2026, up to 34c63aa, after version 1.2.0 for Windows came out. A new installer with M10 to M12 took its place on GitHub that day,
still as 1.2.0:

- M10: Ctrl + F goes to the search box of the settings, and both folders look the same as before.
- M11: Windows had it too: 54 pixels below "Recently watched channels" in a small window, right after opening. Now 0, in three widths.
- M12: the row that ignored the mouse was there too, and is fixed. A row that went past its end didn't show here, before or after. Dragging a row, the EPG
  and the favourites works, and auto-scroll turns around at the last cover.

Merged on 29 December 2026, up to 152cc9b, without conflicts. 134 tests pass. Tried in a test version with a copy of the owner's data, real channels
and the VPN on:

- M13: the tour fits in 760 x 520, all six steps. It comes once after a new setup, and again with "Replay".
- M14: dragging, the up key and "Back to the normal order" work.
- M15: a reminder 5 minutes before came as a Windows notification, to the second.
- M16: a hidden category is gone from the list, the menu, the numbers and the search on Home, and stays hidden after a refresh. "Show again" works.
- M17: 11 to 21 seconds behind after half a minute. "Go live" stayed longer than 10 seconds once (ITV 1).
- M18: HD channels open in 1.4 seconds on average, in 1.2.0 it was 2.6. 4K with HDR (HLG and PQ, dxva2) in 1.9 to 2.7: 0 to 3 dropped frames. Captions of
  American TV, rewinding, pausing, recording, Multiview and a film work. Of the channels that were tried, none had more than one sound track.
- M19, M20, M22, M24, M25: work. What was edited is still there after a refresh.
- M21: works, with W14.
- M23: a guide from a file (C:\...) that was added in 1.2.0 is still there, and only its name shows. A second one, choosing one for a channel, and
  removing the chosen one work. `get_name` has a test for Windows paths now (`extra_guide.rs`): the only change in shared code.
- M27: rows start again after about 4.5 seconds, turn at both ends, stop without a jump at 100%, 125% and 150%, get their covers, and rest while another
  program is in front. `document.hasFocus()` is true in WebView2 while the app is in front. One thing was wrong: see W15.
- M28: works, 135 tests pass. One episode, a season and the whole series, from the menu, the button and "Continue watching", and a movie. It fits in the
  smallest window. The Downloads page itself doesn't offer it, but a downloaded episode starts again too when it's reset on the series' page. Two things
  were wrong: see W16 and W17.
- M26: done. Both files are in `v1.2.1`, built from 85fd275.
- M29: works. Drawn with the real `styles.css` at the height of the smallest window: the jump at 15rem is gone, and a normal window looks the same. It isn't in
  the Windows installer of 1.2.1: it comes with the next one.

Merged on 30 December 2026, up to cbff65d, without conflicts, and tried on Windows with test videos:

- M30: with the fix off, a double-click opened "Add YouTube video"; with it on, it doesn't. A normal click there still works.
- M31: works from the smallest window up, also for YouTube, and its arrow closes it. The name still went under the buttons in wider squares: see W32.

Merged on 30 December 2026, up to e4c3a1a, after 1.3.0 came out for both, without conflicts. 148 tests pass. Tried in a test version with a real channel in 4K:

- M32: nothing changes on Windows, and its test passes here too.
- M33: speakers are found, and the texts are still those of Windows. Casting to a pretend speaker on this PC sent sound, and its volume and stopping work. A
  speaker that doesn't answer gives the Windows message. Nothing was played on a real one. The installer of 1.3.0 wasn't made again, as Windows itself is the same.
