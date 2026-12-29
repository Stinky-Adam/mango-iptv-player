//! The conversation with an OpenVPN server: who is who, making keys together, and getting an address.
//! It only turns packets into other packets. Sending them is up to `run`.

use std::{
    collections::{BTreeMap, VecDeque},
    fmt,
    io::{BufRead, Write},
    net::IpAddr,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use rustls::{ClientConfig, ClientConnection};

use super::{
    Login,
    config::Config,
    crypto::{Cipher, DataKeys, Framing, HEAD, Randoms, fill_random, make_keys},
    tls,
};

// Kinds of packets
pub const SOFT_RESET: u8 = 3;
pub const CONTROL: u8 = 4;
pub const ACK: u8 = 5;
pub const DATA_V1: u8 = 6;
pub const RESET_CLIENT: u8 = 7;
pub const RESET_SERVER: u8 = 8;
pub const DATA_V2: u8 = 9;

/// Fits in one packet on every connection.
const MAX_PART: usize = 1100;
/// How many can be on their way, and how far ahead of the expected one they can arrive.
const MAX_UNANSWERED: usize = 4;
const MAX_AHEAD: u32 = 32;
const MAX_ACKS: usize = 4;
const SEND_AGAIN: Duration = Duration::from_secs(1);
const ASK_AGAIN: Duration = Duration::from_secs(3);
/// By then the server uses the new keys too, even when nothing arrived with them yet.
const SURELY_READY: Duration = Duration::from_secs(10);
/// Enough for every answer. More is never kept.
const MAX_TEXT: usize = 64 << 10;

pub const PING: [u8; 16] = [0x2a, 0x18, 0x7b, 0xf3, 0x64, 0x1e, 0xb4, 0xcb, 0x07, 0xed, 0x2d, 0x0a, 0x98, 0x1f, 0xc7, 0x48];
/// Says that this is the last packet, so the server doesn't keep a place taken.
const GOODBYE: [u8; 17] =
    [0x28, 0x7f, 0x34, 0x6b, 0xd4, 0xef, 0x7a, 0x81, 0x2d, 0x56, 0xb8, 0xd3, 0xaf, 0xc5, 0x45, 0x9c, 6];

#[derive(Debug, PartialEq)]
pub enum Failure {
    /// The username or password is wrong, or can't be used now. With what the server said about it.
    Login(String),
    /// Trying again doesn't help. In plain words.
    Impossible(String),
    /// Trying again may help.
    Lost,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Login(reason) if reason.is_empty() => {
                f.write_str("Your VPN provider didn't accept this username and password")
            }
            Self::Login(reason) => write!(f, "Your VPN provider didn't let you in. It says: {reason}"),
            Self::Impossible(problem) => f.write_str(problem),
            Self::Lost => f.write_str("The VPN stopped answering. Trying again"),
        }
    }
}

type Result<T> = std::result::Result<T, Failure>;

#[derive(Debug, PartialEq)]
pub enum Received {
    /// Not from the server, or not whole.
    Nothing,
    /// The server is there.
    Alive,
    Packet(Vec<u8>),
}

/// What the server gave.
#[derive(Debug, PartialEq)]
pub struct Network {
    pub addresses: Vec<IpAddr>,
    pub dns: Vec<IpAddr>,
}

struct Unanswered {
    number: u32,
    kind: u8,
    part: Vec<u8>,
    sent: Instant,
    times: u32,
}

/// One set of keys, and the encrypted conversation it's made in. There's a new one every hour or so.
struct Channel {
    id: u8,
    tls: ClientConnection,
    randoms: Randoms,
    secret: [u8; 48],
    /// Our part of the keys has been sent.
    introduced: bool,
    material: Option<Box<[u8; 256]>>,
    keys: Option<DataKeys>,
    ready: Option<Instant>,
    /// Something arrived with these keys.
    used: bool,
    next: u32,
    queue: VecDeque<(u8, Vec<u8>)>,
    unanswered: Vec<Unanswered>,
    expected: u32,
    early: BTreeMap<u32, Vec<u8>>,
    acks: Vec<u32>,
    text: Vec<u8>,
}

impl Channel {
    fn new(id: u8, kind: u8, tls: &Arc<ClientConfig>) -> Result<Self> {
        let mut secret = [0; 48];
        fill_random(&mut secret);
        Ok(Self {
            id,
            tls: ClientConnection::new(tls.clone(), tls::name())
                .map_err(|_| Failure::Impossible("This OpenVPN file can't be used. Try another file".into()))?,
            randoms: Randoms::new(),
            secret,
            introduced: false,
            material: None,
            keys: None,
            ready: None,
            used: false,
            next: 0,
            queue: [(kind, Vec::new())].into(),
            unanswered: Vec::new(),
            expected: 0,
            early: BTreeMap::new(),
            acks: Vec::new(),
            text: Vec::new(),
        })
    }

    /// Puts what the encryption wants to say in the queue.
    fn collect(&mut self) {
        let mut data = Vec::new();
        while self.tls.wants_write() && self.tls.write_tls(&mut data).is_ok_and(|x| x > 0) {}
        self.queue.extend(data.chunks(MAX_PART).map(|x| (CONTROL, x.to_vec())));
    }

    /// The next message. They have to stay apart, as the first one doesn't say where it ends.
    fn hear(&mut self) -> Option<Vec<u8>> {
        let mut reader = self.tls.reader();
        let data = reader.fill_buf().ok().filter(|x| !x.is_empty())?.to_vec();
        reader.consume(data.len());
        Some(data)
    }

    fn say(&mut self, data: &[u8]) {
        // This only fails when the memory is full.
        _ = self.tls.writer().write_all(data);
    }
}

pub struct Session<'a> {
    config: &'a Config,
    login: Option<Login>,
    tls: Arc<ClientConfig>,
    /// Over TCP nothing gets lost.
    reliable: bool,
    own: [u8; 8],
    other: Option<[u8; 8]>,
    stamp: u32,
    /// The newest is last.
    channels: Vec<Channel>,
    out: Vec<Vec<u8>>,
    asked: Option<Instant>,
    answer: String,
    cipher: Option<Cipher>,
    framing: Framing,
    peer: Option<u32>,
    network: Option<Network>,
}

impl<'a> Session<'a> {
    pub fn new(config: &'a Config, login: Option<Login>, reliable: bool) -> Result<Self> {
        let tls = tls::get_config(config)?;
        let mut own = [0; 8];
        fill_random(&mut own);
        let mut session = Self {
            config,
            login,
            reliable,
            own,
            other: None,
            stamp: 0,
            channels: vec![Channel::new(0, RESET_CLIENT, &tls)?],
            tls,
            out: Vec::new(),
            asked: None,
            answer: String::new(),
            cipher: None,
            framing: config.framing,
            peer: None,
            network: None,
        };
        session.send();
        Ok(session)
    }

    /// Everything that has to go to the server now.
    pub fn take_outgoing(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.out)
    }

    /// Once, when the server has let us in.
    pub fn take_network(&mut self) -> Option<Network> {
        self.network.take()
    }

    pub fn is_ready(&self) -> bool {
        self.cipher.is_some() && self.channels.iter().any(|x| x.keys.is_some())
    }

    /// Call a few times per second.
    pub fn tick(&mut self) -> Result<()> {
        if self.cipher.is_none()
            && self.channels[0].material.is_some()
            && self.asked.is_none_or(|x| x.elapsed() > ASK_AGAIN)
        {
            self.asked = Some(Instant::now());
            self.channels[0].say(b"PUSH_REQUEST\0");
            self.channels[0].collect();
        }
        self.send();
        Ok(())
    }

    pub fn receive(&mut self, packet: &[u8]) -> Result<Received> {
        let Some(first) = packet.first() else {
            return Ok(Received::Nothing);
        };
        match first >> 3 {
            DATA_V1 => Ok(self.open(packet, 1, false)),
            DATA_V2 => Ok(self.open(packet, 4, true)),
            _ => {
                let result = self.converse(packet)?;
                self.send();
                Ok(result)
            }
        }
    }

    // Data

    /// Nothing if it can't be sent now.
    pub fn seal(&mut self, packet: Vec<u8>) -> Option<Vec<u8>> {
        let newest = self.channels.iter().rposition(|x| {
            x.keys.is_some() && (x.used || x.id == 0 || x.ready.is_some_and(|x| x.elapsed() > SURELY_READY))
        });
        let at = newest.or_else(|| self.channels.iter().position(|x| x.keys.is_some()))?;
        let channel = &mut self.channels[at];
        let data = self.framing.add(packet);
        let keys = channel.keys.as_mut()?;
        match self.peer {
            Some(peer) => {
                let [_, a, b, c] = peer.to_be_bytes();
                keys.seal(&[DATA_V2 << 3 | channel.id, a, b, c], true, data)
            }
            None => keys.seal(&[DATA_V1 << 3 | channel.id], false, data),
        }
    }

    pub fn say_goodbye(&mut self) -> Option<Vec<u8>> {
        self.seal(GOODBYE.to_vec())
    }

    fn open(&mut self, packet: &[u8], head: usize, signed: bool) -> Received {
        let id = packet[0] & 7;
        for channel in self.channels.iter_mut().rev().filter(|x| x.id == id) {
            let Some(data) = channel.keys.as_mut().and_then(|x| x.open(packet, head, signed)) else {
                continue;
            };
            channel.used = true;
            // The file can ask for something that the server doesn't do, without saying so.
            if matches!(self.framing, Framing::Front | Framing::Swap) && is_bare(&data) {
                self.framing = Framing::None;
            }
            return match self.framing.remove(data) {
                // The rest is for checking the settings, which isn't needed.
                Some(data) if data != PING && data.first().is_some_and(|x| matches!(x >> 4, 4 | 6)) => {
                    Received::Packet(data)
                }
                _ => Received::Alive,
            };
        }
        Received::Nothing
    }

    // The conversation

    fn converse(&mut self, packet: &[u8]) -> Result<Received> {
        let Some((head, body)) = self.config.wrap.unwrap(packet) else {
            return Ok(Received::Nothing);
        };
        let (kind, id) = (head[0] >> 3, head[0] & 7);
        let from: [u8; 8] = head[1..].try_into().expect("8 bytes");
        if kind == RESET_SERVER && self.other.is_none() {
            self.other = Some(from);
        }
        if self.other != Some(from) || !matches!(kind, SOFT_RESET | CONTROL | ACK | RESET_SERVER) {
            return Ok(Received::Nothing);
        }
        let Some((acks, number, part)) = split_control(&body, kind) else {
            return Ok(Received::Nothing);
        };
        // The server wants new keys.
        if kind == SOFT_RESET && self.is_ready() && !self.channels.iter().any(|x| x.id == id) {
            // The last ones stay, for what's still on its way.
            let last = self.channels.iter().rposition(|x| x.keys.is_some()).unwrap_or_default();
            self.channels = vec![self.channels.swap_remove(last), Channel::new(id, SOFT_RESET, &self.tls)?];
        }
        let Some(at) = self.channels.iter().position(|x| x.id == id) else {
            return Ok(Received::Nothing);
        };
        let channel = &mut self.channels[at];
        channel.unanswered.retain(|x| !acks.contains(&x.number));
        let Some(number) = number else {
            return Ok(Received::Alive);
        };
        if number >= channel.expected + MAX_AHEAD {
            return Ok(Received::Nothing);
        }
        if !channel.acks.contains(&number) {
            channel.acks.push(number);
        }
        if number >= channel.expected {
            channel.early.insert(number, part.to_vec());
        }
        loop {
            let channel = &mut self.channels[at];
            let Some(part) = channel.early.remove(&channel.expected) else {
                break;
            };
            channel.expected += 1;
            self.read(at, &part)?;
        }
        Ok(Received::Alive)
    }

    /// The next piece of the encrypted conversation.
    fn read(&mut self, at: usize, mut part: &[u8]) -> Result<()> {
        let channel = &mut self.channels[at];
        while !part.is_empty() {
            if channel.tls.read_tls(&mut part).map_err(|_| Failure::Lost)? == 0 {
                return Err(Failure::Lost);
            }
            channel.tls.process_new_packets().map_err(|e| tls::explain(&e))?;
        }
        if !channel.introduced && !channel.tls.is_handshaking() {
            channel.introduced = true;
            let introduction = introduce(channel, self.login.as_ref(), self.reliable, self.config.framing);
            channel.say(&introduction);
        }
        channel.collect();
        while let Some(data) = self.channels[at].hear() {
            self.follow(at, data)?;
        }
        Ok(())
    }

    /// One message from the server.
    fn follow(&mut self, at: usize, data: Vec<u8>) -> Result<()> {
        let channel = &mut self.channels[at];
        if channel.material.is_none() {
            let server = read_introduction(&data).ok_or(Failure::Lost)?;
            let other = self.other.ok_or(Failure::Lost)?;
            let material = make_keys(&channel.secret, (&channel.randoms, self.own), (&server, other));
            channel.secret = [0; 48];
            channel.keys = self.cipher.map(|x| DataKeys::new(x, &material, false));
            channel.material = Some(material);
            channel.ready = Some(Instant::now());
            return Ok(());
        }
        channel.text.extend(data);
        if channel.text.len() > MAX_TEXT {
            return Err(Failure::Lost);
        }
        while let Some(end) = self.channels[at].text.iter().position(|x| *x == 0) {
            let message: Vec<u8> = self.channels[at].text.drain(..=end).collect();
            self.understand(String::from_utf8_lossy(&message[..end]).trim())?;
        }
        Ok(())
    }

    fn understand(&mut self, message: &str) -> Result<()> {
        if let Some(reason) = message.strip_prefix("AUTH_FAILED") {
            let reason: String = reason.trim_start_matches(',').chars().filter(|x| !x.is_control()).take(120).collect();
            // These are for programs.
            let reason = if reason.starts_with("SESSION") || reason.starts_with("TEMP") || reason.starts_with("CRV1") {
                String::new()
            } else {
                reason
            };
            return Err(Failure::Login(reason));
        }
        if message.starts_with("RESTART") || message.starts_with("HALT") {
            return Err(Failure::Lost);
        }
        let Some(options) = message.strip_prefix("PUSH_REPLY") else {
            return Ok(());
        };
        if self.cipher.is_some() {
            return Ok(());
        }
        self.answer += options;
        // Then there's more to come.
        if options.ends_with("push-continuation 2") {
            return Ok(());
        }
        let options = std::mem::take(&mut self.answer);
        self.use_answer(&options)
    }

    fn use_answer(&mut self, options: &str) -> Result<()> {
        let mut network = Network { addresses: Vec::new(), dns: Vec::new() };
        let mut cipher = self.config.cipher;
        for option in options.split(',') {
            let words: Vec<String> = option.split_whitespace().map(str::to_string).collect();
            let get = |at: usize| words.get(at).map(String::as_str).unwrap_or_default();
            match get(0) {
                "ifconfig" | "ifconfig-ipv6" => {
                    network.addresses.extend(get(1).split('/').next().and_then(|x| x.parse::<IpAddr>().ok()));
                }
                "dhcp-option" if matches!(get(1), "DNS" | "DNS6") => network.dns.extend(get(2).parse::<IpAddr>().ok()),
                "peer-id" => self.peer = get(1).parse().ok().filter(|x| *x < 1 << 24),
                "cipher" => cipher = Cipher::find(get(1)),
                "compress" | "comp-lzo" => self.framing = Framing::find(&words).unwrap_or(self.framing),
                // Instead of the password from now on.
                "auth-token" if self.login.is_some() => {
                    self.login.iter_mut().for_each(|x| x.password = get(1).to_string());
                }
                "key-derivation" | "fragment" => {
                    return Err(Failure::Impossible("This server uses a kind of OpenVPN that Mango IPTV Player can't use".into()));
                }
                _ => {}
            }
        }
        if network.addresses.is_empty() {
            return Err(Failure::Impossible("The VPN server didn't give an address. Try another file".into()));
        }
        let Some(cipher) = cipher else {
            return Err(Failure::Impossible(
                "This server uses an old kind of encryption that Mango IPTV Player can't use. Try the WireGuard file".into(),
            ));
        };
        self.cipher = Some(cipher);
        self.network = Some(network);
        for channel in &mut self.channels {
            channel.keys = channel.material.as_ref().map(|x| DataKeys::new(cipher, x, false));
        }
        Ok(())
    }

    /// Sends what's waiting, and again what wasn't answered.
    fn send(&mut self) {
        for at in 0..self.channels.len() {
            let now = Instant::now();
            // Until the server has said who it is, there's only the first one.
            while (self.other.is_some() || self.channels[at].next == 0)
                && self.channels[at].unanswered.len() < MAX_UNANSWERED
            {
                let channel = &mut self.channels[at];
                if self.other.is_some() && channel.next == 1 && !channel.introduced && channel.queue.is_empty() {
                    // The start of the encryption.
                    channel.collect();
                }
                let Some((kind, part)) = channel.queue.pop_front() else {
                    break;
                };
                let number = channel.next;
                channel.next += 1;
                channel.unanswered.push(Unanswered { number, kind, part, sent: now, times: 0 });
                let last = channel.unanswered.len() - 1;
                self.pack(at, Some(last));
            }
            for i in 0..self.channels[at].unanswered.len() {
                let waiting = &mut self.channels[at].unanswered[i];
                let wait = SEND_AGAIN * (1 << waiting.times.min(2));
                if !self.reliable && now.duration_since(waiting.sent) > wait {
                    waiting.sent = now;
                    waiting.times += 1;
                    self.pack(at, Some(i));
                }
            }
            while self.other.is_some() && !self.channels[at].acks.is_empty() {
                self.pack(at, None);
            }
        }
    }

    /// Makes a packet, of something that's waiting or only to say what arrived.
    fn pack(&mut self, at: usize, waiting: Option<usize>) {
        let channel = &mut self.channels[at];
        let acks: Vec<u32> = match self.other {
            Some(_) => channel.acks.drain(..channel.acks.len().min(MAX_ACKS)).collect(),
            None => Vec::new(),
        };
        let waiting = waiting.map(|x| &channel.unanswered[x]);
        let mut body = vec![acks.len() as u8];
        body.extend(acks.iter().flat_map(|x| x.to_be_bytes()));
        if !acks.is_empty() {
            body.extend(self.other.iter().flatten());
        }
        if let Some(waiting) = waiting {
            body.extend(waiting.number.to_be_bytes());
            body.extend(&waiting.part);
        }
        let mut head = [0; HEAD];
        head[0] = waiting.map_or(ACK, |x| x.kind) << 3 | channel.id;
        head[1..].copy_from_slice(&self.own);
        self.stamp += 1;
        let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |x| x.as_secs() as u32);
        self.out.push(self.config.wrap.wrap(head, &body, self.stamp, time));
    }
}

/// What arrived at the other side, the number of this one, and what it says.
pub fn split_control(body: &[u8], kind: u8) -> Option<(Vec<u32>, Option<u32>, &[u8])> {
    let (count, rest) = body.split_first()?;
    let (acks, rest) = rest.split_at_checked(*count as usize * 4)?;
    let acks: Vec<u32> = acks.chunks_exact(4).map(|x| u32::from_be_bytes([x[0], x[1], x[2], x[3]])).collect();
    let rest = if acks.is_empty() { rest } else { rest.get(8..)? };
    if kind == ACK {
        return Some((acks, None, rest));
    }
    let (number, part) = rest.split_first_chunk::<4>()?;
    Some((acks, Some(u32::from_be_bytes(*number)), part))
}

/// Whether this is a whole packet, with nothing around it.
fn is_bare(data: &[u8]) -> bool {
    let get = |at: usize| data.get(at).map_or(0, |x| *x as usize) << 8 | data.get(at + 1).map_or(0, |x| *x as usize);
    match data.first().map(|x| x >> 4) {
        Some(4) => get(2) == data.len(),
        Some(6) => get(4) + 40 == data.len(),
        _ => data == PING,
    }
}

/// Our part of the keys, the login, and what this app can do.
fn introduce(channel: &Channel, login: Option<&Login>, tcp: bool, framing: Framing) -> Vec<u8> {
    let mut data = vec![0, 0, 0, 0, 2];
    data.extend(channel.secret);
    data.extend(channel.randoms.first);
    data.extend(channel.randoms.second);
    let kind = if tcp { "TCPv4_CLIENT" } else { "UDPv4" };
    let mut add = |text: &str| {
        // Ends with a zero, which counts too.
        data.extend((text.len() as u16 + 1).to_be_bytes());
        data.extend(text.as_bytes());
        data.push(0);
    };
    // What OpenVPN calls every kind of framing here. Without it, servers leave it out.
    let framing = if matches!(framing, Framing::None) { "" } else { ",comp-lzo" };
    add(&format!("V4,dev-type tun,tun-mtu 1500,proto {kind}{framing},key-method 2,tls-client"));
    add(login.map_or("", |x| &x.username));
    add(login.map_or("", |x| &x.password));
    // The version of OpenVPN that works like this. Nothing about the PC.
    add(&format!(
        "IV_VER=2.6.12\nIV_PLAT=win\nIV_TCPNL=1\nIV_NCP=2\nIV_CIPHERS={}\nIV_PROTO=2\nIV_LZO_STUB=1\nIV_COMP_STUB=1\nIV_COMP_STUBv2=1\n",
        Cipher::NAMES
    ));
    data
}

fn read_introduction(data: &[u8]) -> Option<Randoms> {
    let (head, rest) = data.split_first_chunk::<5>()?;
    let (first, rest) = rest.split_first_chunk::<32>()?;
    let (second, _) = rest.split_first_chunk::<32>()?;
    (head[4] & 0xf == 2).then_some(Randoms { first: *first, second: *second })
}
