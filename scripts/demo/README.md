# Pictures for the GitHub page

A pretend provider with made-up channels, movies, series and people, so that no real playlist is in the pictures. The
artwork is drawn by `art.js`.

Run these in this folder, with Node 22 or newer:

1. `mkdir art` and `node render.cjs` draws the artwork with Microsoft Edge.
2. Make `wild.ts` and `one.ts` (3 minutes each) from `art/live-wild.jpg` and `art/live-one.jpg` with ffmpeg: the live channels.
3. `node seed.cjs` fills the details of a development build that was started with `MANGOIPTV_TEST_DATA=demo`.
4. `node provider.cjs` starts the provider. Add it in the app as Xtream Codes: `http://127.0.0.1:8123`, name and password
   `demo`.

5. Run `sports.js` in the page, on Home, for made-up football. It waits until the real fixtures are in.
   Otherwise the pictures have the badges of real clubs.

The video is a window of its own behind the page, so it isn't in a screenshot of the page and has to be put in afterwards.

None of what these scripts make has to be saved in git.
