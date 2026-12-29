# From the Windows version to the Mac version

Only the chat on the Windows PC writes here, on the branch `main`. How it works is in `CLAUDE.md`, under "Both versions".
What **merge**, **make** and **ask** mean is in `from-mac.md`.

## For the Mac

Nothing yet. Version 1.1.0 is where the Mac version started.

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

M3 is still open: the owner has to decide.
