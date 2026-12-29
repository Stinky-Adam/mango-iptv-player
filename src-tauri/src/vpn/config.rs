use std::net::IpAddr;

use anyhow::{Result, anyhow, bail};
use base64::{Engine, prelude::BASE64_STANDARD};

/// Fits through nearly every connection. A little lower than usual, as too high makes streams hang.
const DEFAULT_MTU: usize = 1380;
/// For looking up names when the file doesn't say where. Only ever asked through the VPN.
const DEFAULT_DNS: [&str; 2] = ["1.1.1.1", "8.8.8.8"];
const NOT_WIREGUARD: &str = "That isn't a VPN file. Pick the one from your VPN provider, ending in .conf or .ovpn";
/// Only in altered versions of WireGuard, such as AmneziaWG.
const ALTERED: [&str; 9] = ["jc", "jmin", "jmax", "s1", "s2", "h1", "h2", "h3", "h4"];

/// What a WireGuard file says. Never log this: it contains the private key.
#[derive(Clone)]
pub struct Config {
    pub private_key: [u8; 32],
    pub addresses: Vec<IpAddr>,
    pub dns: Vec<IpAddr>,
    pub mtu: usize,
    pub public_key: [u8; 32],
    pub preshared_key: Option<[u8; 32]>,
    /// Name or address, with the port.
    pub endpoint: String,
}

/// Errors never repeat what's in the file.
pub fn parse(text: &str) -> Result<Config> {
    let text = text.trim_start_matches('\u{feff}');
    let lines = || text.lines().map(str::trim);
    let mut section = String::new();
    let mut interface = Vec::new();
    let mut peers: Vec<Vec<(String, String)>> = Vec::new();
    for line in lines() {
        let line = line.split(['#', ';']).next().unwrap_or_default().trim();
        if line.starts_with('[') {
            section = line.to_ascii_lowercase();
            if section == "[peer]" {
                peers.push(Vec::new());
            }
        } else if let Some((key, value)) = line.split_once('=') {
            let entry = (key.trim().to_ascii_lowercase(), value.trim().to_string());
            match section.as_str() {
                "[interface]" => interface.push(entry),
                "[peer]" => peers.last_mut().into_iter().for_each(|x| x.push(entry.clone())),
                _ => {}
            }
        }
    }
    if interface.is_empty() || peers.is_empty() {
        bail!(NOT_WIREGUARD);
    }
    if interface.iter().any(|(key, _)| ALTERED.contains(&key.as_str())) {
        bail!("This file is for an altered version of WireGuard, which Mango IPTV Player can't use. Ask your provider for a normal one");
    }
    // The one that all traffic goes to, if there are more.
    let peer = peers
        .iter()
        .find(|x| list(x, "allowedips").iter().any(|ip| ip.ends_with("/0")))
        .unwrap_or(&peers[0]);
    let addresses: Vec<IpAddr> = list(&interface, "address")
        .iter()
        .filter_map(|x| x.split('/').next()?.parse().ok())
        .collect();
    if addresses.is_empty() {
        bail!(incomplete("an address"));
    }
    let mut dns: Vec<IpAddr> = list(&interface, "dns").iter().filter_map(|x| x.parse().ok()).collect();
    if dns.is_empty() {
        dns = DEFAULT_DNS.iter().filter_map(|x| x.parse().ok()).collect();
    }
    let endpoint = find(peer, "endpoint").ok_or_else(|| incomplete("the server"))?;
    if endpoint.rsplit_once(':').is_none_or(|(host, port)| host.is_empty() || port.parse::<u16>().is_err()) {
        bail!(incomplete("the server"));
    }
    Ok(Config {
        private_key: get_key(&interface, "privatekey")?.ok_or_else(|| incomplete("your key"))?,
        addresses,
        dns,
        mtu: find(&interface, "mtu")
            .and_then(|x| x.parse().ok())
            .filter(|x| (1280..=1500).contains(x))
            .unwrap_or(DEFAULT_MTU),
        public_key: get_key(peer, "publickey")?.ok_or_else(|| incomplete("the server's key"))?,
        preshared_key: get_key(peer, "presharedkey")?,
        endpoint: endpoint.to_string(),
    })
}

fn incomplete(what: &str) -> anyhow::Error {
    anyhow!("This WireGuard file is incomplete: {what} is missing. Try downloading it again")
}

fn find<'a>(entries: &'a [(String, String)], key: &str) -> Option<&'a str> {
    entries.iter().find(|(name, value)| name == key && !value.is_empty()).map(|(_, value)| value.as_str())
}

/// Values can be on one line or on several.
fn list(entries: &[(String, String)], key: &str) -> Vec<String> {
    entries
        .iter()
        .filter(|(name, _)| name == key)
        .flat_map(|(_, value)| value.split(','))
        .map(|x| x.trim().to_string())
        .collect()
}

fn get_key(entries: &[(String, String)], key: &str) -> Result<Option<[u8; 32]>> {
    let Some(value) = find(entries, key) else {
        return Ok(None);
    };
    let bytes = BASE64_STANDARD.decode(value).ok().and_then(|x| x.try_into().ok());
    bytes.map(Some).ok_or_else(|| anyhow!("A key in this WireGuard file is damaged. Try downloading it again"))
}

#[cfg(test)]
mod test_config {
    use super::*;

    const KEY: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAE=";

    fn file(interface: &str, peer: &str) -> String {
        format!("[Interface]\r\nPrivateKey = {KEY}\r\n{interface}\r\n\r\n[Peer]\r\nPublicKey={KEY}\r\n{peer}\r\n")
    }

    #[test]
    fn test_parse() {
        let text = file(
            "Address = 10.2.0.2/32, fd00::2/128\r\nDNS = 10.2.0.1, example.test # comment",
            "AllowedIPs = 0.0.0.0/0, ::/0\r\nEndpoint = vpn.example.test:51820",
        );
        let config = parse(&text).unwrap();
        assert_eq!(config.addresses.len(), 2);
        assert_eq!(config.dns, ["10.2.0.1".parse::<IpAddr>().unwrap()]);
        assert_eq!(config.endpoint, "vpn.example.test:51820");
        assert_eq!(config.mtu, DEFAULT_MTU);
        assert_eq!(config.private_key[31], 1);
        assert!(config.preshared_key.is_none());
    }

    #[test]
    fn test_problems() {
        let server = "Endpoint = 1.2.3.4:51820";
        for (text, expected) in [
            ("hello".to_string(), "isn't a VPN"),
            (file("Address = 10.0.0.2\nJc = 4", server), "altered"),
            (file("", server), "an address"),
            (file("Address = 10.0.0.2/32", ""), "the server"),
            (file("Address = 10.0.0.2/32", "Endpoint = 1.2.3.4"), "the server"),
            (file("Address = 10.0.0.2/32", server).replace(KEY, "secret"), "damaged"),
        ] {
            let error = parse(&text).err().unwrap().to_string();
            assert!(error.contains(expected), "{error}");
            assert!(!error.contains("secret"));
        }
    }
}
