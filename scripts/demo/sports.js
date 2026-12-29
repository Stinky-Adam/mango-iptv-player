// Made-up football for the pictures of the Football Centre: run this in the page of a development build, on Home.
(async () => {
  const shapes = ["M10 8h80v44c0 24-20 36-40 42C30 88 10 76 10 52z", "M50 5l40 14v32c0 22-18 36-40 44C28 87 10 73 10 51V19z", "M50 6a44 44 0 1 0 .1 0z"];
  const badge = (letters, main, second, shape, stripes) =>
    "data:image/svg+xml," +
    encodeURIComponent(
      `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><clipPath id="a"><path d="${shapes[shape]}"/></clipPath><g clip-path="url(#a)"><path fill="${main}" d="M0 0h100v100H0z"/>${stripes ? `<path fill="${second}" d="M22 0h14v100H22zM64 0h14v100H64z"/>` : `<path fill="${second}" d="M0 62h100v40H0z"/>`}</g><path d="${shapes[shape]}" fill="none" stroke="#fff" stroke-width="4"/><text x="50" y="58" text-anchor="middle" font-family="Century Gothic" font-weight="700" font-size="30" fill="#fff" stroke="#0009" stroke-width="5" paint-order="stroke">${letters}</text></svg>`,
    );
  const team = (id, name, short, letters, main, second, shape, stripes, form) => ({ id, name, short, badge: badge(letters, main, second, shape, stripes), form, score: null, penalties: null, aggregate: null, winner: false });
  const T = [
    team("1", "Harbour City", "Harbour", "HC", "#0f5f8c", "#7ac7e8", 0, false, "WWDWL"),
    team("2", "Northmoor Rovers", "Northmoor", "NR", "#b3202c", "#5c0d14", 1, true, "WWWWD"),
    team("3", "Kingsferry United", "Kingsferry", "KU", "#4b2a86", "#f0a93b", 2, false, "LWDWW"),
    team("4", "Aldermoor Athletic", "Aldermoor", "AA", "#1f7a4d", "#0d3f27", 0, true, "DLWLW"),
    team("5", "Castlebridge Town", "Castlebridge", "CT", "#d9772c", "#22222b", 1, false, "LDWWL"),
    team("6", "Saltwick", "Saltwick", "S", "#22222b", "#e8e2da", 2, true, "DWLDW"),
    team("7", "Fenwood Albion", "Fenwood", "FA", "#2c6fd6", "#f7f3ee", 0, true, "WLLWD"),
    team("8", "Marlow Vale", "Marlow", "MV", "#8c1f52", "#efb0c8", 1, false, "WDWLL"),
    team("9", "Oakhaven", "Oakhaven", "O", "#c9a227", "#5a4510", 2, false, "LLDWD"),
    team("10", "Port Ellery", "Port Ellery", "PE", "#167a86", "#0a3d44", 0, false, "DWWLW"),
    team("11", "Thornby Wanderers", "Thornby", "TW", "#e8e2da", "#1f7a4d", 2, false, "WDLWW"),
    team("12", "Windle Harriers", "Windle", "WH", "#5b2333", "#d9772c", 0, true, "LWWDD"),
  ];
  const { sports } = ng.getComponent(document.querySelector("app-sports-button"));
  // The real fixtures would otherwise come in later, and take the place of these.
  while (sports.loading) await new Promise((done) => setTimeout(done, 200));
  const channels = [...document.querySelectorAll("app-channel-tile")].map((x) => ng.getComponent(x).channel);
  // Home doesn't show this one.
  const first = channels.find((x) => x.name === "Arena Sport 1");
  channels.push({ ...first, id: -5, name: "Arena Sport 2", image: first.image.replace("sport-1", "sport-2") });
  const now = Math.floor(Date.now() / 1000);
  const at = (day, hour, minute) => Math.floor(new Date(new Date().setHours(hour, minute, 0, 0)).getTime() / 1000) + day * 86400;
  const on = (...names) => names.map((name) => channels.find((x) => x.name === name)).filter(Boolean).map((channel) => ({ channel, programme: null, kind: "home" }));
  // At a quarter past, half past and so on.
  const soon = Math.ceil((now + 40 * 60) / 900) * 900;
  let id = 0;
  const found = {};
  const match = (competition, start, home, away, venue, names, more = {}, scores) => {
    const own = String(++id);
    found[own] = on(...names);
    const side = (i, score) => ({ ...T[i], score: score ?? null });
    return { id: own, competition, start, time_unknown: false, state: "before", status: "", round: null, venue, city: null, home: side(home, scores?.[0]), away: side(away, scores?.[1]), moments: [], ...more };
  };
  const goal = (home, player, minute) => ({ minute, kind: "goal", home, player, other: null });
  const matches = [
    match("eng.1", now - 71 * 60, 1, 0, "Moor Road", ["Arena Sport 1", "Arena 4K"], { state: "playing", status: "58'", moments: [goal(true, "Okonjo", "12'"), goal(false, "Lindqvist", "31'"), goal(true, "Tamsin", "54'")] }, [2, 1]),
    match("eng.1", now - 40 * 60, 2, 3, "Ferry Park", ["Arena Sport 2"], { state: "playing", status: "38'", moments: [goal(false, "Bramwell", "22'")] }, [0, 1]),
    match("eng.1", now - 26 * 60, 5, 6, "Salt Lane", ["Arena 4K"], { state: "playing", status: "26'" }, [0, 0]),
    match("eng.1", soon, 4, 9, "The Keep", ["Arena Sport 1"]),
    match("eng.1", soon, 7, 8, "Vale Stadium", ["Arena Sport 2"]),
    match("eng.1", soon, 10, 11, "Thornby Park", ["Arena 4K"]),
    match("eng.1", at(1, 15, 0), 3, 5, "Clock Lane", ["Arena Sport 2"]),
    match("eng.1", at(1, 17, 30), 6, 4, "Fenwood Park", ["Arena Sport 1", "Arena 4K"]),
    match("eng.1", at(1, 20, 0), 0, 2, "Harbour Ground", ["Arena 4K"]),
  ];
  const logo = badge("P", "#f59e3c", "#b3202c", 2, false);
  const competitions = [{ id: "eng.1", name: "Premier Division", country: "", area: "", logo, table: true, shown: true }];
  sports.load = sports.loadChannels = async () => {};
  Object.assign(sports, { competitions, matches, channels: found, until: now + 5 * 86400, updated: now, outdated: false, failed: false, loading: false, channelsLoaded: true });
  ng.applyChanges(ng.getComponent(document.querySelector("app-sports-button")));
})();
