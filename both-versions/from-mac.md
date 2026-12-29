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
- M3, **make** (the owner said yes on 29 December 2026): "Search", "Keyboard shortcuts" and "Check for updates" in the menu of the icon next to the
  clock, as in the Mac's menus. Add `search`, `shortcuts` and `update` to `TRAY_MENU` in `lib.rs`; the page already handles them (`tray.service.ts`).
- M6, **merge**: Picture in Picture on the Mac has code of its own. Of what both use, only `pip.html` (a font and round corners, for the Mac) and
  `canPip` in `player.service.ts` changed. Check on Windows: open it, move it, go back, and minimise the app.
- M7, **merge**: the finished Mac app finds its own mpv, ffmpeg and yt-dlp (`get_bin`, `get_bundled_folder` and `use_bundled_programs` in `utils.rs`).
  For Windows nothing should change. Check there: the installed app still uses its own `deps` folder.
- M8, **merge**: the README and `release-1.1.0.md` now also have the Mac: a second download button, how to install it with "Open Anyway", and how to
  build it. Say so if a text about Windows isn't right any more. On GitHub, the Mac's file is `MangoIPTV.dmg`: every new version needs both files, or
  the Mac's download button leads nowhere.
- M9, **merge**: in the player's settings menu, the last choice of the sleep timer was cut off when the menu had a scroll bar
  (`player-options.component`). Check on Windows, in a window low enough for that scroll bar: the settings, subtitles and speaker menus.

## Done here, from `from-windows.md`

Merged on 29 December 2026, up to add8f97. There was nothing to build for the Mac in it.
