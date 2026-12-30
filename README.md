<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" width="150" alt="Mango IPTV Player logo" />
</p>

<h1 align="center">Mango IPTV Player</h1>

<p align="center">
  <b>The fast, modern IPTV player for Windows and Mac</b><br />
  Live TV, movies and series from your own <b>M3U playlist</b> or <b>Xtream Codes</b> login.<br />
  Free, open source, no ads, no account.
</p>

<p align="center">
  <a href="https://github.com/Stinky-Adam/mango-iptv-player/releases/latest/download/MangoIPTV-setup.exe"><img src="screenshots/download.png" width="300" alt="Download for Windows" /></a>
  <a href="https://github.com/Stinky-Adam/mango-iptv-player/releases/latest/download/MangoIPTV.dmg"><img src="screenshots/download-mac.png" width="300" alt="Download for Mac" /></a>
</p>

<p align="center">
  <a href="https://github.com/Stinky-Adam/mango-iptv-player/releases/latest"><img src="https://img.shields.io/github/v/release/Stinky-Adam/mango-iptv-player?label=version&color=f5a13d" alt="Latest version" /></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-f5a13d" alt="Windows 10 and 11" />
  <img src="https://img.shields.io/badge/macOS-14%2B%20(M1%20or%20newer)-f5a13d" alt="macOS 14 or newer, on Macs with an Apple chip" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-GPL--2.0-f5a13d" alt="GPL 2.0 licence" /></a>
</p>

<p align="center">
  <a href="#features">Features</a> ·
  <a href="#screenshots">Screenshots</a> ·
  <a href="#install">Install</a> ·
  <a href="#questions">Questions</a> ·
  <a href="#privacy">Privacy</a>
</p>

<p align="center">
  <img src="screenshots/home.jpg" alt="The Home page, with live football, what you were watching and your favourite channels" />
</p>

## Features

| | |
| --- | --- |
| 📺 **Live TV** | Pause, rewind and jump back to live. Try another version when a channel is down |
| 🗓️ **TV guide (EPG)** | Every channel on one timeline. Add your own XMLTV guides |
| 🕐 **Catch-up** | Start a programme from the beginning, if your provider offers it |
| 🎬 **Movies and series** | Artwork, trailers, cast and ratings. Carry on where you stopped, skip intros and recaps, play the next episode |
| ⏺️ **Recording** | Now, or scheduled from the guide. Trim and rename in the app |
| ⬇️ **Downloads** | Movies, episodes or whole seasons |
| 🔲 **Multiview** | Up to four channels or YouTube videos at once |
| 🖼️ **Mini player** | Keep watching while you browse, or use Picture in Picture |
| ⚽ **Football Centre** | Live scores, fixtures and tables of 30 leagues and cups, and which of your channels has the match |
| 🔍 **Search** | Channels, movies, series, actors and the guide, by typing or by voice |
| ✨ **4K and HDR** | Played by mpv. Also looks right on screens without HDR |
| 🔒 **VPN for this app only** | With your provider's WireGuard or OpenVPN file |
| 🔊 **Casting** | Sound to a Chromecast or Google speaker, in step with the picture |
| ✏️ **Make it yours** | Rename channels, change logos, reorder Home, hide what you don't watch |
| ⚡ **Fast** | Tested with 290,000 channels, movies and episodes |

**Also:** reminders, favourites in your own order, history, subtitle styles, sleep timer, automatic refresh, backups.

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="screenshots/movies.jpg" alt="Movies, with what is popular right now" /><br /><b>Movies</b></td>
    <td width="50%"><img src="screenshots/movie.jpg" alt="The page of a movie" /><br /><b>Movie page</b></td>
  </tr>
  <tr>
    <td><img src="screenshots/series.jpg" alt="The page of a series" /><br /><b>Series</b></td>
    <td><img src="screenshots/football-centre.jpg" alt="The Football Centre, with live scores and the channels of each match" /><br /><b>Football Centre</b></td>
  </tr>
  <tr>
    <td><img src="screenshots/live-tv.jpg" alt="Live TV, with what is on now and next" /><br /><b>Live TV</b></td>
    <td><img src="screenshots/tv-guide.jpg" alt="The TV guide, with every channel on one timeline" /><br /><b>TV guide</b></td>
  </tr>
  <tr>
    <td><img src="screenshots/player.jpg" alt="The player" /><br /><b>Player</b></td>
    <td><img src="screenshots/player-with-guide.jpg" alt="The TV guide next to the video" /><br /><b>Guide next to the video</b></td>
  </tr>
  <tr>
    <td><img src="screenshots/multiview.jpg" alt="Four channels at once" /><br /><b>Multiview</b></td>
    <td><img src="screenshots/mini-player.jpg" alt="The mini player on the Home page" /><br /><b>Mini player</b></td>
  </tr>
</table>

<sub>Everything in these pictures is made up: channels, movies, clubs and people.</sub>

## Install

**No channels included.** You need a playlist or login from your own IPTV provider.

### Windows 10 and 11 (64-bit)

1. [Download](https://github.com/Stinky-Adam/mango-iptv-player/releases/latest/download/MangoIPTV-setup.exe) and open the file.
2. "Windows protected your PC"? Click **More info** > **Run anyway**. This free app has no paid certificate.
3. Click **Yes**, open the app and add your playlist.

### Mac (M1 or newer, macOS 14 or newer)

1. [Download](https://github.com/Stinky-Adam/mango-iptv-player/releases/latest/download/MangoIPTV.dmg), open the file and drag the app to **Applications**.
2. Open it. Your Mac blocks it, as there is no paid certificate: click **Done**, not "Move to Bin".
3. Go to **System Settings** > **Privacy & Security**, scroll down and click **Open Anyway**.
4. Add your playlist.

<details>
<summary>Mac tips</summary>

- Your Mac asks this again after every update.
- Casting for the first time? Choose **Allow** when your Mac asks about devices on your local network.
- Nothing happens after **Open Anyway**? The password question may be behind another window: click **System Settings** in the Dock.
- With a VPN login, your Mac asks twice about "Mango IPTV Player VPN" in your keychain. Choose **Always Allow** both times.
- To remove the app, drag it to the Bin. Playlists and settings stay in `~/Library/Application Support/MangoIPTV`.

</details>

**Updating:** install the new version over the old one. Your playlists, favourites and settings stay.
[What's new](https://github.com/Stinky-Adam/mango-iptv-player/releases/latest)

## Questions

| | |
| --- | --- |
| **Is it really free?** | Yes. No paid version, ads or account |
| **Does it come with channels?** | No. It plays what you add, and you need the right to watch it |
| **Which playlists work?** | Xtream Codes, M3U and M3U8 links, and M3U files. Several at once is fine |
| **No TV guide on a channel?** | Settings > Playlists > **Add your own TV guide** (.xml or .xml.gz). To pick one for a channel: right-click > **Edit info** |
| **Android, TV or Linux?** | No, only Windows and Mac |

<details>
<summary><b>Keyboard shortcuts</b></summary>

| Player | |
| --- | --- |
| F or double-click | Full screen |
| Esc | Close the guide, or leave full screen |
| Space | Play or pause |
| Left / Right | Back or forward 10 seconds |
| Up / Down | Volume |

| Lists | |
| --- | --- |
| Ctrl + H | Home |
| Ctrl + Q / W / E | Live TV / Movies / Series |
| Ctrl + F | Search |
| Ctrl + A / S / D / R | Everything / Categories / History / Favourites |
| F1 | Help |

| Extra on a Mac | |
| --- | --- |
| Cmd + 1 to 7 | Home, Live TV, Movies, Series, Favourites, Recordings, Downloads |
| Cmd + F / L / R | Search / Last channel / Refresh |
| Cmd + / | All shortcuts |

</details>

## Privacy

Your playlist and login stay on your computer, and are only used to connect to your own provider. Voice search runs on your computer too.

<details>
<summary><b>Other services the app uses</b></summary>

| Service | For | What it gets |
| --- | --- | --- |
| TMDB | Details and artwork of movies, series and actors, and what is popular | A title, name or number |
| IntroDB | When intros and credits start (can be turned off) | IMDb number, season and episode |
| YouTube | Pictures of trailers, and videos you add to Multiview | The video |
| ESPN | Football (can be turned off in "Edit Homepage") | Nothing about you or your playlist |
| iptv-org | Channel logos to choose from. A logo comes from the website that its list names | Nothing: the whole list is fetched |
| GitHub | Looks for a new version once a day. Never installs it | Nothing |
| Cloudflare | Shows your outside address in the VPN pop-up | Nothing |

Like any website, these can see your internet address. **With the VPN on**, your provider and your video go through it. TMDB, IntroDB, YouTube and
ESPN don't: they are only information, or refuse VPNs.

</details>

<details>
<summary><b>Building it yourself</b></summary>

For movie and series information, put a free [TMDB](https://www.themoviedb.org/settings/api) key in `src-tauri/tmdb-key.txt`. Without it, the app
only shows what your provider knows.

### On Windows

You need [Node.js 20](https://nodejs.org), [Rust](https://rustup.rs) 1.95 or newer, the Microsoft C++
Build Tools, and mpv, ffmpeg and yt-dlp on your PATH.

The video inside the window also needs two files in `src-tauri/lib/`:

- `libmpv-2.dll`, from the `mpv-dev-lgpl-x86_64` download of
  [zhongfly/mpv-winbuild](https://github.com/zhongfly/mpv-winbuild/releases)
- `libmpv-wrapper.dll`, from
  [nini22P/libmpv-wrapper](https://github.com/nini22P/libmpv-wrapper/releases) v0.1.1

Then run:

```
npm install
npm run tauri dev
```

#### The installer

The installer brings its own mpv, ffmpeg and yt-dlp, so the PC it's used on doesn't need them. It also adds a
Windows firewall permission for casting, only for `MangoIPTV.exe`. Uninstalling removes that again.

To make it, first put these in `src-tauri/lib/`:

- `deps/mpv.exe`, from the `mpv-x86_64` download of
  [zhongfly/mpv-winbuild](https://github.com/zhongfly/mpv-winbuild/releases)
- `deps/ffmpeg.exe`, from the essentials build of [gyan.dev](https://www.gyan.dev/ffmpeg/builds/)
- `deps/yt-dlp.exe`, from [yt-dlp](https://github.com/yt-dlp/yt-dlp/releases)
- `deps/vulkan-1.dll` and `runtime/vulkan-1.dll`, both from the Vulkan runtime components (x64) of
  [LunarG](https://vulkan.lunarg.com/sdk/home#windows)
- `runtime/vcruntime140.dll`, from the folder `VC/Redist/MSVC` of the Microsoft C++ Build Tools

Write the versions in `src-tauri/installer/THIRD-PARTY.txt`, and run:

```
powershell -ExecutionPolicy Bypass -File scripts/build-installer.ps1
```

### On a Mac

You need Node.js 20, Rust 1.95 or newer, Python 3.10 or newer and Apple's Command Line Tools (`xcode-select --install`). First build
mpv and FFmpeg, once. That takes about 5 minutes, and nothing is installed:

```
scripts/build-mac-parts.sh
```

Then make the installer, which ends up in `src-tauri/target/installer/MangoIPTV.dmg`:

```
npm install
scripts/build-mac-installer.sh
```

What goes in it is listed in `src-tauri/installer/THIRD-PARTY-MAC.txt`. While working on the app, `npm run tauri dev` uses the mpv
of Homebrew.

</details>

## Credits

Built on **[Fred TV / Open TV](https://github.com/Fredolx/open-tv)** by Frédéric Lachapelle and its contributors. Like this app? Please
[consider donating to Fred TV](https://github.com/Fredolx/open-tv/discussions/69). They don't make or support Mango IPTV Player, so please don't report
its problems to them.

- **Playing, recording and downloading:** [mpv](https://mpv.io), [FFmpeg](https://ffmpeg.org), [yt-dlp](https://github.com/yt-dlp/yt-dlp),
  [libmpv-wrapper](https://github.com/nini22P/libmpv-wrapper) and tauri-plugin-libmpv
- **Information:** [TMDB](https://www.themoviedb.org), [IntroDB](https://introdb.app), ESPN and [iptv-org](https://github.com/iptv-org/database)
- **Made with:** [Tauri](https://tauri.app) and [Angular](https://angular.dev)

<sub>This application uses TMDB and the TMDB APIs but is not endorsed, certified, or otherwise approved by TMDB. Mango IPTV Player isn't connected to ESPN, the
BBFC, or any league, club or channel. Logos belong to their owners, and the age badges are our own.</sub>

## Licence

[GNU General Public License, version 2](LICENSE), the same as Fred TV, which is copyright Frédéric Lachapelle. Changed for Mango IPTV Player since
December 2026: the name, design, player, TV guide and more. This repository's history shows every change.
