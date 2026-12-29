# Mango IPTV Player 1.2.0

A tidier app: a calmer menu, a clearer TV guide, and settings you can search.

**On Windows, to install or update:** close the app, download `MangoIPTV-setup.exe` below and open it. Your playlists, favourites and
settings stay. Windows may say it "protected your PC", because this free app has no paid certificate. Click **More info**, then
**Run anyway**.

**On a Mac, to install or update:** quit the app, download `MangoIPTV.dmg` below, open it, and drag the app to Applications. If it asks,
choose **Replace**: your playlists, favourites and settings stay. It needs an Apple chip (M1 or newer) and macOS 14 or newer. Each new
version is stopped once, because this free app has no paid certificate. Click **Done**, then go to **System Settings** > **Privacy &
Security**, scroll down, and click **Open Anyway**. If nothing happens after that, your Mac's question for your password is probably
behind another window. With a VPN, your Mac may also ask twice whether the app can use its saved password.

## New

- **Add your own TV guide.** Do some channels have no guide? In the settings, under Playlists, you can now add one by link or file (XMLTV,
  so .xml or .xml.gz). It fills in the channels your provider has nothing for, and works for M3U playlists without a login too.
  *On Windows for now: the Mac gets this soon.*
- **Search your settings.** Type what you're looking for at the top of the settings, or press Ctrl + F (Cmd + F on a Mac). It also
  understands other words, such as "language" or "storage".
- **More in the menu of the mango icon** next to the clock: Search, Shortcuts and Check for Updates.

## Better

- **Live TV and Favourites open with the TV guide.** Prefer the boxes? Switch at the top right, and the app remembers it. Long channel names
  are no longer cut off there. *On Windows for now: the Mac gets this soon.*
- **The Sports Centre is now called Football Centre**, as football is what it shows. Matches count down to the kick-off.
- **A new look for a programme's pop-up:** the channel's logo, when it starts, how far along it is when it's on now, and bigger buttons.
- **The guide next to a channel is easier to read.** What's on now has its own box, tomorrow starts with a clear bar, and the bell and
  record buttons no longer cover the names.
- **A tidier menu on the left.** The categories have their own box, Favourites is right under Series with a gold star, and the VPN is above
  Recordings and Downloads.
- **History** is now a button at the top of Home, and what you've hidden is in the settings, under "Hidden".
- **Questions such as "Delete this recording?"** are now part of the app, instead of a separate box from your computer.

## Fixed

- Choosing "Search" from a menu while a channel filled the window didn't put the cursor in the search box
- In a very low window, some buttons in the menu on the left couldn't be reached
- With a pop-up in front of a video, the space bar and Esc went to the video instead of the pop-up
- The channels on the Home page sometimes had an empty strip at the bottom, a row could move on past its last movie, and now and then
  a row didn't light up under the mouse

**To check your download:** the SHA-256 of `MangoIPTV-setup.exe` is

```
8d18f13a37716270f3e794401c0348508a93f2fb2b040faec7d1203e25db4109
```

and of `MangoIPTV.dmg`:

```
706ec0167dd1c85b65612aae6ae79860970c67c13a0ee3103d17413810e52720
```

Built on [Fred TV](https://github.com/Fredolx/open-tv) by Frédéric Lachapelle. Please don't report problems with Mango IPTV Player
to Fred TV. The programs that come with it are listed in
[THIRD-PARTY.txt](https://github.com/Stinky-Adam/mango-iptv-player/blob/main/src-tauri/installer/THIRD-PARTY.txt) and, for the Mac,
[THIRD-PARTY-MAC.txt](https://github.com/Stinky-Adam/mango-iptv-player/blob/main/src-tauri/installer/THIRD-PARTY-MAC.txt).
