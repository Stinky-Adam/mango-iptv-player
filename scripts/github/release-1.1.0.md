# Mango IPTV Player 1.1.0

MangoIPTV is now called **Mango IPTV Player**, and this is its biggest update so far.

**On Windows, to install or update:** download `MangoIPTV-setup.exe` below and open it. Windows may say it "protected your PC", because this
free app has no paid certificate. Click **More info**, then **Run anyway**.

**On a Mac (new!):** download `MangoIPTV.dmg` below, open it, and drag the app to Applications. It needs an Apple chip (M1 or newer) and
macOS 14 or newer. The first time, your Mac stops it, because this free app has no paid certificate. Click **Done**, then go to **System
Settings** > **Privacy & Security**, scroll down, and click **Open Anyway**. If nothing happens after that, your Mac's question for your
password is probably behind another window.

**Updating from 1.0.0?** Close the app first. The installer replaces the old version, and your playlists, favourites and settings
stay.

## New

- **Sports Centre.** Football fixtures, live scores, tables, top scorers and line-ups of 20 leagues and cups, from the Premier League
  to La Liga and MLS. It shows which of your own channels has each match, and opens it from an hour before kick-off. Before that,
  you can set a reminder or a recording. Choose your leagues and favourite teams, or hide the scores.
- **Catch-up.** Play a programme from the start, or go back a few days in the TV guide. Channels that have it show a small
  clock. Your provider has to offer this.
- **Scheduled recordings.** Pick a programme in the guide and it's recorded when it's on. Leave the PC on and the app running.
- **Picture in Picture.** Your channel in a small window that stays in front of other programs. It can also open by itself when you
  minimise the app.
- **Voice search.** Click the microphone and say what you want to watch. Windows does this on your own PC, so nothing you say is
  sent anywhere. (On a Mac, your Mac does it.)
- **Other versions of a channel.** If a channel is down or slow, switch to another one with the same name in one click.
- **Search the TV guide** from the Home page, together with your channels, movies, series and actors.
- **A Home page that greets you**, with what's new in your playlist and what's coming up.
- **New version available.** The app now tells you when there is an update. It never installs one by itself.

## Better

- Drag the corner of the mini player to make it the size you like
- "Recent channels" is now called "Recently watched channels"
- Refresh and Settings are next to each other in the sidebar
- Choosing a second channel for Multiview is clearer

## Fixed

- A video could keep running unseen, and keep one of your provider's streams busy, after the page was reloaded
- With the VPN on, a channel that gets nothing now makes the app connect to the VPN again by itself
- Switching the VPN while a channel was still opening could leave it paused
- In Multiview, a YouTube video wasn't level with the channel next to it

## Good to know

- The Sports Centre gets its information from ESPN, which refuses VPNs. So the fixtures don't go through the app's VPN connection.
  Your channels do. Turn off "Sports Centre" with "Edit Homepage" and nothing is fetched.
- Voice search uses the speech recognition of Windows or your Mac, which isn't there for every language.
- The Mac version is brand new. It can do the same, except for casting to a speaker and re-streaming.

**To check your download:** the SHA-256 of `MangoIPTV-setup.exe` is

```
bdd2aaeaca50e31f01ae543908669c1bfdd33e34ba2c8a6beaec60831d8f60c7
```

and of `MangoIPTV.dmg`:

```
9d5678668d2142315d90d00ce38fc3c2d37045c514821ed9c9d69ffb5d372e18
```

Built on [Fred TV](https://github.com/Fredolx/open-tv) by Frédéric Lachapelle. Please don't report problems with Mango IPTV Player
to Fred TV. The programs that come with it are listed in
[THIRD-PARTY.txt](https://github.com/Stinky-Adam/mango-iptv-player/blob/main/src-tauri/installer/THIRD-PARTY.txt) and, for the Mac,
[THIRD-PARTY-MAC.txt](https://github.com/Stinky-Adam/mango-iptv-player/blob/main/src-tauri/installer/THIRD-PARTY-MAC.txt).
