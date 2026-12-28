//! A VPN server on this PC that passes everything on to the real internet, to try the app without a provider:
//! MANGOIPTV_PRETEND_VPN=<folder> cargo test --lib pretend_server -- --ignored
//! It writes pretend.conf there. As long as there's a file called "silent" next to it, it doesn't answer.
//! The one for OpenVPN is pretend_openvpn_server, which writes pretend.ovpn.

use super::{test_tunnel::Behind, *};
use base64::{Engine, prelude::BASE64_STANDARD};
use boringtun::x25519::{PublicKey, StaticSecret};
use smoltcp::wire::{IpProtocol, Ipv4Packet, TcpPacket, UdpPacket};
use tokio::net::TcpStream;

pub const RUN_FOR: Duration = Duration::from_secs(30 * 60);
const REAL_DNS: &str = "1.1.1.1:53";

/// Someone wants to connect to an address on the internet.
fn accept(shared: &Arc<Shared>, packet: &[u8]) {
    let Ok(ip) = Ipv4Packet::new_checked(packet) else { return };
    let Ok(request) = TcpPacket::new_checked(ip.payload()) else { return };
    if ip.next_header() != IpProtocol::Tcp || !request.syn() || request.ack() {
        return;
    }
    let (address, port) = (ip.dst_addr(), request.dst_port());
    let buffer = |size| tcp::SocketBuffer::new(vec![0; size]);
    let mut socket = tcp::Socket::new(buffer(256 << 10), buffer(2 << 20));
    socket.set_nagle_enabled(false);
    socket.listen((IpAddress::Ipv4(address), port)).unwrap();
    let handle = lock(&shared.stack).sockets.add(socket);
    let mut inside = Connection { shared: shared.clone(), handle };
    tauri::async_runtime::spawn(async move {
        let Ok(Ok(mut outside)) = timeout(CONNECT_TIMEOUT, TcpStream::connect((address, port))).await else {
            return;
        };
        poll_fn(|cx| {
            inside.with(|socket| {
                socket.register_send_waker(cx.waker());
                if socket.may_send() { Poll::Ready(()) } else { Poll::Pending }
            })
        })
        .await;
        _ = tokio::io::copy_bidirectional_with_sizes(&mut inside, &mut outside, 65536, 1 << 20).await;
        // What was sent last still has to arrive.
        sleep(Duration::from_secs(1)).await;
    });
}

/// The real internet, behind the pretend OpenVPN server.
pub struct RealInternet(Arc<Shared>);

impl RealInternet {
    pub fn new() -> Self {
        let mut stack = Stack::new(1380);
        stack.set_network(&["10.9.0.1".parse().unwrap()], &["1.1.1.1".parse().unwrap()]).unwrap();
        stack.interface.set_any_ip(true);
        Self(Arc::new(Shared::new(stack)))
    }
}

impl Behind for RealInternet {
    fn work(&mut self) -> (Vec<Vec<u8>>, Duration) {
        let (packets, wait) = lock(&self.0.stack).work();
        // Nothing wakes this one up.
        (packets, wait.unwrap_or(TIMERS).min(Duration::from_millis(3)))
    }

    fn deliver(&mut self, packet: &[u8]) {
        match get_question(packet) {
            Some(question) => _ = tauri::async_runtime::spawn(answer(self.0.clone(), question)),
            None => {
                accept(&self.0, packet);
                lock(&self.0.stack).packets.incoming.push_back(packet.to_vec());
            }
        }
    }
}

fn get_question(packet: &[u8]) -> Option<(Ipv4Addr, Ipv4Addr, u16, Vec<u8>)> {
    let ip = Ipv4Packet::new_checked(packet).ok()?;
    let udp = (ip.next_header() == IpProtocol::Udp).then(|| UdpPacket::new_checked(ip.payload()).ok())??;
    Some((ip.src_addr(), ip.dst_addr(), udp.src_port(), udp.payload().to_vec()))
}

async fn answer(shared: Arc<Shared>, (client, server, port, question): (Ipv4Addr, Ipv4Addr, u16, Vec<u8>)) {
    let real = UdpSocket::bind("0.0.0.0:0").await.unwrap();
    let mut data = vec![0; 1400];
    _ = real.send_to(&question, REAL_DNS).await;
    let Ok(Ok(size)) = timeout(PROBE_TIMEOUT, real.recv(&mut data)).await else {
        return;
    };
    let mut reply = vec![0; 28 + size];
    let mut ip = Ipv4Packet::new_unchecked(&mut reply);
    ip.set_version(4);
    ip.set_header_len(20);
    ip.set_total_len(28 + size as u16);
    ip.set_hop_limit(64);
    ip.set_next_header(IpProtocol::Udp);
    ip.set_src_addr(server);
    ip.set_dst_addr(client);
    let mut udp = UdpPacket::new_unchecked(ip.payload_mut());
    udp.set_src_port(53);
    udp.set_dst_port(port);
    udp.set_len(8 + size as u16);
    udp.payload_mut().copy_from_slice(&data[..size]);
    udp.fill_checksum(&server.into(), &client.into());
    ip.fill_checksum();
    lock(&shared.stack).packets.outgoing.push(reply);
    shared.wake.notify_one();
}

#[test]
#[ignore]
fn pretend_server() {
    let folder = std::path::PathBuf::from(std::env::var("MANGOIPTV_PRETEND_VPN").unwrap());
    let key = |x| BASE64_STANDARD.encode(x);
    let (own, other) = (StaticSecret::from([random() as u8 | 1; 32]), StaticSecret::from([random() as u8 | 2; 32]));
    tauri::async_runtime::block_on(async {
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        _ = SockRef::from(&socket).set_recv_buffer_size(WINDOWS_BUFFER);
        let address = socket.local_addr().unwrap();
        let file = format!(
            "[Interface]\nPrivateKey = {}\nAddress = 10.9.0.2/32\nDNS = 10.9.0.1\n\n[Peer]\nPublicKey = {}\nAllowedIPs = 0.0.0.0/0\nEndpoint = {address}\n",
            key(other.to_bytes()),
            key(PublicKey::from(&own).to_bytes()),
        );
        std::fs::write(folder.join("pretend.conf"), file).unwrap();
        println!("ready");
        let config = super::super::config::parse(&format!(
            "[Interface]\nPrivateKey = {}\nAddress = 10.9.0.1/32\n[Peer]\nPublicKey = {}\nEndpoint = {address}\n",
            key(own.to_bytes()),
            key(PublicKey::from(&other).to_bytes()),
        ))
        .unwrap();
        let mut stack = Stack::for_wireguard(&config).unwrap();
        stack.interface.set_any_ip(true);
        let shared = Arc::new(Shared::new(stack));
        _ = timeout(RUN_FOR, serve(shared, config, socket, folder.join("silent"))).await;
    });
}

async fn serve(shared: Arc<Shared>, config: Config, socket: UdpSocket, silent: std::path::PathBuf) {
    let (mut buffer, mut reply) = (vec![0; MAX_PACKET], vec![0; MAX_PACKET]);
    let mut tunnel = new_tunnel(&config);
    let mut client = None;
    let mut looked = Instant::now();
    let mut is_silent = false;
    loop {
        if looked.elapsed() > TIMERS {
            looked = Instant::now();
            is_silent = silent.exists();
            // Also lets it accept new clients again.
            if let (TunnResult::WriteToNetwork(data), Some(client)) = (tunnel.update_timers(&mut reply), client) {
                _ = socket.send_to(data, client).await;
            }
        }
        let (packets, wait) = lock(&shared.stack).work();
        for packet in packets {
            if let TunnResult::WriteToNetwork(data) = tunnel.encapsulate(&packet, &mut reply) {
                if let Some(client) = client.filter(|_| !is_silent) {
                    _ = socket.send_to(data, client).await;
                }
            }
        }
        let (size, from) = tokio::select! {
            received = socket.recv_from(&mut buffer) => match received {
                Ok(received) => received,
                // One for every packet that a client which left didn't want anymore.
                Err(_) => continue,
            },
            _ = shared.wake.notified() => continue,
            _ = sleep(wait.unwrap_or(TIMERS).min(TIMERS)) => continue,
        };
        if is_silent {
            continue;
        }
        client = Some(from);
        let mut data = &buffer[..size];
        loop {
            match tunnel.decapsulate(Some(from.ip()), data, &mut reply) {
                TunnResult::WriteToNetwork(answer) => {
                    _ = socket.send_to(answer, from).await;
                    data = &[];
                }
                TunnResult::WriteToTunnelV4(packet, _) => {
                    match get_question(packet) {
                        Some(question) => _ = tauri::async_runtime::spawn(answer(shared.clone(), question)),
                        None => {
                            accept(&shared, packet);
                            lock(&shared.stack).packets.incoming.push_back(packet.to_vec());
                        }
                    }
                    break;
                }
                _ => break,
            }
        }
    }
}
