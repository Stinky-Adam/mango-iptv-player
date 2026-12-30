//! A VPN for this app only. The rest of the PC keeps using the normal connection.

mod config;
mod openvpn;
#[cfg(test)]
pub use openvpn::{TEST_CERTIFICATE, TEST_KEY};
mod proxy;
#[cfg_attr(target_os = "macos", path = "../mac/secret.rs")]
mod secret;
mod tunnel;

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc, LazyLock, Mutex, MutexGuard, PoisonError,
        atomic::Ordering::Relaxed,
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use reqwest::{Client, ClientBuilder, Proxy};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::watch;
use url::Url;

use crate::{app_dirs, downloads, log::log, types::AppState};
use openvpn::Login;
use tunnel::{Settings, Tunnel};

pub const FILE_NAME: &str = "vpn.json";
/// Matches `VpnService` in src/app/vpn/vpn.service.ts
const EVENT: &str = "vpn";
const TICK: Duration = Duration::from_secs(1);
const RENEW_AT_MOST_EVERY: Duration = Duration::from_secs(120);
/// How many seconds the graph shows.
const GRAPH: usize = 60;
/// Streams arrive in bursts, so the speed is that of a few seconds together.
const SPEED_OVER: usize = 10;
/// Says from which address and country a request comes. The second is for networks that block the first.
const LOCATION: [&str; 2] = ["https://1.1.1.1/cdn-cgi/trace", "https://www.cloudflare.com/cdn-cgi/trace"];
const LOCATION_TIMEOUT: Duration = Duration::from_secs(8);
/// Much larger than any VPN file.
const MAX_FILE: u64 = 64 << 10;
const MAX_NAME: usize = 40;
/// More than servers accept.
const MAX_LOGIN: usize = 128;

/// Information about movies, series and actors, and its pictures. The owner wants the VPN for what plays and for the provider, not for these.
const INFORMATION: [&str; 4] = ["themoviedb.org", "image.tmdb.org", "introdb.app", "i.ytimg.com"];

#[derive(Default, Clone, Serialize, Deserialize)]
struct Saved {
    on: bool,
    chosen: Option<u32>,
    files: Vec<VpnFile>,
}

#[derive(Clone, Serialize, Deserialize)]
struct VpnFile {
    id: u32,
    name: String,
    /// Two letters, once it has worked.
    country: Option<String>,
    /// The file itself, with the private key.
    config: String,
    /// Otherwise it's for WireGuard.
    #[serde(default)]
    openvpn: bool,
    #[serde(default)]
    needs_login: bool,
    /// Only this Windows user can read it.
    #[serde(default)]
    login: Option<String>,
}

impl VpnFile {
    fn get_settings(&self) -> Result<Settings> {
        if !self.openvpn {
            return Ok(Settings::WireGuard(config::parse(&self.config)?.into()));
        }
        let login = match &self.login {
            _ if !self.needs_login => None,
            #[cfg(target_os = "macos")]
            Some(login) if secret::is_asking(login, apply) => {
                bail!("Your Mac asks whether Mango IPTV Player may use your saved VPN login. Choose Always Allow. Until then, nothing gets out")
            }
            Some(login) => {
                let login = secret::unprotect(login).ok().and_then(|x| serde_json::from_str::<Login>(&x).ok());
                Some(login.context("Your VPN username and password can't be read anymore. Type them in again")?)
            }
            None => bail!("This VPN file needs your VPN username and password"),
        };
        Ok(Settings::OpenVpn(openvpn::parse(&self.config)?.into(), login))
    }
}

#[derive(Default)]
struct State {
    saved: Saved,
    /// Its saved data can't be read. Until that's solved, nothing may go out.
    unreadable: bool,
    /// It's known whether the VPN is on.
    loaded: bool,
    tunnel: Option<Arc<Tunnel>>,
    proxy: Option<String>,
    problem: Option<String>,
    direct: Option<Location>,
    through: Option<Location>,
    /// Bytes received in every second.
    graph: VecDeque<u64>,
    counted: u64,
}

#[derive(Clone, PartialEq, Serialize)]
pub struct Location {
    ip: String,
    country: String,
}

#[derive(Clone, Serialize)]
struct FileInfo {
    id: u32,
    name: String,
    country: Option<String>,
    openvpn: bool,
    needs_login: bool,
    has_login: bool,
}

#[derive(Clone, Serialize)]
pub struct Status {
    on: bool,
    connected: bool,
    chosen: Option<u32>,
    files: Vec<FileInfo>,
    problem: Option<String>,
    /// It's about the username and password.
    refused: bool,
    received: u64,
    sent: u64,
    /// Bytes per second.
    speed: u64,
    graph: Vec<u64>,
    delay_ms: Option<u64>,
    last_answer: Option<u64>,
    connected_for: Option<u64>,
    direct: Option<Location>,
    through: Option<Location>,
}

/// For telling the server that the app is closing.
const GOODBYE_TIME: Duration = Duration::from_millis(150);

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);
/// Goes up with every change of the way to the internet.
static CHANGES: LazyLock<watch::Sender<u64>> = LazyLock::new(|| watch::Sender::new(0));

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn get_path() -> Result<PathBuf> {
    Ok(app_dirs::project_dirs()?.data_dir().join(FILE_NAME))
}

/// Where the page's own connections go on a Mac. If the way through the VPN can't be made, this leads nowhere.
#[cfg(target_os = "macos")]
static PAGE_PORT: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(9);

#[cfg(target_os = "macos")]
pub fn get_page_proxy() -> Result<url::Url> {
    Ok(format!("http://127.0.0.1:{}", PAGE_PORT.load(Relaxed)).parse()?)
}

/// Call before there is a window. The page uses `get_page_proxy`.
#[cfg(target_os = "macos")]
pub fn start_for_page() {
    match proxy::start_for_page() {
        Ok(port) => PAGE_PORT.store(port, Relaxed),
        Err(e) => log(format!("The page can't use the internet: {e}")),
    }
}

/// Call before there is a window. Makes the browser part of the app use the VPN too, all but YouTube's player.
#[cfg(not(target_os = "macos"))]
pub fn start_for_page() {
    // Added to what is there already. Addresses on this PC never go through a proxy.
    const OPTIONS: &str = "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS";
    match proxy::start_for_page() {
        Ok(port) => {
            let options = std::env::var(OPTIONS).unwrap_or_default();
            // SAFETY: always safe on Windows.
            unsafe { std::env::set_var(OPTIONS, format!("{options} --proxy-server=127.0.0.1:{port}").trim()) };
        }
        Err(e) => log(format!("The page can't use the VPN: {e}")),
    }
}

/// Call before anything uses the internet.
pub fn start(app: AppHandle) {
    match load() {
        Ok(saved) => state().saved = saved,
        Err(e) => {
            log(format!("Failed to read the VPN settings: {e}"));
            let mut state = state();
            state.saved.on = true;
            state.unreadable = true;
        }
    }
    apply();
    state().loaded = true;
    tauri::async_runtime::spawn(keep_reporting(app));
}

fn load() -> Result<Saved> {
    let path = get_path()?;
    if !path.exists() {
        return Ok(Saved::default());
    }
    // The error could otherwise repeat a part of it.
    serde_json::from_slice(&std::fs::read(path)?).map_err(|_| anyhow!("damaged"))
}

fn save(saved: &Saved) -> Result<()> {
    let path = get_path()?;
    std::fs::create_dir_all(path.parent().context("no folder")?)?;
    let new = path.with_extension("new");
    std::fs::write(&new, serde_json::to_vec(saved)?)?;
    Ok(std::fs::rename(new, path)?)
}

/// Starts or stops the connection, to match what was chosen.
fn apply() {
    let mut state = state();
    if let Some(tunnel) = state.tunnel.take() {
        tunnel.stop();
    }
    state.problem = None;
    state.through = None;
    state.graph.clear();
    state.counted = 0;
    if state.saved.on {
        match connect(&mut state) {
            Ok(tunnel) => state.tunnel = Some(Arc::new(tunnel)),
            Err(e) => state.problem = Some(e.to_string()),
        }
    }
    drop(state);
    CHANGES.send_modify(|x| *x += 1);
}

/// A new connection, when the one there is doesn't bring a channel. Seen now and then with a real provider: the VPN and websites
/// work, but no video comes until the VPN is turned off and on again. Returns whether it did. Nothing gets out meanwhile.
pub fn renew() -> bool {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    if !state().saved.on || !is_ready() {
        return false;
    }
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    // Otherwise it's the channel itself.
    if last.is_some_and(|x| x.elapsed() < RENEW_AT_MOST_EVERY) {
        return false;
    }
    *last = Some(Instant::now());
    log("A channel didn't get anything, so the VPN connects again".to_string());
    apply();
    true
}

/// Call when the app closes. The provider otherwise counts it as connected for a while.
pub fn stop() {
    let tunnel = state().tunnel.take();
    if let Some(tunnel) = tunnel {
        tunnel.stop();
        std::thread::sleep(GOODBYE_TIME);
    }
}

fn connect(state: &mut State) -> Result<Tunnel> {
    if state.unreadable {
        bail!("Your VPN files can't be read anymore. Turn the VPN off, or add the file again");
    }
    if state.proxy.is_none() {
        state.proxy = Some(proxy::start().map_err(|_| anyhow!("The VPN can't start. Restart Mango IPTV Player"))?);
    }
    let file = state.saved.files.iter().find(|x| Some(x.id) == state.saved.chosen).context("Add a VPN file first")?;
    Tunnel::start(file.get_settings()?)
}

fn get_tunnel() -> Option<Arc<Tunnel>> {
    state().tunnel.clone()
}

/// Whether the VPN was turned off, so the normal connection may be used.
fn is_off() -> bool {
    let state = state();
    state.loaded && !state.saved.on
}

/// Everything that plays or downloads goes there. Nothing if the VPN is off. An error if it's on but can't be used, as
/// it should never go around it.
pub fn get_proxy() -> Result<Option<String>> {
    let state = state();
    if !state.saved.on {
        return Ok(None);
    }
    let problem = state.problem.clone().unwrap_or_else(|| "The VPN isn't connected".to_string());
    state.proxy.clone().map(Some).ok_or_else(|| anyhow!(problem))
}

/// For players: files on the PC are fine, but other kinds of streams would go around the VPN.
pub fn check_address(url: &str) -> Result<()> {
    let kind = url.split_once("://").map(|(kind, _)| kind.to_ascii_lowercase());
    if get_proxy()?.is_some() && kind.is_some_and(|x| !["http", "https", "file"].contains(&x.as_str())) {
        bail!("This kind of channel can't go through a VPN. Turn the VPN off to watch it");
    }
    Ok(())
}

/// Whether it takes the normal connection, also when the VPN is on.
pub fn is_information(address: &str) -> bool {
    let Ok(url) = Url::parse(address) else {
        return false;
    };
    let host = url.host_str().unwrap_or_default();
    INFORMATION.iter().any(|x| host.strip_suffix(x).is_some_and(|rest| rest.is_empty() || rest.ends_with('.')))
}

/// For something at this address, which may be information.
pub fn client_for(address: &str) -> Result<ClientBuilder> {
    if is_information(address) { Ok(Client::builder()) } else { client() }
}

/// Always use this or `client_for` to go to the internet, so it goes through the VPN when that's on.
pub fn client() -> Result<ClientBuilder> {
    Ok(match get_proxy()? {
        // Every request on its own, see proxy.rs.
        Some(proxy) => Client::builder().proxy(Proxy::all(proxy)?).pool_max_idle_per_host(0),
        None => Client::builder(),
    })
}

/// Off, or ready to use.
pub fn is_ready() -> bool {
    let state = state();
    !state.saved.on || state.tunnel.as_ref().is_some_and(|x| x.status().connected)
}

/// Changes when what is playing has to connect again.
pub fn watch_changes() -> watch::Receiver<u64> {
    CHANGES.subscribe()
}

pub fn get_status() -> Status {
    let state = state();
    let now = state.tunnel.as_ref().map(|x| x.status());
    let seconds = |x: Option<Duration>| x.map(|x| x.as_secs());
    let recent = state.graph.iter().rev().take(SPEED_OVER);
    Status {
        on: state.saved.on,
        connected: now.as_ref().is_some_and(|x| x.connected),
        chosen: state.saved.chosen,
        files: state
            .saved
            .files
            .iter()
            .map(|x| FileInfo {
                id: x.id,
                name: x.name.clone(),
                country: x.country.clone(),
                openvpn: x.openvpn,
                needs_login: x.needs_login,
                has_login: x.login.is_some(),
            })
            .collect(),
        problem: state.problem.clone().or(now.as_ref().and_then(|x| x.problem.clone())),
        refused: now.as_ref().is_some_and(|x| x.refused),
        received: now.as_ref().map_or(0, |x| x.received),
        sent: now.as_ref().map_or(0, |x| x.sent),
        speed: recent.clone().sum::<u64>() / recent.count().max(1) as u64,
        graph: state.graph.iter().copied().collect(),
        delay_ms: now.as_ref().and_then(|x| x.delay).map(|x| x.as_millis() as u64),
        last_answer: seconds(now.as_ref().and_then(|x| x.last_answer)),
        connected_for: seconds(now.as_ref().and_then(|x| x.connected_for)),
        direct: state.direct.clone(),
        through: state.through.clone(),
    }
}

/// Tells the page every second how it's going.
async fn keep_reporting(app: AppHandle) {
    let mut was_connected = false;
    let mut changes = watch_changes();
    loop {
        tokio::select! {
            _ = changes.changed() => was_connected = false,
            _ = tokio::time::sleep(TICK) => {
                let mut state = state();
                let Some(received) = state.tunnel.as_ref().map(|x| x.status().received) else {
                    continue;
                };
                let new = received - state.counted.min(received);
                state.counted = received;
                state.graph.push_back(new);
                if state.graph.len() > GRAPH {
                    state.graph.pop_front();
                }
            }
        }
        let status = get_status();
        if status.connected && !was_connected {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                _ = check_location().await;
                _ = app.emit(EVENT, get_status());
            });
        }
        // Nobody sees the numbers while the window is hidden, and every change makes the page look at everything.
        let seen = app.get_webview_window("main").is_none_or(|x| {
            x.is_visible().unwrap_or(true) && !x.is_minimized().unwrap_or(false)
        });
        if seen || status.connected != was_connected {
            _ = app.emit(EVENT, &status);
        }
        was_connected = status.connected;
    }
}

/// Asks a website where the app and the PC seem to be.
pub async fn check_location() -> Result<()> {
    let through = async {
        if get_tunnel().is_none() {
            return None;
        }
        ask_location(client().ok()?).await
    };
    // The only thing that goes around the VPN on purpose. It says nothing about what is watched.
    let (direct, through) = tokio::join!(ask_location(Client::builder()), through);
    let mut state = state();
    state.direct = direct;
    state.through = through.clone();
    let Some(country) = through.map(|x| x.country) else {
        return Ok(());
    };
    let chosen = state.saved.chosen;
    let file = state.saved.files.iter_mut().find(|x| Some(x.id) == chosen);
    if let Some(file) = file.filter(|x| x.country.as_ref() != Some(&country)) {
        file.country = Some(country);
        save(&state.saved)?;
    }
    Ok(())
}

async fn ask_location(client: ClientBuilder) -> Option<Location> {
    let client = client.timeout(LOCATION_TIMEOUT).build().ok()?;
    for address in LOCATION {
        let Ok(response) = client.get(address).send().await else {
            continue;
        };
        let text = response.text().await.unwrap_or_default();
        let get = |key: &str| text.lines().find_map(|x| x.strip_prefix(key)).map(str::to_string);
        if let (Some(ip), Some(country)) = (get("ip="), get("loc=")) {
            return Some(Location { ip, country });
        }
    }
    None
}

/// Saves the change first, so it's still there after a restart.
fn change(edit: impl FnOnce(&mut Saved) -> Result<()>) -> Result<()> {
    let mut state = state();
    let mut saved = state.saved.clone();
    edit(&mut saved)?;
    save(&saved)?;
    state.saved = saved;
    state.unreadable = false;
    Ok(())
}

/// Adds a file and starts using it, unless it needs a login first.
pub async fn add(app: &AppHandle, path: PathBuf) -> Result<()> {
    if std::fs::metadata(&path)?.len() > MAX_FILE {
        bail!("That isn't a VPN file");
    }
    let config = String::from_utf8_lossy(&std::fs::read(&path)?).into_owned();
    let openvpn = openvpn::is_openvpn(&config);
    let needs_login = if openvpn {
        openvpn::parse(&config)?.needs_login
    } else {
        config::parse(&config)?;
        false
    };
    let name = path.file_stem().map(|x| x.to_string_lossy().replace('_', " ")).unwrap_or_default();
    let mut ready = true;
    change(|saved| {
        // The same file again only has to be chosen.
        let known = saved.files.iter().find(|x| x.config == config).map(|x| x.id);
        let id = known.unwrap_or_else(|| {
            let id = saved.files.iter().map(|x| x.id).max().unwrap_or_default() + 1;
            saved.files.push(VpnFile { id, name: clean_name(&name), country: None, config, openvpn, needs_login, login: None });
            id
        });
        // What was used until now goes on until then.
        ready = !needs_login || saved.files.iter().any(|x| x.id == id && x.login.is_some());
        if !ready {
            return Ok(());
        }
        saved.chosen = Some(id);
        saved.on = true;
        Ok(())
    })?;
    if ready {
        switch(app).await;
    }
    Ok(())
}

/// Keeps the username and password that a file needs, and starts using it.
pub async fn set_login(app: &AppHandle, id: u32, username: &str, password: &str) -> Result<()> {
    let username = username.trim();
    if username.is_empty() || password.is_empty() {
        bail!("Type both your VPN username and password");
    }
    if username.len() > MAX_LOGIN || password.len() > MAX_LOGIN {
        bail!("This username or password is too long");
    }
    let login = Login { username: username.to_string(), password: password.to_string() };
    let login = secret::protect(&serde_json::to_string(&login)?)?;
    let mut old = None;
    let result = change(|saved| {
        let file = saved.files.iter_mut().find(|x| x.id == id).context("This VPN file was removed")?;
        old = file.login.replace(login.clone());
        saved.chosen = Some(id);
        saved.on = true;
        Ok(())
    });
    if result.is_err() {
        old = Some(login);
    }
    if let Some(old) = old {
        secret::forget(&old);
    }
    result?;
    switch(app).await;
    Ok(())
}

pub async fn set_on(app: &AppHandle, on: bool) -> Result<()> {
    change(|saved| {
        if on && saved.files.is_empty() {
            bail!("Add a VPN file first");
        }
        saved.on = on;
        Ok(())
    })?;
    switch(app).await;
    Ok(())
}

pub async fn choose(app: &AppHandle, id: u32) -> Result<()> {
    change(|saved| {
        let file = saved.files.iter().find(|x| x.id == id).context("This VPN file was removed")?;
        if file.needs_login && file.login.is_none() {
            bail!("This VPN file needs your VPN username and password");
        }
        saved.chosen = Some(id);
        Ok(())
    })?;
    switch(app).await;
    Ok(())
}

pub fn rename(id: u32, name: &str) -> Result<()> {
    change(|saved| {
        saved.files.iter_mut().filter(|x| x.id == id).for_each(|x| x.name = clean_name(name));
        Ok(())
    })
}

pub async fn remove(app: &AppHandle, id: u32) -> Result<()> {
    let mut used = false;
    let mut login = None;
    change(|saved| {
        login = saved.files.iter_mut().find(|x| x.id == id).and_then(|x| x.login.take());
        saved.files.retain(|x| x.id != id);
        if saved.chosen == Some(id) {
            used = saved.on;
            // Another one could be in a country that wasn't asked for.
            saved.on = false;
            saved.chosen = saved.files.iter().find(|x| !x.needs_login || x.login.is_some()).map(|x| x.id);
        }
        Ok(())
    })?;
    if let Some(login) = login {
        secret::forget(&login);
    }
    if used {
        switch(app).await;
    }
    Ok(())
}

fn clean_name(name: &str) -> String {
    let name: String = name.trim().chars().take(MAX_NAME).collect();
    if name.is_empty() { "VPN".to_string() } else { name }
}

/// Also moves what is already busy to the other connection. Videos inside the app do that by themselves.
async fn switch(app: &AppHandle) {
    apply();
    downloads::reconnect();
    let state = app.state::<tokio::sync::Mutex<AppState>>();
    let state = state.lock().await;
    // These can't be changed anymore, so they stop.
    state.restream_stop_signal.store(true, Relaxed);
    for token in state.play_stop.values().flatten().filter(|(key, _)| key.parse::<i64>().is_ok()).map(|x| x.1) {
        token.cancel();
    }
    drop(state);
}

#[cfg(test)]
mod test_vpn {
    use super::*;
    use std::time::Instant;

    async fn measure(client: ClientBuilder) -> Result<f64> {
        let started = Instant::now();
        let page = "https://speed.cloudflare.com/__down?bytes=50000000";
        let size = client.build()?.get(page).send().await?.error_for_status()?.bytes().await?.len();
        Ok(size as f64 * 8.0 / 1e6 / started.elapsed().as_secs_f64())
    }

    #[test]
    fn only_information_goes_around_it() {
        for x in ["https://api.themoviedb.org/3", "https://image.tmdb.org/t/p/w780/a.jpg", "https://introdb.app", "https://i.ytimg.com/vi/a/b.jpg"] {
            assert!(is_information(x), "{x}");
        }
        for x in ["https://notintrodb.app/a", "https://www.youtube.com/a", "http://tv.test/image.tmdb.org", "http://image.tmdb.org@tv.test/a", "https://image.tmdb.org.tv.test", "a"] {
            assert!(!is_information(x), "{x}");
        }
    }

    /// With a real file, given by MANGOIPTV_VPN_FILE. Shows nothing that's in it.
    #[test]
    #[ignore]
    fn test_real_file() {
        let path = std::env::var("MANGOIPTV_VPN_FILE").unwrap();
        let config = config::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
        tauri::async_runtime::block_on(async {
            let started = Instant::now();
            let tunnel = Arc::new(Tunnel::start(Settings::WireGuard(config.into())).unwrap());
            let connected = tunnel.wait(Duration::from_secs(20)).await;
            println!("connected: {connected} after {} ms", started.elapsed().as_millis());
            println!("problem: {:?}", tunnel.status().problem);
            assert!(connected);
            {
                let mut state = state();
                state.saved.on = true;
                state.tunnel = Some(tunnel.clone());
                state.proxy = Some(proxy::start().unwrap());
            }
            let (direct, through) = tokio::join!(ask_location(Client::builder()), ask_location(client().unwrap()));
            let (direct, through) = (direct.unwrap(), through.unwrap());
            println!("countries: {} and {}, other address: {}", direct.country, through.country, direct.ip != through.ip);
            for _ in 0..2 {
                println!("direct {:.0} Mbps", measure(Client::builder()).await.unwrap());
                println!("VPN {:.0} Mbps, delay {:?}", measure(client().unwrap()).await.unwrap(), tunnel.status().delay);
            }
            // An address without encryption goes another way through the proxy.
            let page = client().unwrap().build().unwrap().get("http://www.cloudflare.com/cdn-cgi/trace").send().await;
            println!("plain: {}", page.unwrap().status());
            tunnel.stop();
            tokio::time::sleep(Duration::from_millis(200)).await;
            state().tunnel = None;
            let refused = client().unwrap().build().unwrap().get(LOCATION[1]).send().await;
            println!("nothing gets out without the VPN: {}", refused.is_err());
            assert!(refused.is_err());
        });
    }
}
