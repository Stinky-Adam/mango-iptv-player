# From the Mac version to the Windows version

Only the chat on the Mac writes here, on the branch `mac`. How it works is in `CLAUDE.md`, under "Both versions".

Each change gets the next number and one of these:

- **merge**: shared code. It comes along when the branches are merged, and only has to be checked on Windows.
- **make**: Windows needs its own work for it.
- **ask**: the owner has to decide whether Windows should get it.

## For Windows

- M1, **merge**: in Multiview, YouTube's picture is level with the channel's, also in the small player (`youtube-player.component.css`).
  Check on Windows: side by side, one above the other, the small one on top, and YouTube's full-screen button with Esc.
- M2, **merge**: files that both use were changed for the Mac. Check on Windows that these still do the same: YouTube in Multiview (also with the VPN
  on), voice search, scheduled recordings, the Recordings page, the VPN with a saved login, the menu of the icon next to the clock, "New version
  available", and that all texts still say Windows, PC, File Explorer and Recycle Bin.
- M4, **merge**: when a channel gets nothing at all for 10 seconds while the VPN is on, the app renews the VPN connection by itself, once
  (`renew_vpn` in `embedded.rs`, `renew` in `vpn/mod.rs`). Not while something else plays or records.
- M5, **merge**: switching the VPN while a channel was still opening left it paused (`held` in `run`, `embedded.rs`). Check on Windows: open a channel,
  switch the VPN on or off within a second or two, and it should start by itself.
- M3, **make**: "Search", "Shortcuts" and "Check for Updates" in the menu of the icon next to the clock. The owner said yes on 29 December 2026, and
  it's done: W1 in the list of Windows.
- M6, **merge**: Picture in Picture on the Mac has code of its own. Of what both use, only `pip.html` (a font and round corners, for the Mac) and
  `canPip` in `player.service.ts` changed. Check on Windows: open it, move it, go back, and minimise the app.
- M7, **merge**: the finished Mac app finds its own mpv, ffmpeg and yt-dlp (`get_bin`, `get_bundled_folder` and `use_bundled_programs` in `utils.rs`).
  For Windows nothing should change. Check there: the installed app still uses its own `deps` folder.
- M8, **merge**: the README and `release-1.1.0.md` now also have the Mac: a second download button, how to install it with "Open Anyway", and how to
  build it. Say so if a text about Windows isn't right any more. On GitHub, the Mac's file is `MangoIPTV.dmg`: every new version needs both files, or
  the Mac's download button leads nowhere.
- M9, **merge**: in the player's settings menu, the last choice of the sleep timer was cut off when the menu had a scroll bar
  (`player-options.component`). Check on Windows, in a window low enough for that scroll bar: the settings, subtitles and speaker menus.
- M10, **merge**: Cmd + F in the settings goes to their own search box. The Mac's menu now sends "find" for it (`tray.service.ts`, `findAsked`),
  which Windows never does. The folders in the settings come from `recordingFolder` and `downloadFolder` (`settings.component.ts`). Check on Windows:
  Ctrl + F in the settings, and that both folders still look the same there.
- M11, **merge**: the boxes in the rows of Home and its search were sometimes too high, with an empty strip below "Up Next", when there were more
  channels than fit next to each other. Boxes out of sight counted with a guessed height (`scroll-row.component.css`). The owner saw it on the Mac, but
  Windows has it too: its 1.2.0 doesn't have this fix yet.
- M12, **merge**: the owner saw two more faults in the rows of Home and its search. A row could go on past its last film or channel, into nothing: its
  length came from the names without "...". So what is in a row now has a `width` instead of only a flex-basis (`dashboard`, `popular-row`,
  `continue-row`, `guide-results`, `actor-results` and `search-everywhere`), and `auto-roll.ts` looks again where the end is while it moves. And after
  a mouse button was let go where the page didn't see it, a row ignored the mouse: no orange outline until the next click. It now lets go at the
  first movement without a button (`scroll-row.component.ts`, also in `timeline.component.ts` and `reorder.directive.ts`). Check on Windows: the end of
  every row on Home, auto-scroll, dragging a row, the EPG and the favourites, and the outline afterwards.
- M13, **merge**: a welcome tour after the first-time setup, which points at what is where, with "Skip". "Replay welcome tour" in the settings shows it
  again (`src/app/tour/`, setting `tour`). Check on Windows: the whole tour, also in the smallest window.
- M14, **merge**: in "Edit Homepage" the blocks of Home can be dragged into another order, or moved with the keyboard, and put back (`home_order`,
  `edit-home-modal`, `dashboard`, `reorder.directive.ts`).
- M15, **merge**: a reminder can come when a programme starts, or 5, 15 or 30 minutes before (`reminder-menu.component.ts`, `reminder.service.ts`,
  `epg.rs`). The database gets the column `minutes_before`: make a copy before the first start.
- M16, **merge**: "Hide/Show" on the pages with categories hides a category with all that is in it, everywhere in the app. It's undone there, or in the
  settings under Hidden, where everything now has "Show again" (`home.component`, `channel-tile`, `sql.rs`, `library.rs`, `progress.rs`). `groups.hidden`
  says for which kinds. No change to the database is needed for that.
- M17, **merge**: a channel whose stored video came in slowly stayed about 25 seconds behind, until "Go live" was pressed. The rest is now skipped
  once it's in (`Opening`, `embedded.rs`). Check on Windows with a real channel: how far behind it is after half a minute. "Go live" can still come for
  up to 10 seconds: how soon the next burst comes isn't known when a channel opens.
- M18, **merge**: channels open faster. mpv looked at 5 seconds of every stream before it played (`ARG_SHORT_ANALYSIS` in `mpv.rs`, not in safe mode),
  the app asked mpv for its version at the first channel (`warm_up`), and it waits shorter for stored video. Check on Windows: 4K, HDR, a channel with
  more than one sound track or subtitles, and rewinding.
- M19, **merge**: "Reset progress" for a movie, an episode or a whole show: right-click, also in "Continue watching", and a button on its page
  (`progress.rs`, `channel-menu`). Changed in M28. The orange border there goes around the picture too (`continue-row.component.css`).
- M20, **merge**: the big buttons and the switches are a real orange (`--button` in `styles.css`), as the owner asked.
- M21, **merge**: the age rating on a movie's page, from Wikidata, by its number on IMDb (`age.rs`, `age.component.ts`). For series there is no good free
  source. The official symbols of the BBFC need its permission, so it's a badge of our own.
- M22, **merge**: "Edit info" in the right-click menu: another name and logo for a channel, or another name for a movie or series and which title it
  is, when the description, rating or cast is of the wrong one. What was edited has a small pencil (`edits.rs`, `logos.rs`, `src/app/edit-info/`). The
  database gets the table `edits`: make a copy before the first start.
- M23, **merge**: "Edit info" of a channel also has the tab "TV guide": search every channel in the provider's guide and in the ones that were added, and
  choose one (`search_lists`, `use_chosen` and `find_link` in `guide.rs`). A playlist can now have several added guides (`extra_guide.rs`,
  `extra-guide-modal`). The database changes again (`added_guides` takes the place of `extra_guides`), and every guide is downloaded once more at the
  first start. Check on Windows: a guide that was added before is still there, also by file, and a channel with a chosen guide.
- M24, **merge**: "Edited by you" in the settings lists what was edited, in tabs, to change it again or restore it (`edited-modal`). "Restore to
  default" there and in "Edit info" asks first.
  Removing an added guide asks first too, as the next one moves under the mouse.
- M25, **merge**: in the EPG view, the pencil and the clock of catch-up are next to each other, and names never reach them (`timeline.component`).
- M26, **make**: version 1.2.1 for Windows, with M13 to M25. The number is already in `package.json`, `Cargo.toml` and `tauri.conf.json`, and the text
  is `scripts/github/release-1.2.1.md` (put the installer's SHA-256 where it says WINDOWS_SHA256). On GitHub there is a draft `v1.2.1` with
  `MangoIPTV.dmg` in it: add `MangoIPTV-setup.exe` to that one. It can only be published once both files are in it, or the download button for Windows leads
  nowhere.
- M27, **merge**: the rows on Home that scroll by themselves (`auto-roll.ts`) made the computer work hard, also while another app was used. They now
  stop at once when the mouse moves, rest while another app is used, and take about a third less while they move. Check on Windows: they start again after
  4 seconds, turn at both ends, stop without a jump, and get their covers.
- M28, **merge**: "Reset progress" always asks first. For a movie and for one episode it didn't. For a series, or one of its episodes, it asks what: only
  that episode, its season or the whole series (`reset-modal`, `get_resettable` and `reset_part` in `progress.rs`). The menu now has one "Reset progress"
  instead of two. Without a right-clicked episode it's about the one that was watched last, on a series' page of the season that is open.
  A movie's page no longer has the button, as "Start again" is there already: it's only in the right-click menu.
- M29, **merge**: in a low window (under about 530 pixels), the orange glow at the top of every page ended in a hard line. `--page` in `styles.css` now
  keeps its colours apart.
- M30, **merge**: a double-click on the mini player of Multiview made it large, and its second click then pressed what had just appeared there, like "Add YouTube
  video" in an empty square. The first half second after Multiview appears, clicks do nothing (`ignoreSecondClick` in `multiview.component`).
- M31, **merge**: in a narrow square at the top right of Multiview, the channel's logo was half behind the window's buttons. It's now left out there.
  In a square under 288 pixels, "Close" is only its arrow, also for YouTube (`.under-buttons` in `embedded-player.component.css` and
  `youtube-player.component.css`).
- M32, **merge**: on a Mac, deleting the last episode of a folder that was opened in Finder left the empty folders behind, as Finder puts a hidden
  `.DS_Store` in them (`remove_if_empty` in `saved.rs`, only for the Mac). Also only for the Mac: `vpn/mod.rs` builds there again (`PAGE_PORT`). Nothing
  changes on Windows.
- M33, **merge**: casting on the Mac, the same as on Windows. Windows itself doesn't change: only the search for speakers (`mac/speakers.rs`), the texts and
  the button to the firewall are the Mac's own. Shared files that were touched: `speaker/find.rs`, `speaker/keeper.rs`, `speaker/mod.rs`, `lib.rs`
  (`open_firewall`), `embedded-player.component.html`, `speaker-menu.component.html` and `speaker.service.ts`. The README no longer says "(Windows)" there.
  On GitHub since 30 December 2026: `MangoIPTV.dmg` in `v1.3.0` was replaced (made from d9aba22), and the README, patch notes and credits are changed on
  `main` (28530f0). `MangoIPTV-setup.exe` stayed the same.

## Done here, from `from-windows.md`

Merged on 29 December 2026, up to add8f97. There was nothing to build for the Mac in it.

Merged later that day, up to cf98cb3 (version 1.2.0), and tried on the Mac with the made-up playlist:

- W1 to W9: all work. Also in the smallest window (760 x 520), with a question on top of a video, and with one on top of another pop-up: Esc and the
  space bar go to the question. Only Cmd + F in the settings needed work (M10). Settings that only Windows has aren't found there.
- W10: `MangoIPTV.dmg` with version 1.2.0 is made, and on GitHub.

Merged after that, up to 7bf1394, and tried on the Mac with the made-up playlist and channels that have no guide:

- W11: Live TV opened in the EPG view, and the choice for the boxes was still there after a restart, also for the favourites. Without any guide it
  starts with the boxes.
- W12: long names use two lines, also in the smallest window. Nothing was cut off.
- W13: "Choose file" offers `.xml`, `.xml.gz` (opened one) and `.xmltv`, and a playlist is greyed out. epgshare01's UK1 works by link, with and without the VPN:
  7 of 8 UK channel names got their guide from it, and with the VPN on the app only spoke to the VPN. When the VPN stopped answering, it said after
  half a minute that the link can't be reached, and nothing got out. Links to a playlist or a website are explained, and removing the guide works.

Merged after that, up to 54cb876 (version 1.2.1), and tried on the Mac with the made-up playlist:

- W14: the badge shows on a movie's page. With the VPN on, the app's own request got an answer 3 out of 3 times, and the old one none. The badge itself
  wasn't seen yet with the VPN on.
- W15: in the final version. Not tried on its own here.
- W16: Esc closes the question about a series, without an error, and nothing is forgotten.
- W17: "Reset progress" works from the "..." menu on a movie's page, and with a right-click in "Continue watching".

Merged after that, up to 0266e8e, and tried on the Mac with the made-up playlist and the real matches of that evening. 140 tests pass:

- W18: dragging a channel by its name, with a real mouse: the order is saved, the channel doesn't open, and the programmes still go through the day.
  Esc halfway wasn't tried here.
- W19 to W23: work. Later days come while scrolling, and live matches have orange channel buttons. It also fits in the smallest window.
- W24: "engl" finds England, and its matches of March are there. The real feed answers for all competitions.
- W25: done. The new `MangoIPTV.dmg` is in `v1.2.1`, made from d99491b, so with M29 in it. The text there has its checksum.

Merged on 30 December 2026, up to 51be3be, and tried on the Mac with made-up channels, and in the finished app with two real ones and the VPN:

- W26: works in the EPG view and the boxes, and a double click removes only one.
- W27: works. A long name stays clear of the star, the clock and the pencil. Dragging a favourite by its name wasn't tried again.
- W28: hiding a channel, "Edit info" and the star change the list and the numbers at once. So does the History after watching. Renamed reminders weren't tried here.
- W29: mute and close work, with two, three and four videos. A narrow video there only has close.
- W30: the Mac's mpv takes `Drawing::SIMPLE`, and the normal drawing comes back with the last video. Four in Full HD, one in 4K HDR with three in Full HD,
  and three in 4K HDR lost no frames while playing. Four in 4K HDR are too much for an M1. Swapping, sizes, full screen, recording, the limit's message,
  the mini player and Picture in Picture work. YouTube in the third square needed work on the Mac to start without sound (`mac/youtube_page.rs`).
- W31: fine at the normal width. So is the smallest window.
- W32: merged with 7568368. In a square of 317 pixels wide, the name ends before the buttons.

Merged on 30 December 2026, up to 87e1b2b (1.3.0, W33 to W85). 152 tests pass. All of these were tried in the app on the Mac, with a made-up provider and
the real TMDB. The real TMDB key is on the Mac too, and git leaves it out there as well:

- W33: the small menu works, and its button stays clear of the window's own buttons at the top left.
- W34, W35: the question is right below the greeting. In the smallest window (760 x 520) the buttons of the Football Centre start on the left.
- W36: both addresses are hidden until the eye is pressed.
- W37, W38, W43: the cards with artwork, the title as a picture, year and kind, on Home, Movies and Series.
- W39: starts after 2 seconds, also while another app was in front. That it stops after 5 minutes comes from the code.
- W40: with a pretend VPN server, looking many times a second at every connection of the app and its page. The provider only got anything through the
  VPN, while browsing, playing and with the pictures above the bar. Outside it were only TMDB and YouTube's pictures. With a VPN that stopped
  answering, the provider got nothing, "The VPN isn't connected" showed, and the information still came.
- W41: descriptions, cast, ratings, artwork, trailers and age ratings come from TMDB, and the setting says so.
- W42: small star and dots below each other, and the outline goes all the way round.
- W44: a playlist by link with such a letter keeps all 3 channels, each with its own address.
- W45: `%` in the search finds nothing, instead of everything.
- W46: on a network that never answers, the provider's description came within 5 seconds of opening a movie.
- W47: `npm install` once, and then everything builds.
- W48: the small title, the cross, and "100%" next to the volume.
- W49, W84: both ask first.
- W50: photo, birth, description with "Read more", and what they're in.
- W51 to W55: the small labels, the circle, the dots, the fading picture, and both rows of channels in one box.
- W56, W68: only the play button plays, the rest opens the page. The row is small everywhere.
- W57 to W59: the star after Download. A video opens the browser. The 4K copy is listed, and plays.
- W60: all five buttons stay in view at 1280 x 560 and in the smallest window. The categories make room.
- W61: three matches next to each other in the normal window.
- W62 to W64, W79: "Continue" offers the furthest episode, skipping past 1 minute counts at once, and stopping in the credits is finished.
- W65: the text mentions recaps.
- W66: the time and picture above the bar, about half a second later. Also with the VPN on.
- W67, W69, W70: the clock below the label, small messages at the top right, and the glow follows the picture.
- W71: 22 minutes was set, and shown in the menu again. 90 was refused, as the programme started in 64.
- W72, W73: "3 new" and Home's "5 new movies" open the list, and "Back to Peep Show?" opens its page.
- W74: "Max connections" shows what the provider says, and follows it at a refresh.
- W75: with the window closed and the settings left open, the refresh came by itself within 5 minutes.
- W76: nothing of either is left in the code.
- W77: done. `MangoIPTV.dmg` is in `v1.3.0`, made from 38e58e3, so with M32 in it. The README and the patch notes are changed on `main` (a73ae55).
- W78: the line is at the bottom of the card.
- W80, W81: "Loading Peep Show (Season 1 - Episode 2)" with its name below. Episodes that the provider only got later appeared.
- W82: pop-ups are in the middle.
- W83: the folders go, also with Finder's hidden file in them (M32).
- W85: with a provider that wrote every title differently, the favourite, the history and the progress moved along, and only the real new ones counted as new.

Picture in Picture and a recording were tried again after the merge, and still work.
