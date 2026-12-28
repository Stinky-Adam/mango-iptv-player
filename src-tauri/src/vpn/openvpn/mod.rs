//! An OpenVPN connection inside the app. Like the WireGuard one, Windows doesn't know about it.

mod config;
mod crypto;
mod session;
#[cfg(test)]
mod test_openvpn;
#[cfg(test)]
pub use test_openvpn::{SERVER as TEST_CERTIFICATE, SERVER_KEY as TEST_KEY};
mod tls;

use std::{
    future::pending,
    io::{self, ErrorKind::WouldBlock},
    time::{Duration, Instant},
};

use tokio::{
    net::{TcpStream, UdpSocket},
    time::{sleep, timeout},
};

pub use config::{Config, is_openvpn, parse};
use config::Server;
pub use session::Failure;
use session::{Received, Session};

use super::tunnel::{LOST_AFTER, MAX_AT_ONCE, MAX_PACKET, Shared, TIMERS, open_udp};

/// Leaves room for what OpenVPN adds, on every connection.
pub const MTU: usize = 1380;
/// For looking up names when the server doesn't say where. Only ever asked through the VPN.
const DEFAULT_DNS: [std::net::IpAddr; 2] = [
    std::net::IpAddr::V4(std::net::Ipv4Addr::new(1, 1, 1, 1)),
    std::net::IpAddr::V4(std::net::Ipv4Addr::new(8, 8, 8, 8)),
];
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// From the first packet until the server has let us in.
const READY_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Login {
    pub username: String,
    pub password: String,
}

/// Why a connection ended.
pub struct End {
    pub failure: Failure,
    /// The server answered.
    pub heard: bool,
    /// It let us in.
    pub ready: bool,
}

/// Returns once the connection has ended. An error means that the server can't be found.
pub async fn run(shared: &Shared, config: &Config, server: &Server, login: Option<Login>) -> io::Result<End> {
    let mut socket = Socket::open(server).await?;
    let session = match Session::new(config, login, server.tcp) {
        Ok(session) => session,
        Err(failure) => return Ok(End { failure, heard: false, ready: false }),
    };
    let mut link = Link { session, socket: &mut socket };
    let mut end = End { failure: Failure::Lost, heard: false, ready: false };
    if let Err(failure) = link.keep_going(shared, &mut end).await {
        end.failure = failure;
    }
    Ok(end)
}

struct Link<'a> {
    session: Session<'a>,
    socket: &'a mut Socket,
}

impl Drop for Link<'_> {
    fn drop(&mut self) {
        if let Some(goodbye) = self.session.say_goodbye() {
            self.socket.send(&goodbye);
        }
    }
}

impl Link<'_> {
    async fn keep_going(&mut self, shared: &Shared, end: &mut End) -> Result<(), Failure> {
        let started = Instant::now();
        let mut heard = started;
        let mut timers = tokio::time::interval(TIMERS);
        let mut packets = Vec::new();
        loop {
            let mut wait = None;
            if end.ready {
                let (outgoing, next) = shared.take_outgoing();
                wait = next;
                for packet in outgoing {
                    // If it gets lost, it's sent again. Without a number left it's time for a new connection.
                    let packet = self.session.seal(packet).ok_or(Failure::Lost)?;
                    self.socket.send(&packet);
                }
            }
            self.session.take_outgoing().iter().for_each(|x| self.socket.send(x));
            tokio::select! {
                result = self.socket.receive(&mut packets) => {
                    result.map_err(|_| Failure::Lost)?;
                    for packet in packets.drain(..) {
                        match self.session.receive(&packet)? {
                            Received::Nothing => continue,
                            Received::Alive => {}
                            Received::Packet(packet) => shared.deliver(packet),
                        }
                        end.heard = true;
                        heard = Instant::now();
                    }
                    if let Some(network) = self.session.take_network() {
                        let dns = if network.dns.is_empty() { DEFAULT_DNS.to_vec() } else { network.dns };
                        shared.set_network(&network.addresses, &dns).map_err(|e| Failure::Impossible(e.to_string()))?;
                        end.ready = true;
                    }
                }
                _ = shared.wake.notified() => {}
                _ = sleep(wait.unwrap_or(TIMERS)) => {}
                _ = timers.tick() => {
                    self.session.tick()?;
                    if heard.elapsed() > LOST_AFTER || (!end.ready && started.elapsed() > READY_TIMEOUT) {
                        return Err(Failure::Lost);
                    }
                }
            }
        }
    }
}

enum Socket {
    Udp { socket: UdpSocket, buffer: Vec<u8>, errors: usize },
    /// Every packet has its length in front.
    Tcp { stream: TcpStream, incoming: Vec<u8>, outgoing: Vec<u8> },
}

impl Socket {
    async fn open(server: &Server) -> io::Result<Self> {
        let address = (server.host.as_str(), server.port);
        if !server.tcp {
            let socket = open_udp(address).await?;
            return Ok(Self::Udp { socket, buffer: vec![0; MAX_PACKET], errors: 0 });
        }
        let stream = timeout(CONNECT_TIMEOUT, TcpStream::connect(address)).await??;
        stream.set_nodelay(true)?;
        Ok(Self::Tcp { stream, incoming: Vec::new(), outgoing: Vec::new() })
    }

    fn send(&mut self, packet: &[u8]) {
        match self {
            Self::Udp { socket, .. } => _ = socket.try_send(packet),
            Self::Tcp { outgoing, .. } => {
                outgoing.extend((packet.len() as u16).to_be_bytes());
                outgoing.extend(packet);
                self.flush();
            }
        }
    }

    /// Whatever doesn't fit has to wait until `receive`.
    fn flush(&mut self) {
        if let Self::Tcp { stream, outgoing, .. } = self {
            while !outgoing.is_empty()
                && let Ok(sent) = stream.try_write(outgoing)
            {
                outgoing.drain(..sent);
            }
        }
    }

    /// Can be stopped at any time without losing something.
    async fn receive(&mut self, packets: &mut Vec<Vec<u8>>) -> io::Result<()> {
        match self {
            Self::Udp { socket, buffer, errors } => {
                match socket.recv(buffer).await {
                    Ok(size) => packets.push(buffer[..size].to_vec()),
                    // Windows reports here, one by one, what didn't arrive. Only waits if there's no end to it.
                    Err(_) => {
                        *errors += 1;
                        if *errors % MAX_AT_ONCE == 0 {
                            sleep(Duration::from_millis(50)).await;
                        }
                    }
                }
                while packets.len() < MAX_AT_ONCE
                    && let Ok(size) = socket.try_recv(buffer)
                {
                    packets.push(buffer[..size].to_vec());
                }
            }
            Self::Tcp { stream, incoming, outgoing } => {
                let writable = async {
                    if outgoing.is_empty() { pending().await } else { stream.writable().await }
                };
                tokio::select! {
                    result = stream.readable() => result?,
                    result = writable => {
                        result?;
                        self.flush();
                        return Ok(());
                    }
                }
                incoming.reserve(MAX_PACKET);
                match stream.try_read_buf(incoming) {
                    Ok(0) => return Err(io::ErrorKind::ConnectionReset.into()),
                    Err(e) if e.kind() != WouldBlock => return Err(e),
                    _ => {}
                }
                let mut rest = &incoming[..];
                while let Some((length, after)) = rest.split_first_chunk::<2>()
                    && let Some((packet, after)) = after.split_at_checked(u16::from_be_bytes(*length) as usize)
                {
                    packets.push(packet.to_vec());
                    rest = after;
                }
                let used = incoming.len() - rest.len();
                incoming.drain(..used);
            }
        }
        Ok(())
    }
}
