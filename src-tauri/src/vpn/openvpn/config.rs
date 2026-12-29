use std::sync::Arc;

use anyhow::{Result, anyhow, bail};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};

use super::crypto::{Cipher, Digest, Framing, StaticKey, Wrap};

const DEFAULT_PORT: u16 = 1194;
const DAMAGED: &str = "This OpenVPN file is damaged. Try downloading it again";
/// Those with a value of their own between tags.
const BLOCKS: [&str; 7] = ["ca", "cert", "key", "tls-auth", "tls-crypt", "extra-certs", "connection"];

#[derive(Clone)]
pub struct Server {
    pub host: String,
    pub port: u16,
    pub tcp: bool,
}

/// What the name in the server's certificate has to be.
#[derive(Clone, Debug, PartialEq)]
pub enum ServerName {
    Exactly(String),
    StartsWith(String),
}

/// What an OpenVPN file says. Never log this: it can contain a private key.
pub struct Config {
    pub servers: Vec<Server>,
    pub ca: Vec<CertificateDer<'static>>,
    pub certificate: Vec<CertificateDer<'static>>,
    pub key: Option<Arc<PrivateKeyDer<'static>>>,
    pub wrap: Wrap,
    /// It wants a username and password.
    pub needs_login: bool,
    pub cipher: Option<Cipher>,
    pub framing: Framing,
    pub server_name: Option<ServerName>,
    /// The certificate has to say that it's for a server.
    pub server_only: bool,
}

pub fn is_openvpn(text: &str) -> bool {
    text.lines().map(str::trim).any(|x| x == "client" || x == "tls-client" || x == "<ca>" || x.starts_with("remote "))
}

/// Errors never repeat what's in the file.
pub fn parse(text: &str) -> Result<Config> {
    let (lines, blocks) = split(text)?;
    let find = |key: &str| lines.iter().find(|x| x[0] == key);
    let get = |key: &str, at: usize| find(key).and_then(|x| x.get(at)).map(String::as_str);
    let block = |key: &str| blocks.iter().find(|x| x.0 == key).map(|x| x.1.as_str());

    for (key, problem) in [
        ("secret", "This file is for a kind of OpenVPN that Mango IPTV Player can't use"),
        ("tls-crypt-v2", "This file uses a newer kind of OpenVPN key that Mango IPTV Player can't use yet. Try the WireGuard file"),
        ("static-challenge", "This VPN asks for a code every time, which Mango IPTV Player can't do. Try the WireGuard file"),
        ("fragment", "This file uses an old OpenVPN setting that Mango IPTV Player can't use. Try another file"),
        ("pkcs12", "This OpenVPN file needs other files next to it. Ask your provider for one with everything in it"),
    ] {
        if find(key).is_some() || text.contains(&format!("<{key}>")) {
            bail!(problem);
        }
    }
    if get("dev", 1).is_some_and(|x| x.starts_with("tap")) || get("dev-type", 1) == Some("tap") {
        bail!("This file is for a kind of OpenVPN that Mango IPTV Player can't use. Ask your provider for a \"tun\" one");
    }
    // Their own files would have to be there too.
    if ["ca", "cert", "key", "tls-auth", "tls-crypt"].iter().any(|x| find(x).is_some() && block(x).is_none()) {
        bail!("This OpenVPN file needs other files next to it. Ask your provider for one with everything in it");
    }

    let tcp = get("proto", 1).is_some_and(|x| x.starts_with("tcp"));
    let port = match get("port", 1).or_else(|| get("rport", 1)) {
        Some(port) => port.parse().map_err(|_| anyhow!(DAMAGED))?,
        None => DEFAULT_PORT,
    };
    let mut servers = Vec::new();
    for line in lines.iter().filter(|x| x[0] == "remote") {
        servers.push(Server {
            host: line.get(1).ok_or_else(|| anyhow!(DAMAGED))?.clone(),
            port: line.get(2).map_or(Ok(port), |x| x.parse()).map_err(|_| anyhow!(DAMAGED))?,
            tcp: line.get(3).map_or(tcp, |x| x.starts_with("tcp")),
        });
    }
    if servers.is_empty() {
        bail!("This OpenVPN file is incomplete: the server is missing. Try downloading it again");
    }
    if find("remote-random").is_some() {
        let start = super::super::tunnel::random() as usize % servers.len();
        servers.rotate_left(start);
    }

    let certificates = |key: &str| -> Result<Vec<CertificateDer<'static>>> {
        CertificateDer::pem_slice_iter(block(key).unwrap_or_default().as_bytes())
            .collect::<Result<_, _>>()
            .map_err(|_| anyhow!(DAMAGED))
    };
    let ca = certificates("ca")?;
    if ca.is_empty() {
        bail!("This OpenVPN file is incomplete: the server's certificate is missing. Try downloading it again");
    }
    let key = match block("key") {
        Some(key) if key.contains("ENCRYPTED") => {
            bail!("The key in this OpenVPN file has a password of its own, which Mango IPTV Player can't use. Try another file")
        }
        Some(key) => Some(Arc::new(PrivateKeyDer::from_pem_slice(key.as_bytes()).map_err(|_| anyhow!(DAMAGED))?)),
        None => None,
    };
    let mut certificate = certificates("cert")?;
    certificate.extend(certificates("extra-certs")?);
    if key.is_some() == certificate.is_empty() {
        bail!(DAMAGED);
    }

    let wrap = if let Some(text) = block("tls-crypt") {
        Wrap::crypt(&StaticKey::parse(text).ok_or_else(|| anyhow!(DAMAGED))?)
    } else if let Some(text) = block("tls-auth") {
        let digest = Digest::find(get("auth", 1).unwrap_or("SHA1"))
            .ok_or_else(|| anyhow!("This file uses a kind of protection that Mango IPTV Player can't use. Try another file"))?;
        let direction = match get("key-direction", 1).or_else(|| get("tls-auth", 2)) {
            Some("0") => Some(false),
            Some("1") => Some(true),
            _ => None,
        };
        Wrap::auth(&StaticKey::parse(text).ok_or_else(|| anyhow!(DAMAGED))?, digest, direction)
    } else {
        Wrap::None
    };

    let server_name = match get("verify-x509-name", 1) {
        None => None,
        Some(name) => Some(match get("verify-x509-name", 2) {
            Some("name") => ServerName::Exactly(name.to_string()),
            Some("name-prefix") => ServerName::StartsWith(name.to_string()),
            // The whole subject. Its last part is the name.
            _ => ServerName::Exactly(
                name.rsplit_once("CN=").map(|x| x.1.split(',').next().unwrap_or_default().trim().to_string())
                    .ok_or_else(|| anyhow!("This file checks the server in a way that Mango IPTV Player can't. Try another file"))?,
            ),
        }),
    };
    Ok(Config {
        servers,
        ca,
        certificate,
        key,
        wrap,
        needs_login: find("auth-user-pass").is_some(),
        cipher: get("cipher", 1).and_then(Cipher::find),
        framing: lines.iter().filter_map(|x| Framing::find(x)).next_back().unwrap_or(Framing::None),
        server_name,
        server_only: get("remote-cert-tls", 1) == Some("server") || get("ns-cert-type", 1) == Some("server"),
    })
}

type Parts = (Vec<Vec<String>>, Vec<(String, String)>);

/// The settings, one per line, and the longer ones between tags.
fn split(text: &str) -> Result<Parts> {
    let (mut lines, mut blocks) = (Vec::new(), Vec::new());
    let mut open: Option<(String, String)> = None;
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if let Some((name, value)) = &mut open {
            if line.strip_prefix("</").and_then(|x| x.strip_suffix('>')) == Some(name) {
                blocks.extend(open.take());
            } else {
                *value += line;
                value.push('\n');
            }
            continue;
        }
        if let Some(name) = line.strip_prefix('<').and_then(|x| x.strip_suffix('>')) {
            // These only group ordinary lines.
            if name.trim_start_matches('/') != "connection" {
                open = Some((name.to_string(), String::new()));
            }
            continue;
        }
        let words = get_words(line);
        if !words.is_empty() {
            lines.push(words);
        }
    }
    if open.is_some_and(|x| BLOCKS.contains(&x.0.as_str())) {
        bail!(DAMAGED);
    }
    Ok((lines, blocks))
}

/// Without comments. Words with spaces are between quotes.
fn get_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    for letter in line.chars() {
        match (quote, letter) {
            (Some(open), _) if letter == open => quote = None,
            (Some(_), _) => word.get_or_insert_default().push(letter),
            (None, '"' | '\'') => {
                quote = Some(letter);
                word.get_or_insert_default();
            }
            (None, '#' | ';') if word.is_none() => break,
            (None, _) if letter.is_whitespace() => words.extend(word.take()),
            (None, _) => word.get_or_insert_default().push(letter),
        }
    }
    words.extend(word);
    words
}

#[cfg(test)]
mod test_openvpn_config {
    use super::super::test_openvpn::{CA, CLIENT, CLIENT_KEY, STATIC_KEY};
    use super::*;

    fn file(rest: &str) -> String {
        format!("client\r\ndev tun\r\nremote vpn.example.test 1195\r\n{rest}\r\n<ca>\r\n{CA}\r\n</ca>\r\n")
    }

    #[test]
    fn reads_a_file() {
        let text = file(&format!(
            "auth-user-pass # comment\nproto tcp\ncompress\ncipher AES-256-GCM\nremote 10.1.2.3 443 udp\nkey-direction 1\n\
             remote-cert-tls server\nverify-x509-name \"My server\" name\n<cert>\n{CLIENT}\n</cert>\n<key>\n{CLIENT_KEY}\n</key>\n\
             <tls-auth>\n{STATIC_KEY}\n</tls-auth>"
        ));
        assert!(is_openvpn(&text));
        let config = parse(&text).unwrap();
        assert_eq!(config.servers.len(), 2);
        assert!(config.servers[0].tcp && config.servers[0].port == 1195);
        assert!(!config.servers[1].tcp && config.servers[1].port == 443);
        assert!(config.needs_login && config.server_only && config.key.is_some());
        assert_eq!(config.framing, Framing::Swap);
        assert_eq!(config.cipher, Some(Cipher::Aes256));
        assert_eq!(config.server_name, Some(ServerName::Exactly("My server".into())));
        assert!(matches!(config.wrap, Wrap::Auth { .. }));
        let simple = parse(&file("")).unwrap();
        assert!(!simple.needs_login && simple.framing == Framing::None && matches!(simple.wrap, Wrap::None));
    }

    #[test]
    fn explains_problems() {
        for (text, expected) in [
            (file("dev tap0").replace("dev tun\r\n", ""), "\"tun\""),
            (file("cert client.crt"), "other files"),
            (file("<tls-crypt-v2>\nsecret\n</tls-crypt-v2>"), "newer kind"),
            (file("static-challenge secret 1"), "code"),
            (file("").replace("remote ", "remot "), "the server is missing"),
            (file("").replace("BEGIN", "BEGUN"), "certificate"),
            (file("<tls-auth>\nsecret\n</tls-auth>"), "damaged"),
            (file("").replace("</ca>", ""), "damaged"),
        ] {
            let error = parse(&text).err().unwrap().to_string();
            assert!(error.contains(expected), "{error}");
            assert!(!error.contains("secret"));
        }
    }
}
