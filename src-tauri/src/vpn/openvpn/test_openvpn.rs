//! A pretend OpenVPN server on this PC, to check that everything works.

use std::{
    collections::BTreeMap,
    io::{Read, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

use rustls::{
    RootCertStore, ServerConfig, ServerConnection,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
    server::WebPkiClientVerifier,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, UdpSocket},
    time::timeout,
};

use super::{
    super::tunnel::{
        Settings, Tunnel,
        pretend_server::{RUN_FOR, RealInternet},
        test_tunnel::{Behind, Internet, PAGE, get_page},
    },
    Login,
    crypto::{Cipher, DataKeys, Digest, Framing, HEAD, Randoms, StaticKey, Wrap, fill_random, make_keys},
    parse,
    session::{ACK, CONTROL, DATA_V1, DATA_V2, PING, RESET_CLIENT, RESET_SERVER, SOFT_RESET, split_control},
};

// Made for these tests only. Nothing real is protected with these.
pub const CA: &str = "-----BEGIN CERTIFICATE-----
MIIBfDCCASGgAwIBAgIUESh+shTCDbaiZoNsDTio2/4BYZIwCgYIKoZIzj0EAwIw
EjEQMA4GA1UEAwwHVGVzdCBDQTAgFw0yNjEyMjgxNDEyMzJaGA8yMTI2MTIwNDE0
MTIzMlowEjEQMA4GA1UEAwwHVGVzdCBDQTBZMBMGByqGSM49AgEGCCqGSM49AwEH
A0IABOSRTS2LGy32Jb7v5X57IFJV1bU55TtnIjxv90YGifVUAZJVesxGs3Rc1Dyj
HMsnMm/ZUhw3GVhphumwQ/FMDkyjUzBRMB0GA1UdDgQWBBS1+voFHgmcmlPI38kz
LGli6DiRGzAfBgNVHSMEGDAWgBS1+voFHgmcmlPI38kzLGli6DiRGzAPBgNVHRMB
Af8EBTADAQH/MAoGCCqGSM49BAMCA0kAMEYCIQCJpZpEyfYklRlYJPosSvxGMSda
kobf0/Zp5mrVyccj4wIhAKv4KlYYbCwZEjBrdmipUg4W/UrmFNPcA3Iyjx2ZQogg
-----END CERTIFICATE-----";
pub const SERVER: &str = "-----BEGIN CERTIFICATE-----
MIIBoTCCAUagAwIBAgIUSTDJcXnaniEfRoeh9L/89Yc4T3owCgYIKoZIzj0EAwIw
EjEQMA4GA1UEAwwHVGVzdCBDQTAgFw0yNjEyMjgxNDEyMzJaGA8yMTI2MTIwNDE0
MTIzMlowKDEQMA4GA1UECgwHRXhhbXBsZTEUMBIGA1UEAwwLVGVzdCBzZXJ2ZXIw
WTATBgcqhkjOPQIBBggqhkjOPQMBBwNCAATUl1JxvXkJip9oQugFyDc4fmzbSE7U
9MHaHiKYe+R7NT7Xi+x4AKEgpcD3HTsDP0nrJbaVEAdkXvkhDxOkitwTo2IwYDAT
BgNVHSUEDDAKBggrBgEFBQcDATAJBgNVHRMEAjAAMB0GA1UdDgQWBBSnLnATY9Id
UTG3G7FDFsqljdF80jAfBgNVHSMEGDAWgBS1+voFHgmcmlPI38kzLGli6DiRGzAK
BggqhkjOPQQDAgNJADBGAiEA8ArJc2lPc8R0NylQ5+RKqPBSNPJNqSL3K4FQWi29
VpICIQCMV7R7fq4W5vqQhjpbDsedZMXyRxEOd5YFGvPU16ps6A==
-----END CERTIFICATE-----";
pub const SERVER_KEY: &str = "-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgv/dPtyDMiRGbXIbf
QsS94Rz50eliDdG+2uBEtNWqFkuhRANCAATUl1JxvXkJip9oQugFyDc4fmzbSE7U
9MHaHiKYe+R7NT7Xi+x4AKEgpcD3HTsDP0nrJbaVEAdkXvkhDxOkitwT
-----END PRIVATE KEY-----";
pub const CLIENT: &str = "-----BEGIN CERTIFICATE-----
MIIBoTCCAUagAwIBAgIUSTDJcXnaniEfRoeh9L/89Yc4T3swCgYIKoZIzj0EAwIw
EjEQMA4GA1UEAwwHVGVzdCBDQTAgFw0yNjEyMjgxNDEyMzJaGA8yMTI2MTIwNDE0
MTIzMlowKDEQMA4GA1UECgwHRXhhbXBsZTEUMBIGA1UEAwwLVGVzdCBjbGllbnQw
WTATBgcqhkjOPQIBBggqhkjOPQMBBwNCAARW02QsAkXjyRPSczt3VDVtaWqTFpCN
bEPaOpFV3DjKyBEgN1YflvcPTJPFSrYIY32KYl0AJCqoBbk5tq5bjWY+o2IwYDAT
BgNVHSUEDDAKBggrBgEFBQcDAjAJBgNVHRMEAjAAMB0GA1UdDgQWBBSO1qDtPMG3
HcK6G95vSSNZ8HtO6DAfBgNVHSMEGDAWgBS1+voFHgmcmlPI38kzLGli6DiRGzAK
BggqhkjOPQQDAgNJADBGAiEAmTM1ffPIbp48HZJLS/4b8iAUeP2Kw0JNI/JqZTN8
wrICIQCj8Nlkr3MVxZ1PJUCdhQdp8wbhm/DoB5em4BPhz7zoVw==
-----END CERTIFICATE-----";
pub const CLIENT_KEY: &str = "-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgK4ZN7wQbWuQ0rsOJ
9trYXPIDQggkxmg4jLUs2NqqgWahRANCAARW02QsAkXjyRPSczt3VDVtaWqTFpCN
bEPaOpFV3DjKyBEgN1YflvcPTJPFSrYIY32KYl0AJCqoBbk5tq5bjWY+
-----END PRIVATE KEY-----";
pub const STATIC_KEY: &str = "-----BEGIN OpenVPN Static key V1-----
aed37816ec8e8f4ec66f888c840c18d6
c3905375f264f42ad453e4e6dac4047f
c24deb89daca65dea1ea2b056e62d69a
d50da6e6ca56374c867410cd9600c65f
108084f8e32113fccf72d686d30d7f96
70f2f602493e2842b0b70be4b6517a5e
7cfc8f17b646d963c0c049b520fdcf95
8030443a53d183ed6cabebb38d2225e5
5bcab131ffd04a3f2c3995f91a892380
0852029f2e6b1d01f468e05a7fb00ed4
4aafee54b98ec9735d9fd9442c6c859d
d669f091f2848410b5be8546356ce2a2
da68783e2b5d0ad3b77d02a03ecd1fc8
0d16681c5fe8130e4a8637230b55c9f8
ed01ed7431ebc678b6e42d60f64b1be8
e7fa8d63704361aa34b94060ba6a7a25
-----END OpenVPN Static key V1-----";

const NAME: &str = "someone";
const PASSWORD: &str = "p@ss word";

/// How the pretend server behaves.
#[derive(Clone, Default)]
struct Rules {
    protection: &'static str,
    options: &'static str,
    framing: Option<Framing>,
    cipher: Option<Cipher>,
    tcp: bool,
    old_data: bool,
    /// Loses one in so many packets.
    lose: usize,
    /// New keys after so many packets.
    renew_after: usize,
    /// Doesn't answer from 2 to 17 seconds after the start.
    absent: bool,
    /// The file asks for compression.
    asks_framing: bool,
    /// A server that belongs to someone else.
    wrong: bool,
}

struct Conversation {
    id: u8,
    tls: ServerConnection,
    next: u32,
    expected: u32,
    early: BTreeMap<u32, Vec<u8>>,
    unanswered: Vec<(u32, u8, Vec<u8>)>,
    acks: Vec<u32>,
    keys: Option<DataKeys>,
}

/// An OpenVPN server as described in OpenVPN's own source, with a small internet behind it.
struct PretendServer {
    rules: Rules,
    tls: Arc<ServerConfig>,
    wrap: Wrap,
    own: [u8; 8],
    other: [u8; 8],
    stamp: u32,
    talks: Vec<Conversation>,
    out: Vec<Vec<u8>>,
    internet: Box<dyn Behind>,
    logins: Arc<Mutex<Vec<(String, String)>>>,
    goodbyes: Arc<AtomicUsize>,
    /// Still to send.
    pings: usize,
    pinged: Instant,
    packets: usize,
    renewed: Arc<AtomicUsize>,
}

impl PretendServer {
    fn talk(&self, id: u8, kind: u8) -> Conversation {
        Conversation {
            id,
            tls: ServerConnection::new(self.tls.clone()).unwrap(),
            next: 1,
            expected: 0,
            early: BTreeMap::new(),
            unanswered: vec![(0, kind, Vec::new())],
            acks: Vec::new(),
            keys: None,
        }
    }

    fn pack(&mut self, id: u8, kind: u8, number: Option<u32>, part: &[u8]) {
        let talk = self.talks.iter_mut().find(|x| x.id == id).unwrap();
        let acks: Vec<u32> = std::mem::take(&mut talk.acks);
        let mut body = vec![acks.len() as u8];
        body.extend(acks.iter().flat_map(|x| x.to_be_bytes()));
        if !acks.is_empty() {
            body.extend(self.other);
        }
        body.extend(number.iter().flat_map(|x| x.to_be_bytes()));
        body.extend(part);
        let mut head = [0; HEAD];
        head[0] = kind << 3 | id;
        head[1..].copy_from_slice(&self.own);
        self.stamp += 1;
        self.out.push(self.wrap.wrap(head, &body, self.stamp, 1));
    }

    fn send_waiting(&mut self) {
        for at in 0..self.talks.len() {
            let id = self.talks[at].id;
            for (number, kind, part) in self.talks[at].unanswered.clone() {
                self.pack(id, kind, Some(number), &part);
            }
        }
    }

    fn receive(&mut self, packet: &[u8]) {
        let (kind, id) = (packet[0] >> 3, packet[0] & 7);
        if matches!(kind, DATA_V1 | DATA_V2) {
            assert_eq!(kind == DATA_V1, self.rules.old_data);
            let (head, signed) = if kind == DATA_V2 { (4, true) } else { (1, false) };
            if kind == DATA_V2 {
                assert_eq!(packet[1..4], [0, 0, 7]);
            }
            let Some(talk) = self.talks.iter_mut().find(|x| x.id == id) else { return };
            let Some(data) = talk.keys.as_mut().and_then(|x| x.open(packet, head, signed)) else { return };
            let data = self.rules.framing.unwrap_or(Framing::None).remove(data).expect("the right framing");
            if data.starts_with(&[0x28, 0x7f, 0x34, 0x6b]) && data.len() == 17 && data[16] == 6 {
                self.goodbyes.fetch_add(1, Relaxed);
            } else {
                self.internet.deliver(&data);
            }
            return;
        }
        let Some((head, body)) = self.wrap.unwrap(packet) else {
            panic!("a packet that isn't protected in the right way");
        };
        let from: [u8; 8] = head[1..].try_into().unwrap();
        if kind == RESET_CLIENT && from != self.other {
            self.other = from;
            fill_random(&mut self.own);
            self.talks = vec![self.talk(0, RESET_SERVER)];
        }
        if from != self.other {
            return;
        }
        let (acks, number, part) = split_control(&body, kind).unwrap();
        let Some(at) = self.talks.iter().position(|x| x.id == id) else { return };
        self.talks[at].unanswered.retain(|x| !acks.contains(&x.0));
        let Some(number) = number else { return };
        let talk = &mut self.talks[at];
        talk.acks.push(number);
        if number >= talk.expected {
            talk.early.insert(number, part.to_vec());
        }
        loop {
            let talk = &mut self.talks[at];
            let Some(part) = talk.early.remove(&talk.expected) else { break };
            talk.expected += 1;
            self.read(at, &part);
        }
        let talk = &mut self.talks[at];
        let mut data = Vec::new();
        while talk.tls.wants_write() {
            talk.tls.write_tls(&mut data).unwrap();
        }
        let first = talk.unanswered.len();
        for part in data.chunks(1000) {
            talk.unanswered.push((talk.next, CONTROL, part.to_vec()));
            talk.next += 1;
        }
        // Sent right away, and later again if needed.
        for (number, kind, part) in self.talks[at].unanswered[first..].to_vec() {
            self.pack(id, kind, Some(number), &part);
        }
        if number == 0 && kind != CONTROL {
            self.pack(id, if id == 0 { RESET_SERVER } else { SOFT_RESET }, Some(0), &[]);
        } else if !self.talks[at].acks.is_empty() {
            self.pack(id, ACK, None, &[]);
        }
    }

    fn read(&mut self, at: usize, mut part: &[u8]) {
        let talk = &mut self.talks[at];
        while !part.is_empty() {
            talk.tls.read_tls(&mut part).unwrap();
            if talk.tls.process_new_packets().is_err() {
                return;
            }
        }
        let mut data = Vec::new();
        _ = talk.tls.reader().read_to_end(&mut data);
        if data == b"PUSH_REQUEST\0" {
            let peer = if self.rules.old_data { "" } else { ",peer-id 7" };
            let cipher = self.rules.cipher.map_or("", |x| match x {
                Cipher::Aes256 => ",cipher AES-256-GCM",
                Cipher::Aes128 => ",cipher AES-128-GCM",
                Cipher::ChaCha => ",cipher CHACHA20-POLY1305",
            });
            // In two parts, as some servers do.
            let answer = format!(
                "PUSH_REPLY,redirect-gateway def1,dhcp-option DNS 10.9.0.1,push-continuation 2\0\
                 PUSH_REPLY,ifconfig 10.9.0.2 255.255.255.0{peer}{cipher}{},push-continuation 1\0",
                self.rules.options
            );
            talk.tls.writer().write_all(answer.as_bytes()).unwrap();
            self.pings = 3;
        } else if !data.is_empty() && talk.keys.is_none() {
            let get = |from: usize| -> [u8; 32] { data[from..from + 32].try_into().unwrap() };
            assert_eq!(data[..5], [0, 0, 0, 0, 2]);
            let client = Randoms { first: get(53), second: get(85) };
            let mut texts = Vec::new();
            let mut rest = &data[117..];
            while let Some((length, after)) = rest.split_first_chunk::<2>() {
                let (text, after) = after.split_at(u16::from_be_bytes(*length) as usize);
                assert_eq!(text.last(), Some(&0));
                texts.push(String::from_utf8(text[..text.len() - 1].to_vec()).unwrap());
                rest = after;
            }
            assert_eq!(texts.len(), 4);
            assert!(texts[3].contains("IV_CIPHERS=AES-256-GCM"));
            assert_eq!(texts[0].contains(",comp-lzo,"), self.rules.asks_framing);
            self.logins.lock().unwrap().push((texts[1].clone(), texts[2].clone()));
            let own = Randoms::new();
            let mut answer = vec![0, 0, 0, 0, 2];
            answer.extend(own.first);
            answer.extend(own.second);
            answer.extend([0, 3, b'V', b'4', 0, 0, 0, 0, 0]);
            talk.tls.writer().write_all(&answer).unwrap();
            let secret = data[5..53].try_into().unwrap();
            let material = make_keys(&secret, (&client, self.other), (&own, self.own));
            talk.keys = Some(DataKeys::new(self.rules.cipher.unwrap_or(Cipher::Aes256), &material, true));
            if talk.id == 0 && texts[1] != NAME || ![PASSWORD, "a-token"].contains(&texts[2].as_str()) {
                talk.tls.writer().write_all(b"AUTH_FAILED,Too many devices\0").unwrap();
            }
        }
    }

    fn work(&mut self) -> (Vec<Vec<u8>>, Duration) {
        let (mut packets, wait) = self.internet.work();
        if self.pings > 0 && self.pinged.elapsed() > Duration::from_secs(1) {
            self.pings -= 1;
            self.pinged = Instant::now();
            packets.push(PING.to_vec());
        }
        for packet in packets {
            self.packets += 1;
            if self.rules.renew_after > 0 && self.packets % self.rules.renew_after == 0 {
                // New keys. The old ones still work for what's on its way.
                let id = self.talks.last().unwrap().id % 7 + 1;
                let last = self.talks.pop().unwrap();
                self.talks = vec![last, self.talk(id, SOFT_RESET)];
                self.renewed.fetch_add(1, Relaxed);
                self.pack(id, SOFT_RESET, Some(0), &[]);
            }
            let Some(talk) = self.talks.iter_mut().rev().find(|x| x.keys.is_some()) else { continue };
            let data = self.rules.framing.unwrap_or(Framing::None).add(packet);
            let id = talk.id;
            let keys = talk.keys.as_mut().unwrap();
            self.out.push(match self.rules.old_data {
                true => keys.seal(&[DATA_V1 << 3 | id], false, data).unwrap(),
                false => keys.seal(&[DATA_V2 << 3 | id, 0, 0, 7], true, data).unwrap(),
            });
        }
        (std::mem::take(&mut self.out), wait)
    }
}

struct Seen {
    logins: Arc<Mutex<Vec<(String, String)>>>,
    goodbyes: Arc<AtomicUsize>,
    renewed: Arc<AtomicUsize>,
}

async fn serve_udp(mut server: PretendServer, socket: UdpSocket) {
    let mut buffer = vec![0; 65536];
    let mut client = None;
    let mut count = 0;
    let mut resent = Instant::now();
    let opened = resent;
    loop {
        if resent.elapsed() > Duration::from_millis(300) {
            resent = Instant::now();
            server.send_waiting();
        }
        let (packets, wait) = server.work();
        for packet in packets {
            count += 1;
            if server.rules.lose == 0 || count % server.rules.lose != 0 {
                _ = socket.send_to(&packet, client.unwrap()).await;
            }
        }
        let Ok(Ok((size, from))) = timeout(wait, socket.recv_from(&mut buffer)).await else {
            continue;
        };
        if server.rules.absent && (2..17).contains(&opened.elapsed().as_secs()) {
            continue;
        }
        client = Some(from);
        count += 1;
        if server.rules.lose == 0 || count % server.rules.lose != 0 {
            server.receive(&buffer[..size]);
        }
    }
}

async fn serve_tcp(mut server: PretendServer, listener: TcpListener) {
    let (mut stream, _) = listener.accept().await.unwrap();
    let mut incoming = Vec::new();
    loop {
        let (packets, wait) = server.work();
        let data: Vec<u8> = packets.iter().flat_map(|x| [&(x.len() as u16).to_be_bytes()[..], x].concat()).collect();
        if stream.write_all(&data).await.is_err() {
            return;
        }
        match timeout(wait, stream.read_buf(&mut incoming)).await {
            Err(_) => continue,
            Ok(Ok(size)) if size > 0 => {}
            _ => return,
        }
        while incoming.len() >= 2 {
            let length = u16::from_be_bytes([incoming[0], incoming[1]]) as usize;
            if incoming.len() < 2 + length {
                break;
            }
            let packet: Vec<u8> = incoming.drain(..2 + length).skip(2).collect();
            server.receive(&packet);
        }
    }
}

async fn start(rules: Rules, password: &str) -> (Tunnel, Seen) {
    let internet = Box::new(Internet::new(rules.lose > 0));
    let (file, seen) = open_server(rules, internet).await;
    let login = Login { username: NAME.into(), password: password.into() };
    (Tunnel::start(Settings::OpenVpn(parse(&file).unwrap().into(), Some(login))).unwrap(), seen)
}

/// Returns the file for it.
async fn open_server(rules: Rules, internet: Box<dyn Behind>) -> (String, Seen) {
    let certificates = |x: &str| vec![CertificateDer::from_pem_slice(x.as_bytes()).unwrap()];
    let mut roots = RootCertStore::empty();
    roots.add(certificates(CA).remove(0)).unwrap();
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let clients = WebPkiClientVerifier::builder_with_provider(roots.into(), provider.clone()).build().unwrap();
    let (certificate, key) = if rules.wrong { (CLIENT, CLIENT_KEY) } else { (SERVER, SERVER_KEY) };
    let tls = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_client_cert_verifier(clients)
        .with_single_cert(certificates(certificate), PrivateKeyDer::from_pem_slice(key.as_bytes()).unwrap())
        .unwrap();
    let keys = StaticKey::parse(STATIC_KEY).unwrap();
    let seen = Seen { logins: Arc::default(), goodbyes: Arc::default(), renewed: Arc::default() };
    let server = PretendServer {
        wrap: match rules.protection {
            "auth" => Wrap::auth(&keys, Digest::find("SHA1").unwrap(), Some(false)),
            "crypt" => Wrap::crypt_as(&keys, true),
            _ => Wrap::None,
        },
        tls: Arc::new(tls),
        own: [0; 8],
        other: [0; 8],
        stamp: 0,
        talks: Vec::new(),
        out: Vec::new(),
        internet,
        logins: seen.logins.clone(),
        goodbyes: seen.goodbyes.clone(),
        renewed: seen.renewed.clone(),
        packets: 0,
        pings: 0,
        pinged: Instant::now(),
        rules: rules.clone(),
    };
    let port = if rules.tcp {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tauri::async_runtime::spawn(serve_tcp(server, listener));
        port
    } else {
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        _ = socket2::SockRef::from(&socket).set_recv_buffer_size(4 << 20);
        let port = socket.local_addr().unwrap().port();
        tauri::async_runtime::spawn(serve_udp(server, socket));
        port
    };
    let protection = match rules.protection {
        "auth" => format!("key-direction 1\n<tls-auth>\n{STATIC_KEY}\n</tls-auth>\n"),
        "crypt" => format!("<tls-crypt>\n{STATIC_KEY}\n</tls-crypt>\n"),
        _ => String::new(),
    };
    let compress = if rules.asks_framing { "compress\n" } else { "" };
    let file = format!(
        "client\ndev tun\nproto {}\nremote 127.0.0.1 {port}\nauth-user-pass\ncipher AES-256-GCM\nremote-cert-tls server\n\
         {compress}{protection}<ca>\n{CA}\n</ca>\n<cert>\n{CLIENT}\n</cert>\n<key>\n{CLIENT_KEY}\n</key>\n",
        if rules.tcp { "tcp" } else { "udp" }
    );
    (file, seen)
}

/// Passes everything on to the real internet, see `pretend_server`. Its login is the one above.
#[test]
#[ignore]
fn pretend_openvpn_server() {
    let folder = std::path::PathBuf::from(std::env::var("MANGOIPTV_PRETEND_VPN").unwrap());
    tauri::async_runtime::block_on(async {
        // New keys now and then, as real ones do every hour.
        let rules = Rules {
            protection: "auth",
            options: ",compress",
            framing: Some(Framing::Swap),
            renew_after: 60000,
            ..Rules::default()
        };
        let (file, _) = open_server(rules, Box::new(RealInternet::new())).await;
        std::fs::write(folder.join("pretend.ovpn"), file).unwrap();
        println!("ready");
        tokio::time::sleep(RUN_FOR).await;
    });
}

/// Downloads two pages at once, which are checked, and returns the speed.
async fn try_out(name: &str, rules: Rules) -> Seen {
    let (tunnel, seen) = start(rules, PASSWORD).await;
    let started = Instant::now();
    let connected = tunnel.wait(Duration::from_secs(15)).await;
    assert!(connected, "{name}: {:?}", tunnel.status().problem);
    let connecting = started.elapsed().as_millis();
    let started = Instant::now();
    let (a, b) = tokio::join!(get_page(&tunnel), get_page(&tunnel));
    let speed = (a + b) as f64 * 8.0 / 1e6 / started.elapsed().as_secs_f64();
    println!("{name}: connected in {connecting} ms, {speed:.0} Mbps");
    assert!(a == PAGE && b == PAGE);
    assert!(tunnel.status().connected);
    drop(tunnel);
    tokio::time::sleep(Duration::from_millis(300)).await;
    seen
}

#[test]
fn works_like_the_real_thing() {
    tauri::async_runtime::block_on(async {
        let seen = try_out(
            "signed",
            Rules { protection: "auth", options: ",compress", framing: Some(Framing::Swap), ..Rules::default() },
        )
        .await;
        assert_eq!(*seen.logins.lock().unwrap(), [(NAME.to_string(), PASSWORD.to_string())]);
        assert_eq!(seen.goodbyes.load(Relaxed), 1, "it has to say goodbye");
    });
}

/// As some providers do: the file asks for compression, but the server may leave it out.
#[test]
fn finds_out_the_framing() {
    tauri::async_runtime::block_on(async {
        let asks = Rules { protection: "auth", asks_framing: true, ..Rules::default() };
        try_out("left out", asks.clone()).await;
        try_out("does it", Rules { framing: Some(Framing::Swap), ..asks.clone() }).await;
        let second = Some(Framing::Second);
        try_out("another kind", Rules { framing: second, options: ",compress stub-v2", ..asks }).await;
    });
}

#[test]
fn works_with_other_providers() {
    tauri::async_runtime::block_on(async {
        let (chacha, small) = (Some(Cipher::ChaCha), Some(Cipher::Aes128));
        let front = Some(Framing::Front);
        try_out("encrypted", Rules { protection: "crypt", cipher: chacha, ..Rules::default() }).await;
        try_out("bare", Rules { cipher: small, options: ",comp-lzo no", framing: front, old_data: true, ..Rules::default() }).await;
        try_out("TCP", Rules { protection: "auth", tcp: true, ..Rules::default() }).await;
    });
}

#[test]
fn survives_losses_and_new_keys() {
    tauri::async_runtime::block_on(async {
        try_out("loses 1 in 200", Rules { protection: "auth", lose: 200, ..Rules::default() }).await;
        let rules = Rules { protection: "auth", options: ",auth-token a-token", renew_after: 9000, ..Rules::default() };
        let seen = try_out("new keys", rules).await;
        let logins = seen.logins.lock().unwrap();
        println!("renewed {} times", seen.renewed.load(Relaxed));
        assert!(seen.renewed.load(Relaxed) >= 3 && logins.len() >= 3);
        assert!(logins[1..].iter().all(|x| x.1 == "a-token"));
    });
}

/// Takes about 20 seconds.
#[test]
#[ignore]
fn openvpn_comes_back() {
    tauri::async_runtime::block_on(async {
        let (tunnel, seen) = start(Rules { protection: "auth", absent: true, ..Rules::default() }, PASSWORD).await;
        assert!(tunnel.wait(Duration::from_secs(5)).await);
        let started = Instant::now();
        let mut lost = None;
        while lost.is_none() || !tunnel.status().connected {
            if !tunnel.status().connected && lost.is_none() {
                lost = Some(started.elapsed());
                assert!(tunnel.status().problem.unwrap().contains("stopped answering"));
            }
            assert!(started.elapsed() < Duration::from_secs(40));
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        println!("lost after {lost:?}, back after {:?}", started.elapsed());
        assert_eq!(get_page(&tunnel).await, PAGE);
        assert_eq!(seen.logins.lock().unwrap().len(), 2);
    });
}

#[test]
fn says_what_is_wrong() {
    tauri::async_runtime::block_on(async {
        for (rules, password, expected, refused) in [
            (Rules::default(), "wrong", "Too many devices", true),
            (Rules { wrong: true, ..Rules::default() }, PASSWORD, "isn't the server", false),
            (Rules { options: ",cipher BF-CBC", ..Rules::default() }, PASSWORD, "old kind of encryption", false),
        ] {
            let (tunnel, _) = start(rules, password).await;
            let started = Instant::now();
            while tunnel.status().problem.is_none() && started.elapsed() < Duration::from_secs(10) {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            let status = tunnel.status();
            let problem = status.problem.unwrap_or_default();
            assert!(problem.contains(expected), "{problem}");
            assert_eq!(status.refused, refused);
            assert!(!status.connected);
        }
    });
}
