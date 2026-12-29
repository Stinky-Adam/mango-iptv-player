//! A VPN connection inside the app, and what goes through it. Windows doesn't know about it, so nothing else on the PC uses it.
//! WireGuard itself is here too, and OpenVPN in its own folder.

use std::{
    collections::{HashMap, VecDeque},
    future::poll_fn,
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    pin::Pin,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    task::{Context, Poll},
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, anyhow, bail};
use boringtun::{
    noise::{Tunn, TunnResult},
    x25519::{PublicKey, StaticSecret},
};
use smoltcp::{
    iface::{Interface, SocketHandle, SocketSet},
    phy::{self, DeviceCapabilities, Medium},
    socket::{Socket, dns, tcp},
    wire::{DnsQueryType, HardwareAddress, IpAddress, IpCidr},
};
use socket2::SockRef;
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::{ToSocketAddrs, UdpSocket},
    sync::{Notify, watch},
    time::{sleep, timeout},
};
use tokio_util::sync::{CancellationToken, DropGuard};

use super::{
    config::Config,
    openvpn::{self, Failure, Login},
};

/// Per connection. Enough for the highest speeds, as it only fills up when needed.
const RECEIVE_BUFFER: usize = 2 << 20;
const SEND_BUFFER: usize = 256 << 10;
/// Of Windows itself, so nothing gets lost when a lot arrives at once.
const WINDOWS_BUFFER: usize = 4 << 20;
pub const MAX_PACKET: usize = 65536;
/// Before the replies are sent.
pub const MAX_AT_ONCE: usize = 256;
pub const TIMERS: Duration = Duration::from_millis(250);
/// How often to check that the server still answers.
const PROBE_EVERY: Duration = Duration::from_secs(5);
const PROBE_TIMEOUT: Duration = Duration::from_secs(4);
const PROBE_NAME: &str = "cloudflare.com";
/// Without an answer for this long, it starts all over.
pub const LOST_AFTER: Duration = Duration::from_secs(12);
const RETRY_AFTER: Duration = Duration::from_secs(3);
/// When trying again hardly helps. More often could lock the account.
const RETRY_LOGIN_AFTER: Duration = Duration::from_secs(300);
const RETRY_IMPOSSIBLE_AFTER: Duration = Duration::from_secs(60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REMEMBER_NAMES: Duration = Duration::from_secs(300);
/// So a connection that went dead doesn't stay forever.
const KEEP_ALIVE: smoltcp::time::Duration = smoltcp::time::Duration::from_secs(10);
const GIVE_UP: smoltcp::time::Duration = smoltcp::time::Duration::from_secs(30);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Unpredictable numbers, from how Rust protects its own tables.
pub fn random() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::hash::RandomState::new().build_hasher().finish()
}

/// Packets on their way between the connections and the VPN.
struct Packets {
    incoming: VecDeque<Vec<u8>>,
    outgoing: Vec<Vec<u8>>,
    mtu: usize,
}

struct Incoming(Vec<u8>);
struct Outgoing<'a>(&'a mut Vec<Vec<u8>>);

impl phy::RxToken for Incoming {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R {
        f(&self.0)
    }
}

impl phy::TxToken for Outgoing<'_> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, len: usize, f: F) -> R {
        let mut packet = vec![0; len];
        let result = f(&mut packet);
        self.0.push(packet);
        result
    }
}

impl phy::Device for Packets {
    type RxToken<'a> = Incoming;
    type TxToken<'a> = Outgoing<'a>;

    fn receive(&mut self, _: smoltcp::time::Instant) -> Option<(Incoming, Outgoing<'_>)> {
        self.incoming.pop_front().map(|x| (Incoming(x), Outgoing(&mut self.outgoing)))
    }

    fn transmit(&mut self, _: smoltcp::time::Instant) -> Option<Outgoing<'_>> {
        Some(Outgoing(&mut self.outgoing))
    }

    fn capabilities(&self) -> DeviceCapabilities {
        let mut capabilities = DeviceCapabilities::default();
        capabilities.medium = Medium::Ip;
        capabilities.max_transmission_unit = self.mtu;
        capabilities
    }
}

/// Does what Windows normally does: turning packets into connections.
struct Stack {
    interface: Interface,
    packets: Packets,
    sockets: SocketSet<'static>,
    dns: SocketHandle,
    /// Still have to tell the other side that they're closed.
    closing: Vec<SocketHandle>,
    next_port: u16,
}

impl Stack {
    /// Can't reach anything yet, see `set_network`.
    fn new(mtu: usize) -> Self {
        let mut packets = Packets { incoming: VecDeque::new(), outgoing: Vec::new(), mtu };
        let mut options = smoltcp::iface::Config::new(HardwareAddress::Ip);
        options.random_seed = random();
        let interface = Interface::new(options, &mut packets, smoltcp::time::Instant::now());
        let mut sockets = SocketSet::new(Vec::new());
        let dns = sockets.add(dns::Socket::new(&[], Vec::new()));
        let next_port = 49152 + (random() % 16000) as u16;
        Self { interface, packets, sockets, dns, closing: Vec::new(), next_port }
    }

    fn for_wireguard(config: &Config) -> Result<Self> {
        let mut stack = Self::new(config.mtu);
        stack.set_network(&config.addresses, &config.dns)?;
        Ok(stack)
    }

    /// Our own addresses, and where to look up names.
    fn set_network(&mut self, addresses: &[IpAddr], dns: &[IpAddr]) -> Result<()> {
        let interface = &mut self.interface;
        let before: Vec<IpAddr> = interface.ip_addrs().iter().map(|x| x.address().into()).collect();
        if !before.is_empty() && !addresses.iter().all(|x| before.contains(x)) {
            // The other side still answers to the old address.
            for (_, socket) in self.sockets.iter_mut() {
                if let Socket::Tcp(socket) = socket {
                    socket.abort();
                }
            }
        }
        interface.update_ip_addrs(|list| {
            list.clear();
            for address in addresses {
                let length = if address.is_ipv4() { 32 } else { 128 };
                _ = list.push(IpCidr::new(IpAddress::from(*address), length));
            }
        });
        interface.routes_mut().update(|x| x.clear());
        for address in addresses {
            match address {
                IpAddr::V4(x) => _ = interface.routes_mut().add_default_ipv4_route(*x),
                IpAddr::V6(x) => _ = interface.routes_mut().add_default_ipv6_route(*x),
            }
        }
        let servers: Vec<IpAddress> = dns
            .iter()
            .filter(|x| addresses.iter().any(|y| y.is_ipv4() == x.is_ipv4()))
            .take(4)
            .map(|x| IpAddress::from(*x))
            .collect();
        if servers.is_empty() {
            bail!("This VPN file doesn't say how to look up addresses");
        }
        self.sockets.get_mut::<dns::Socket>(self.dns).update_servers(&servers);
        Ok(())
    }

    fn get_port(&mut self) -> u16 {
        self.next_port = if self.next_port >= 65534 { 49152 } else { self.next_port + 1 };
        self.next_port
    }

    /// Returns what has to be sent, and when to look again.
    fn work(&mut self) -> (Vec<Vec<u8>>, Option<Duration>) {
        let now = smoltcp::time::Instant::now();
        let Self { interface, packets, sockets, closing, .. } = self;
        interface.poll(now, packets, sockets);
        closing.retain(|handle| {
            let socket = sockets.get::<tcp::Socket>(*handle);
            let busy = socket.is_open() || socket.remote_endpoint().is_some();
            if !busy {
                sockets.remove(*handle);
            }
            busy
        });
        let wait = interface.poll_delay(now, sockets).map(|x| Duration::from_micros(x.total_micros()));
        (std::mem::take(&mut packets.outgoing), wait)
    }
}

#[derive(Default)]
struct Answers {
    /// Something real came through, not only the greeting.
    last: Option<Instant>,
    /// Whether the server accepted the key.
    greeted: bool,
    delay: Option<Duration>,
    since: Option<Instant>,
}

/// What to connect to.
pub enum Settings {
    WireGuard(Box<Config>),
    OpenVpn(Box<openvpn::Config>, Option<Login>),
}

#[derive(Clone, Default)]
struct Problem {
    text: String,
    /// About the username and password.
    login: bool,
}

pub struct Shared {
    stack: Mutex<Stack>,
    /// There is something to send.
    pub wake: Notify,
    received: AtomicU64,
    sent: AtomicU64,
    answers: Mutex<Answers>,
    connected: watch::Sender<bool>,
    names: Mutex<HashMap<String, (Vec<IpAddr>, Instant)>>,
    problem: Mutex<Option<Problem>>,
}

pub struct Status {
    pub connected: bool,
    pub received: u64,
    pub sent: u64,
    pub delay: Option<Duration>,
    pub last_answer: Option<Duration>,
    pub connected_for: Option<Duration>,
    pub problem: Option<String>,
    /// The username and password weren't accepted.
    pub refused: bool,
}

/// Stops when it's dropped, along with everything that goes through it.
pub struct Tunnel {
    shared: Arc<Shared>,
    stopped: CancellationToken,
    _stop: DropGuard,
}

impl Tunnel {
    /// Connects in the background, and again whenever that is needed.
    pub fn start(settings: Settings) -> Result<Self> {
        let stack = match &settings {
            Settings::WireGuard(config) => Stack::for_wireguard(config)?,
            // The server gives the address.
            Settings::OpenVpn(..) => Stack::new(openvpn::MTU),
        };
        let shared = Arc::new(Shared::new(stack));
        let stopped = CancellationToken::new();
        let (work, probe) = (shared.clone(), shared.clone());
        let (stop_work, stop_probe) = (stopped.clone(), stopped.clone());
        tauri::async_runtime::spawn(async move {
            tokio::select! {
                _ = stop_work.cancelled() => {}
                _ = async {
                    match &settings {
                        Settings::WireGuard(config) => keep_connected(&work, config).await,
                        Settings::OpenVpn(config, login) => keep_openvpn_connected(&work, config, login).await,
                    }
                } => {}
            }
        });
        tauri::async_runtime::spawn(async move {
            tokio::select! {
                _ = stop_probe.cancelled() => {}
                _ = keep_probing(&probe) => {}
            }
        });
        Ok(Self { shared, _stop: stopped.clone().drop_guard(), stopped })
    }

    pub fn stop(&self) {
        self.stopped.cancel();
    }

    /// Resolves when the VPN is turned off or changed.
    pub async fn stopped(&self) {
        self.stopped.cancelled().await;
    }

    pub fn status(&self) -> Status {
        let answers = lock(&self.shared.answers);
        let connected = *self.shared.connected.borrow();
        let problem = if connected { None } else { lock(&self.shared.problem).clone() };
        Status {
            connected,
            received: self.shared.received.load(Relaxed),
            sent: self.shared.sent.load(Relaxed),
            delay: answers.delay,
            last_answer: answers.last.map(|x| x.elapsed()),
            connected_for: answers.since.map(|x| x.elapsed()),
            refused: problem.as_ref().is_some_and(|x| x.login),
            problem: problem.map(|x| x.text),
        }
    }

    pub async fn wait(&self, limit: Duration) -> bool {
        let mut connected = self.shared.connected.subscribe();
        timeout(limit, connected.wait_for(|x| *x)).await.is_ok_and(|x| x.is_ok())
    }

    pub async fn connect(&self, host: &str, port: u16) -> Result<Connection> {
        let mut result = Err(anyhow!("This address doesn't exist"));
        for address in self.shared.look_up(host).await? {
            result = self.shared.connect(address, port).await;
            if result.is_ok() {
                break;
            }
        }
        result
    }
}

impl Shared {
    fn new(stack: Stack) -> Self {
        Self {
            stack: Mutex::new(stack),
            wake: Notify::new(),
            received: AtomicU64::new(0),
            sent: AtomicU64::new(0),
            answers: Mutex::default(),
            connected: watch::Sender::new(false),
            names: Mutex::default(),
            problem: Mutex::default(),
        }
    }

    /// What has to be sent, and when to look again.
    pub fn take_outgoing(&self) -> (Vec<Vec<u8>>, Option<Duration>) {
        let (packets, wait) = lock(&self.stack).work();
        self.sent.fetch_add(packets.iter().map(|x| x.len() as u64).sum(), Relaxed);
        (packets, wait)
    }

    /// Something real came through the VPN.
    pub fn deliver(&self, packet: Vec<u8>) {
        self.received.fetch_add(packet.len() as u64, Relaxed);
        lock(&self.stack).packets.incoming.push_back(packet);
        let connected = *self.connected.borrow();
        let mut answers = lock(&self.answers);
        answers.last = Some(Instant::now());
        if !connected {
            answers.since = answers.last;
            drop(answers);
            self.connected.send_replace(true);
        }
    }

    pub fn set_network(&self, addresses: &[IpAddr], dns: &[IpAddr]) -> Result<()> {
        lock(&self.stack).set_network(addresses, dns)
    }

    fn set_problem(&self, text: impl Into<String>, login: bool) {
        *lock(&self.problem) = Some(Problem { text: text.into(), login });
        self.connected.send_replace(false);
    }

    async fn look_up(&self, host: &str) -> Result<Vec<IpAddr>> {
        if let Ok(address) = host.trim_matches(['[', ']']).parse() {
            return Ok(vec![address]);
        }
        let known = lock(&self.names).get(host).filter(|x| x.1.elapsed() < REMEMBER_NAMES).cloned();
        if let Some((addresses, _)) = known {
            return Ok(addresses);
        }
        let (v4, v6) = {
            let stack = lock(&self.stack);
            (stack.interface.ipv4_addr().is_some(), stack.interface.ipv6_addr().is_some())
        };
        let mut addresses = Vec::new();
        if v4 {
            addresses = self.ask(host, DnsQueryType::A).await.or_else(|e| if v6 { Ok(vec![]) } else { Err(e) })?;
        }
        if addresses.is_empty() && v6 {
            addresses = self.ask(host, DnsQueryType::Aaaa).await?;
        }
        if !addresses.is_empty() {
            lock(&self.names).insert(host.to_string(), (addresses.clone(), Instant::now()));
        }
        Ok(addresses)
    }

    /// Through the VPN too, so nobody else sees which addresses are looked up.
    async fn ask(&self, name: &str, kind: DnsQueryType) -> Result<Vec<IpAddr>> {
        struct Question<'a>(&'a Shared, Option<dns::QueryHandle>);
        impl Drop for Question<'_> {
            fn drop(&mut self) {
                if let Some(handle) = self.1 {
                    let mut stack = lock(&self.0.stack);
                    let dns = stack.dns;
                    stack.sockets.get_mut::<dns::Socket>(dns).cancel_query(handle);
                }
            }
        }
        let handle = {
            let mut stack = lock(&self.stack);
            let Stack { interface, sockets, dns, .. } = &mut *stack;
            sockets.get_mut::<dns::Socket>(*dns).start_query(interface.context(), name, kind)
        };
        let handle = handle.map_err(|_| anyhow!("This address can't be looked up"))?;
        let mut question = Question(self, Some(handle));
        self.wake.notify_one();
        poll_fn(|cx| {
            let mut stack = lock(&self.stack);
            let dns = stack.dns;
            let socket = stack.sockets.get_mut::<dns::Socket>(dns);
            match socket.get_query_result(handle) {
                Err(dns::GetQueryResultError::Pending) => {
                    socket.register_query_waker(handle, cx.waker());
                    Poll::Pending
                }
                result => {
                    question.1 = None;
                    let result = result.map(|x| x.into_iter().map(IpAddr::from).collect());
                    Poll::Ready(result.map_err(|_| anyhow!("This address can't be found")))
                }
            }
        })
        .await
    }

    async fn connect(self: &Arc<Self>, address: IpAddr, port: u16) -> Result<Connection> {
        let buffer = |size| tcp::SocketBuffer::new(vec![0; size]);
        let mut socket = tcp::Socket::new(buffer(RECEIVE_BUFFER), buffer(SEND_BUFFER));
        socket.set_nagle_enabled(false);
        socket.set_keep_alive(Some(KEEP_ALIVE));
        socket.set_timeout(Some(GIVE_UP));
        let handle = {
            let mut stack = lock(&self.stack);
            let own_port = stack.get_port();
            let remote = (IpAddress::from(address), port);
            socket
                .connect(stack.interface.context(), remote, own_port)
                .map_err(|_| anyhow!("The VPN can't reach this kind of address"))?;
            stack.sockets.add(socket)
        };
        let connection = Connection { shared: self.clone(), handle };
        self.wake.notify_one();
        let opened = poll_fn(|cx| {
            connection.with(|socket| {
                if socket.may_send() {
                    return Poll::Ready(Ok(()));
                }
                if !socket.is_open() {
                    return Poll::Ready(Err(anyhow!("The server refused the connection")));
                }
                socket.register_send_waker(cx.waker());
                Poll::Pending
            })
        });
        timeout(CONNECT_TIMEOUT, opened).await.context("The server didn't answer")??;
        Ok(connection)
    }
}

/// Like an ordinary connection, but through the VPN.
pub struct Connection {
    shared: Arc<Shared>,
    handle: SocketHandle,
}

impl Connection {
    fn with<R>(&self, f: impl FnOnce(&mut tcp::Socket<'static>) -> R) -> R {
        f(lock(&self.shared.stack).sockets.get_mut(self.handle))
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // At once, as the provider otherwise still counts it as being watched.
        self.with(|socket| socket.abort());
        lock(&self.shared.stack).closing.push(self.handle);
        self.shared.wake.notify_one();
    }
}

fn broken() -> io::Error {
    io::ErrorKind::ConnectionReset.into()
}

impl AsyncRead for Connection {
    fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let result = self.with(|socket| {
            if socket.can_recv() {
                let received = socket.recv_slice(buf.initialize_unfilled()).map_err(|_| broken())?;
                buf.advance(received);
                return Poll::Ready(Ok(()));
            }
            if socket.may_recv() {
                socket.register_recv_waker(cx.waker());
                return Poll::Pending;
            }
            Poll::Ready(match socket.recv_slice(&mut []) {
                Err(tcp::RecvError::Finished) => Ok(()),
                _ => Err(broken()),
            })
        });
        if result.is_ready() {
            // The other side may send more now.
            self.shared.wake.notify_one();
        }
        result
    }
}

impl AsyncWrite for Connection {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        let result = self.with(|socket| {
            if !socket.may_send() {
                return Poll::Ready(Err(broken()));
            }
            if !socket.can_send() {
                socket.register_send_waker(cx.waker());
                return Poll::Pending;
            }
            Poll::Ready(socket.send_slice(buf).map_err(|_| broken()))
        });
        self.shared.wake.notify_one();
        result
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.with(|socket| socket.close());
        self.shared.wake.notify_one();
        Poll::Ready(Ok(()))
    }
}

/// Asks something small all the time. That shows whether data really gets through, and how fast.
async fn keep_probing(shared: &Shared) {
    loop {
        let started = Instant::now();
        let answer = timeout(PROBE_TIMEOUT, shared.ask(PROBE_NAME, DnsQueryType::A)).await;
        if matches!(answer, Ok(Ok(_))) {
            lock(&shared.answers).delay = Some(started.elapsed());
        }
        sleep(PROBE_EVERY.saturating_sub(started.elapsed()).max(Duration::from_millis(500))).await;
    }
}

async fn keep_connected(shared: &Shared, config: &Config) {
    loop {
        let problem = match open_udp(config.endpoint.as_str()).await {
            Ok(socket) => {
                lock(&shared.answers).greeted = false;
                run(shared, config, &socket).await;
                let answers = lock(&shared.answers);
                if answers.last.is_some() {
                    "The VPN stopped answering. Trying again. If this keeps happening, the file may have expired"
                } else if answers.greeted {
                    "The VPN server answers, but has no internet. Try another file"
                } else {
                    "The VPN server isn't answering. The file may have expired: download a new one from your VPN provider"
                }
            }
            Err(_) => {
                sleep(RETRY_AFTER).await;
                "The VPN server can't be found. Check that your internet works"
            }
        };
        shared.set_problem(problem, false);
    }
}

async fn keep_openvpn_connected(shared: &Shared, config: &openvpn::Config, login: &Option<Login>) {
    let mut at = 0;
    loop {
        let server = &config.servers[at % config.servers.len()];
        let end = openvpn::run(shared, config, server, login.clone()).await;
        let pause = match &end {
            Err(_) => {
                shared.set_problem("The VPN server can't be found. Check that your internet works", false);
                RETRY_AFTER
            }
            Ok(end) => match &end.failure {
                Failure::Login(_) => {
                    shared.set_problem(end.failure.to_string(), true);
                    RETRY_LOGIN_AFTER
                }
                Failure::Impossible(problem) => {
                    shared.set_problem(problem, false);
                    RETRY_IMPOSSIBLE_AFTER
                }
                Failure::Lost => {
                    shared.set_problem(
                        if end.ready {
                            "The VPN stopped answering. Trying again"
                        } else if end.heard {
                            "The VPN server answers, but doesn't let Mango IPTV Player in. Trying again"
                        } else {
                            "The VPN server isn't answering. Trying again. If this keeps happening, download a new file from your VPN provider"
                        },
                        false,
                    );
                    if end.ready { Duration::ZERO } else { RETRY_AFTER }
                }
            },
        };
        // The next one, if there are more. After working for a while, the same one first.
        if !end.is_ok_and(|x| x.ready) {
            at += 1;
        }
        sleep(pause).await;
    }
}

pub async fn open_udp(endpoint: impl ToSocketAddrs) -> io::Result<UdpSocket> {
    let mut addresses: Vec<SocketAddr> = tokio::net::lookup_host(endpoint).await?.collect();
    // Works on every connection.
    addresses.sort_by_key(|x| !x.is_ipv4());
    let address = addresses.first().ok_or(io::ErrorKind::NotFound)?;
    let any = if address.is_ipv4() { IpAddr::V4(Ipv4Addr::UNSPECIFIED) } else { IpAddr::V6(Ipv6Addr::UNSPECIFIED) };
    let socket = UdpSocket::bind((any, 0)).await?;
    _ = SockRef::from(&socket).set_recv_buffer_size(WINDOWS_BUFFER);
    socket.connect(address).await?;
    Ok(socket)
}

fn new_tunnel(config: &Config) -> Tunn {
    Tunn::new(
        StaticSecret::from(config.private_key),
        PublicKey::from(config.public_key),
        config.preshared_key,
        None,
        random() as u32 >> 8,
        None,
    )
}

/// Returns once the server has stopped answering.
async fn run(shared: &Shared, config: &Config, socket: &UdpSocket) {
    let mut tunnel = new_tunnel(config);
    let (mut buffer, mut reply) = (vec![0; MAX_PACKET], vec![0; MAX_PACKET]);
    let mut timers = tokio::time::interval(TIMERS);
    let started = Instant::now();
    let mut heard = started;
    let mut errors = 0;
    loop {
        let (packets, wait) = shared.take_outgoing();
        for packet in packets {
            if let TunnResult::WriteToNetwork(data) = tunnel.encapsulate(&packet, &mut reply) {
                // If it gets lost, it's sent again.
                _ = socket.send(data).await;
            }
        }
        tokio::select! {
            received = socket.recv(&mut buffer) => match received {
                Ok(mut size) => {
                    for _ in 0..MAX_AT_ONCE {
                        if handle(shared, &mut tunnel, socket, &buffer[..size], &mut reply).await {
                            heard = Instant::now();
                        }
                        match socket.try_recv(&mut buffer) {
                            Ok(next) => size = next,
                            Err(_) => break,
                        }
                    }
                }
                // Windows reports here, one by one, what didn't arrive. Only waits if there's no end to it.
                Err(_) => {
                    errors += 1;
                    if errors % MAX_AT_ONCE == 0 {
                        sleep(Duration::from_millis(50)).await;
                    }
                }
            },
            _ = shared.wake.notified() => {}
            _ = sleep(wait.unwrap_or(TIMERS)) => {}
            _ = timers.tick() => {
                if let TunnResult::WriteToNetwork(data) = tunnel.update_timers(&mut reply) {
                    _ = socket.send(data).await;
                }
                if heard.elapsed() > LOST_AFTER {
                    return;
                }
            }
        }
    }
}

/// Returns whether it was something real from the server.
async fn handle(shared: &Shared, tunnel: &mut Tunn, socket: &UdpSocket, data: &[u8], reply: &mut [u8]) -> bool {
    let mut data = data;
    loop {
        match tunnel.decapsulate(None, data, reply) {
            TunnResult::WriteToNetwork(answer) => {
                lock(&shared.answers).greeted = true;
                _ = socket.send(answer).await;
                // There may be more that had to wait for this.
                data = &[];
            }
            TunnResult::WriteToTunnelV4(packet, _) | TunnResult::WriteToTunnelV6(packet, _) => {
                shared.deliver(packet.to_vec());
                return true;
            }
            TunnResult::Done | TunnResult::Err(_) => return false,
        }
    }
}

#[cfg(test)]
#[path = "pretend_server.rs"]
pub mod pretend_server;

/// A VPN server on this PC, with a small internet of its own: every name exists, and every address answers.
#[cfg(test)]
pub mod test_tunnel {
    use super::*;
    use smoltcp::wire::{IpProtocol, Ipv4Packet, UdpPacket};
    use std::sync::atomic::AtomicBool;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    pub const PAGE: usize = 30_000_000;
    /// So it shows when something arrives in the wrong place.
    const PATTERN: usize = 251;

    fn config(own: &StaticSecret, other: &StaticSecret, endpoint: String) -> Config {
        Config {
            private_key: own.to_bytes(),
            addresses: vec!["10.9.0.2".parse().unwrap()],
            dns: vec!["10.9.0.1".parse().unwrap()],
            mtu: 1380,
            public_key: PublicKey::from(other).to_bytes(),
            preshared_key: Some([7; 32]),
            endpoint,
        }
    }

    /// Answers a question for the address of a name with 10.9.0.80.
    fn answer_name(packet: &[u8]) -> Option<Vec<u8>> {
        let question = Ipv4Packet::new_checked(packet).ok()?;
        if question.next_header() != IpProtocol::Udp {
            return None;
        }
        let udp = UdpPacket::new_checked(question.payload()).ok()?;
        let mut data = udp.payload().to_vec();
        data[2] = 0x81;
        data[3] = 0x80;
        data[7] = 1;
        data.extend([0xc0, 0x0c, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 10, 9, 0, 80]);
        let mut reply = vec![0; 28 + data.len()];
        let length = reply.len() as u16;
        let mut ip = Ipv4Packet::new_unchecked(&mut reply);
        ip.set_version(4);
        ip.set_header_len(20);
        ip.set_total_len(length);
        ip.set_hop_limit(64);
        ip.set_next_header(IpProtocol::Udp);
        ip.set_src_addr(question.dst_addr());
        ip.set_dst_addr(question.src_addr());
        let mut out = UdpPacket::new_unchecked(ip.payload_mut());
        out.set_src_port(53);
        out.set_dst_port(udp.src_port());
        out.set_len(8 + data.len() as u16);
        out.payload_mut().copy_from_slice(&data);
        out.fill_checksum(&question.dst_addr().into(), &question.src_addr().into());
        ip.fill_checksum();
        Some(reply)
    }

    /// What's behind a pretend server.
    pub trait Behind: Send {
        fn work(&mut self) -> (Vec<Vec<u8>>, Duration);
        fn deliver(&mut self, packet: &[u8]);
    }

    /// A small internet: every name exists, and every address answers with a page.
    pub struct Internet {
        stack: Stack,
        web: Vec<(SocketHandle, usize)>,
        pattern: Vec<u8>,
    }

    impl Internet {
        pub fn new(lossy: bool) -> Self {
            let mut stack = Stack::new(1380);
            stack.set_network(&["10.9.0.1".parse().unwrap()], &["10.9.0.1".parse().unwrap()]).unwrap();
            stack.interface.set_any_ip(true);
            // After a loss it sends all of this again, which real servers don't.
            let at_once = if lossy { 64 << 10 } else { 4 << 20 };
            let mut web = Vec::new();
            for _ in 0..4 {
                let buffer = |size| tcp::SocketBuffer::new(vec![0; size]);
                let mut socket = tcp::Socket::new(buffer(65536), buffer(at_once));
                socket.listen(80).unwrap();
                web.push((stack.sockets.add(socket), 0));
            }
            Self { stack, web, pattern: (0..65536 + PATTERN).map(|x| (x % PATTERN) as u8).collect() }
        }

    }

    impl Behind for Internet {
        fn work(&mut self) -> (Vec<Vec<u8>>, Duration) {
            let Self { stack, web, pattern } = self;
            for (handle, left) in web {
                let socket = stack.sockets.get_mut::<tcp::Socket>(*handle);
                if !socket.is_open() {
                    *left = 0;
                    socket.listen(80).unwrap();
                }
                if socket.can_recv() {
                    socket.recv(|x| (x.len(), ())).unwrap();
                    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {PAGE}\r\nConnection: keep-alive\r\n\r\n");
                    socket.send_slice(head.as_bytes()).unwrap();
                    *left = PAGE;
                }
                while *left > 0 && socket.can_send() {
                    let from = (PAGE - *left) % PATTERN;
                    *left -= socket.send_slice(&pattern[from..from + (*left).min(65536)]).unwrap();
                }
            }
            let (mut packets, wait) = stack.work();
            packets.append(&mut stack.packets.outgoing);
            (packets, wait.unwrap_or(TIMERS).min(TIMERS))
        }

        fn deliver(&mut self, packet: &[u8]) {
            match answer_name(packet) {
                Some(answer) => self.stack.packets.outgoing.push(answer),
                None => self.stack.packets.incoming.push_back(packet.to_vec()),
            }
        }
    }

    /// Loses one in so many packets.
    async fn serve(socket: UdpSocket, config: Config, silent: Arc<AtomicBool>, lose: usize) {
        let mut internet = Internet::new(lose != 0);
        let mut tunnel = new_tunnel(&config);
        let (mut buffer, mut reply) = (vec![0; MAX_PACKET], vec![0; MAX_PACKET]);
        let mut client = None;
        let mut count = 0;
        loop {
            let (packets, wait) = internet.work();
            for packet in packets {
                if let TunnResult::WriteToNetwork(data) = tunnel.encapsulate(&packet, &mut reply) {
                    count += 1;
                    if lose == 0 || count % lose != 0 {
                        _ = socket.send_to(data, client.unwrap()).await;
                    }
                }
            }
            let Ok(Ok((size, from))) = timeout(wait, socket.recv_from(&mut buffer)).await else {
                continue;
            };
            if silent.load(Relaxed) {
                continue;
            }
            client = Some(from);
            let mut data = &buffer[..size];
            loop {
                match tunnel.decapsulate(None, data, &mut reply) {
                    TunnResult::WriteToNetwork(answer) => {
                        _ = socket.send_to(answer, from).await;
                        data = &[];
                    }
                    TunnResult::WriteToTunnelV4(packet, _) => {
                        internet.deliver(packet);
                        break;
                    }
                    _ => break,
                }
            }
        }
    }

    async fn start(lose: usize) -> (Tunnel, Arc<AtomicBool>) {
        let (own, other) = (StaticSecret::from([3; 32]), StaticSecret::from([5; 32]));
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        _ = SockRef::from(&socket).set_recv_buffer_size(WINDOWS_BUFFER);
        let endpoint = socket.local_addr().unwrap().to_string();
        let silent = Arc::new(AtomicBool::new(false));
        tauri::async_runtime::spawn(serve(socket, config(&other, &own, String::new()), silent.clone(), lose));
        (Tunnel::start(Settings::WireGuard(config(&own, &other, endpoint).into())).unwrap(), silent)
    }

    /// With a real OpenVPN file, given by MANGOIPTV_VPN_FILE, but without a login. The server should answer that it's wrong,
    /// once. Shows nothing that's in the file.
    #[test]
    #[ignore]
    fn test_real_openvpn_server() {
        let path = std::env::var("MANGOIPTV_VPN_FILE").unwrap();
        let config = openvpn::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
        let login = Login { username: "nobody".into(), password: "nothing".into() };
        tauri::async_runtime::block_on(async {
            let started = Instant::now();
            let shared = Shared::new(Stack::new(openvpn::MTU));
            let end = openvpn::run(&shared, &config, &config.servers[0], Some(login)).await.ok().unwrap();
            println!("answered: {}, let in: {}, after {} ms: {}", end.heard, end.ready, started.elapsed().as_millis(), end.failure);
            assert!(end.heard && matches!(end.failure, Failure::Login(_)));
        });
    }

    pub async fn get_page(tunnel: &Tunnel) -> usize {
        let mut connection = tunnel.connect("anything.example.test", 80).await.unwrap();
        connection.write_all(b"GET / HTTP/1.1\r\n\r\n").await.unwrap();
        let (mut size, mut part, mut head) = (0, vec![0; 65536], Vec::new());
        while !head.ends_with(b"\r\n\r\n") {
            head.push(connection.read_u8().await.unwrap());
        }
        while size < PAGE {
            let more = connection.read(&mut part).await.unwrap();
            assert!(more > 0);
            assert!(part[..more].iter().enumerate().all(|(i, x)| *x as usize == (size + i) % PATTERN));
            size += more;
        }
        size
    }

    #[test]
    fn test_everything_gets_through() {
        tauri::async_runtime::block_on(async {
            for lose in [0, 200] {
                let (tunnel, _) = start(lose).await;
                assert!(tunnel.wait(Duration::from_secs(5)).await);
                let started = Instant::now();
                let (a, b) = tokio::join!(get_page(&tunnel), get_page(&tunnel));
                assert!(a == PAGE && b == PAGE);
                let speed = (a + b) as f64 * 8.0 / 1e6 / started.elapsed().as_secs_f64();
                println!("loses 1 in {lose}: {speed:.0} Mbps, delay {:?}", tunnel.status().delay);
                assert!(tunnel.status().received >= 2 * PAGE as u64);
            }
        });
    }

    /// Takes half a minute, as it waits for the connection to be given up.
    #[test]
    #[ignore]
    fn test_comes_back() {
        tauri::async_runtime::block_on(async {
            let (tunnel, silent) = start(0).await;
            assert!(tunnel.wait(Duration::from_secs(5)).await);
            silent.store(true, Relaxed);
            sleep(LOST_AFTER + Duration::from_secs(2)).await;
            assert!(!tunnel.status().connected);
            assert!(tunnel.status().problem.unwrap().contains("stopped answering"));
            silent.store(false, Relaxed);
            let started = Instant::now();
            assert!(tunnel.wait(Duration::from_secs(20)).await);
            println!("back after {:?}", started.elapsed());
            assert_eq!(get_page(&tunnel).await, PAGE);
        });
    }
}
