//! What OpenVPN does to its packets. Two layers: one for the conversation with the server, one for the data.

use aws_lc_rs::{
    aead::{self, Aad, LessSafeKey, Nonce, UnboundKey},
    cipher::{AES_256, EncryptingKey, EncryptionContext, UnboundCipherKey},
    hmac,
    iv::FixedLength,
};

const TAG: usize = 16;
const CRYPT_TAG: usize = 32;
/// The kind of packet with the session.
pub const HEAD: usize = 9;
/// A number that goes up, and the time.
const STAMP: usize = 8;
/// How late a packet can be, in packets.
const WINDOW: usize = 2048;

pub fn fill_random(data: &mut [u8]) {
    aws_lc_rs::rand::fill(data).expect("no random numbers");
}

// The conversation

/// Keys that everyone with the same file has.
pub struct StaticKey([u8; 256]);

impl StaticKey {
    pub fn parse(text: &str) -> Option<Self> {
        let hex: Vec<u8> = text
            .lines()
            .map(str::trim)
            .skip_while(|x| !x.starts_with("-----BEGIN"))
            .skip(1)
            .take_while(|x| !x.starts_with("-----END"))
            .flat_map(str::bytes)
            .collect();
        let digits = hex.iter().map(|x| (*x as char).to_digit(16).map(|x| x as u8)).collect::<Option<Vec<_>>>()?;
        let bytes: Vec<u8> = digits.chunks_exact(2).map(|x| x[0] << 4 | x[1]).collect();
        bytes.try_into().ok().map(Self)
    }

    /// There are two sets, one for each direction.
    fn cipher(&self, set: usize) -> &[u8] {
        &self.0[set * 128..set * 128 + 64]
    }

    fn hmac(&self, set: usize) -> &[u8] {
        &self.0[set * 128 + 64..set * 128 + 128]
    }
}

#[derive(Clone, Copy)]
pub struct Digest(hmac::Algorithm);

impl Digest {
    pub fn find(name: &str) -> Option<Self> {
        let name = name.to_ascii_uppercase().replace('-', "");
        Some(Self(match name.trim_start_matches("RSA") {
            "SHA1" | "SHA" => hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY,
            "SHA256" => hmac::HMAC_SHA256,
            "SHA384" => hmac::HMAC_SHA384,
            "SHA512" => hmac::HMAC_SHA512,
            _ => return None,
        }))
    }
}

/// How packets of the conversation are protected, on top of their own encryption.
pub enum Wrap {
    None,
    /// "tls-auth": signed.
    Auth { send: hmac::Key, receive: hmac::Key, length: usize },
    /// "tls-crypt": signed and encrypted.
    Crypt { send: (EncryptingKey, hmac::Key), receive: (EncryptingKey, hmac::Key) },
}

impl Wrap {
    /// `direction` is true for the second set of keys, which is usual for clients. Without one, both sides use the first.
    pub fn auth(key: &StaticKey, digest: Digest, direction: Option<bool>) -> Self {
        let (send, receive) = match direction {
            Some(true) => (1, 0),
            Some(false) => (0, 1),
            None => (0, 0),
        };
        let length = digest.0.digest_algorithm().output_len();
        let get = |set| hmac::Key::new(digest.0, &key.hmac(set)[..length]);
        Self::Auth { send: get(send), receive: get(receive), length }
    }

    pub fn crypt(key: &StaticKey) -> Self {
        Self::crypt_as(key, false)
    }

    pub fn crypt_as(key: &StaticKey, server: bool) -> Self {
        let get = |set| {
            let cipher = UnboundCipherKey::new(&AES_256, &key.cipher(set)[..32]).and_then(EncryptingKey::ctr);
            (cipher.expect("32 bytes"), hmac::Key::new(hmac::HMAC_SHA256, &key.hmac(set)[..32]))
        };
        let (send, receive) = if server { (0, 1) } else { (1, 0) };
        Self::Crypt { send: get(send), receive: get(receive) }
    }

    pub fn wrap(&self, head: [u8; HEAD], body: &[u8], number: u32, time: u32) -> Vec<u8> {
        let stamp = [number.to_be_bytes(), time.to_be_bytes()].concat();
        match self {
            Self::None => [&head[..], body].concat(),
            Self::Auth { send, .. } => {
                let tag = sign(send, &[&stamp, &head, body]);
                [&head[..], tag.as_ref(), &stamp, body].concat()
            }
            Self::Crypt { send: (cipher, key), .. } => {
                let tag = sign(key, &[&head, &stamp, body]);
                let mut body = body.to_vec();
                crypt(cipher, tag.as_ref(), &mut body);
                [&head[..], &stamp, tag.as_ref(), &body].concat()
            }
        }
    }

    /// Nothing if it wasn't sent by someone with the same keys.
    pub fn unwrap(&self, packet: &[u8]) -> Option<([u8; HEAD], Vec<u8>)> {
        let (head, rest) = packet.split_first_chunk::<HEAD>()?;
        match self {
            Self::None => Some((*head, rest.to_vec())),
            Self::Auth { receive, length, .. } => {
                let (tag, rest) = rest.split_at_checked(*length)?;
                let (stamp, body) = rest.split_at_checked(STAMP)?;
                hmac::verify(receive, &[stamp, head, body].concat(), tag).ok()?;
                Some((*head, body.to_vec()))
            }
            Self::Crypt { receive: (cipher, key), .. } => {
                let (stamp, rest) = rest.split_at_checked(STAMP)?;
                let (tag, body) = rest.split_at_checked(CRYPT_TAG)?;
                let mut body = body.to_vec();
                crypt(cipher, tag, &mut body);
                hmac::verify(key, &[head, stamp, &body].concat(), tag).ok()?;
                Some((*head, body))
            }
        }
    }
}

fn sign(key: &hmac::Key, parts: &[&[u8]]) -> hmac::Tag {
    let mut context = hmac::Context::with_key(key);
    parts.iter().for_each(|x| context.update(x));
    context.sign()
}

/// The same in both directions.
fn crypt(cipher: &EncryptingKey, tag: &[u8], data: &mut [u8]) {
    let start: [u8; 16] = tag[..16].try_into().expect("16 bytes");
    if !data.is_empty() {
        cipher.less_safe_encrypt(data, EncryptionContext::Iv128(FixedLength::from(start))).expect("the right key");
    }
}

// The data

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cipher {
    Aes256,
    Aes128,
    ChaCha,
}

impl Cipher {
    pub const NAMES: &'static str = "AES-256-GCM:AES-128-GCM:CHACHA20-POLY1305";

    pub fn find(name: &str) -> Option<Self> {
        match name.to_ascii_uppercase().as_str() {
            "AES-256-GCM" => Some(Self::Aes256),
            "AES-128-GCM" => Some(Self::Aes128),
            "CHACHA20-POLY1305" => Some(Self::ChaCha),
            _ => None,
        }
    }

    fn algorithm(self) -> &'static aead::Algorithm {
        match self {
            Self::Aes256 => &aead::AES_256_GCM,
            Self::Aes128 => &aead::AES_128_GCM,
            Self::ChaCha => &aead::CHACHA20_POLY1305,
        }
    }
}

struct Key {
    key: LessSafeKey,
    /// The second part of the number that's different for every packet.
    salt: [u8; 8],
}

impl Key {
    fn new(cipher: Cipher, material: &[u8]) -> Self {
        let algorithm = cipher.algorithm();
        let key = UnboundKey::new(algorithm, &material[..algorithm.key_len()]).expect("the right length");
        Self { key: LessSafeKey::new(key), salt: material[64..72].try_into().expect("8 bytes") }
    }

    fn nonce(&self, number: [u8; 4]) -> Nonce {
        let mut nonce = [0; 12];
        nonce[..4].copy_from_slice(&number);
        nonce[4..].copy_from_slice(&self.salt);
        Nonce::assume_unique_for_key(nonce)
    }
}

pub struct DataKeys {
    send: Key,
    receive: Key,
    sent: u32,
    highest: u32,
    /// The last number that was seen in each place.
    seen: Box<[u32; WINDOW]>,
}

impl DataKeys {
    /// `material` is what both sides came up with together.
    pub fn new(cipher: Cipher, material: &[u8; 256], server: bool) -> Self {
        let (first, second) = (Key::new(cipher, &material[..128]), Key::new(cipher, &material[128..]));
        let (send, receive) = if server { (second, first) } else { (first, second) };
        Self { send, receive, sent: 0, highest: 0, seen: Box::new([0; WINDOW]) }
    }

    /// `signed` is the part of the head that the other side checks. Nothing when a new connection is needed.
    pub fn seal(&mut self, head: &[u8], signed: bool, mut data: Vec<u8>) -> Option<Vec<u8>> {
        self.sent = self.sent.checked_add(1)?;
        let number = self.sent.to_be_bytes();
        let aad = [if signed { head } else { &[] }, &number].concat();
        let tag = self.send.key.seal_in_place_separate_tag(self.send.nonce(number), Aad::from(aad), &mut data).ok()?;
        Some([head, &number, tag.as_ref(), &data].concat())
    }

    /// Nothing if it's damaged, or was here before.
    pub fn open(&mut self, packet: &[u8], head: usize, signed: bool) -> Option<Vec<u8>> {
        let (start, rest) = packet.split_at_checked(head)?;
        let (number, rest) = rest.split_first_chunk::<4>()?;
        let (tag, data) = rest.split_at_checked(TAG)?;
        let aad = [if signed { start } else { &[] }, number].concat();
        let mut plain = vec![0; data.len()];
        let nonce = self.receive.nonce(*number);
        self.receive.key.open_separate_gather(nonce, Aad::from(aad), data, tag, &mut plain).ok()?;
        let number = u32::from_be_bytes(*number);
        let place = &mut self.seen[number as usize % WINDOW];
        if number == 0 || *place >= number || self.highest.saturating_sub(number) >= WINDOW as u32 {
            return None;
        }
        *place = number;
        self.highest = self.highest.max(number);
        Some(plain)
    }
}

/// What's added to the data for compression, which itself is never used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Framing {
    None,
    /// "comp-lzo": an extra byte in front.
    Front,
    /// "compress": an extra byte in front, and what was there goes to the end.
    Swap,
    /// "compress stub-v2": only when it would otherwise be unclear.
    Second,
}

impl Framing {
    const NOT_COMPRESSED: u8 = 0xfa;
    const NOT_COMPRESSED_SWAP: u8 = 0xfb;
    const SECOND: u8 = 0x50;

    /// From a line in the file, or from the server.
    pub fn find(words: &[String]) -> Option<Self> {
        let kind = words.get(1).map(String::as_str);
        match (words[0].as_str(), kind) {
            ("comp-lzo", _) | ("compress", Some("lzo")) => Some(Self::Front),
            ("compress", None | Some("stub" | "lz4")) => Some(Self::Swap),
            ("compress", Some("stub-v2" | "lz4-v2")) => Some(Self::Second),
            ("compress", _) => Some(Self::None),
            _ => None,
        }
    }

    pub fn add(self, mut data: Vec<u8>) -> Vec<u8> {
        match self {
            Self::Front => data.insert(0, Self::NOT_COMPRESSED),
            Self::Swap if !data.is_empty() => {
                data.push(data[0]);
                data[0] = Self::NOT_COMPRESSED_SWAP;
            }
            Self::Second if data.first() == Some(&Self::SECOND) => _ = data.splice(0..0, [Self::SECOND, 0]),
            _ => {}
        }
        data
    }

    /// Nothing if it's compressed after all.
    pub fn remove(self, mut data: Vec<u8>) -> Option<Vec<u8>> {
        match self {
            Self::Front => {
                (data.first() == Some(&Self::NOT_COMPRESSED)).then(|| data.remove(0))?;
            }
            Self::Swap => {
                (data.first() == Some(&Self::NOT_COMPRESSED_SWAP) && data.len() > 1).then_some(())?;
                data[0] = data.pop()?;
            }
            Self::Second if data.first() == Some(&Self::SECOND) => {
                (data.get(1) == Some(&0)).then(|| data.drain(..2))?;
            }
            _ => {}
        }
        Some(data)
    }
}

// Making keys

/// One side's part of the keys.
pub struct Randoms {
    pub first: [u8; 32],
    pub second: [u8; 32],
}

impl Randoms {
    pub fn new() -> Self {
        let mut new = Self { first: [0; 32], second: [0; 32] };
        fill_random(&mut new.first);
        fill_random(&mut new.second);
        new
    }
}

pub fn make_keys(secret: &[u8; 48], client: (&Randoms, [u8; 8]), server: (&Randoms, [u8; 8])) -> Box<[u8; 256]> {
    let seed = [&b"OpenVPN master secret"[..], &client.0.first, &server.0.first].concat();
    let mut master = [0; 48];
    expand(secret, &seed, &mut master);
    let seed = [&b"OpenVPN key expansion"[..], &client.0.second, &server.0.second, &client.1, &server.1].concat();
    let mut keys = Box::new([0; 256]);
    expand(&master, &seed, &mut *keys);
    keys
}

/// The way TLS 1.0 made keys, with MD5 and SHA-1 together. OpenVPN still does.
fn expand(secret: &[u8], seed: &[u8], out: &mut [u8]) {
    let half = secret.len().div_ceil(2);
    let sha1 = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, &secret[secret.len() - half..]);
    out.fill(0);
    stretch(|x| hmac_md5(&secret[..half], x).to_vec(), seed, out);
    stretch(|x| hmac::sign(&sha1, x).as_ref().to_vec(), seed, out);
}

fn stretch(sign: impl Fn(&[u8]) -> Vec<u8>, seed: &[u8], out: &mut [u8]) {
    let mut step = sign(seed);
    let size = step.len();
    for part in out.chunks_mut(size) {
        let bytes = sign(&[&step[..], seed].concat());
        part.iter_mut().zip(bytes).for_each(|(a, b)| *a ^= b);
        step = sign(&step);
    }
}

/// For keys up to 64 bytes.
fn hmac_md5(key: &[u8], data: &[u8]) -> [u8; 16] {
    let pad = |with: u8| {
        let mut block = [with; 64];
        block.iter_mut().zip(key).for_each(|(a, b)| *a ^= b);
        block
    };
    md5(&[&pad(0x5c)[..], &md5(&[&pad(0x36), data].concat())].concat())
}

/// The encryption library leaves this out, as it isn't safe on its own.
fn md5(data: &[u8]) -> [u8; 16] {
    const TURNS: [[u32; 4]; 4] = [[7, 12, 17, 22], [5, 9, 14, 20], [4, 11, 16, 23], [6, 10, 15, 21]];
    let mut state: [u32; 4] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476];
    let mut data = data.to_vec();
    let bits = data.len() as u64 * 8;
    data.push(0x80);
    while data.len() % 64 != 56 {
        data.push(0);
    }
    data.extend(bits.to_le_bytes());
    for block in data.chunks_exact(64) {
        let words: Vec<u32> = block.chunks_exact(4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]])).collect();
        let [mut a, mut b, mut c, mut d] = state;
        for i in 0..64 {
            let (mix, word) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let constant = (((i + 1) as f64).sin().abs() * 4294967296.0) as u32;
            let sum = a.wrapping_add(mix).wrapping_add(constant).wrapping_add(words[word]);
            (a, d, c) = (d, c, b);
            b = b.wrapping_add(sum.rotate_left(TURNS[i / 16][i % 4]));
        }
        for (x, y) in state.iter_mut().zip([a, b, c, d]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut result = [0; 16];
    result.chunks_exact_mut(4).zip(state).for_each(|(a, b)| a.copy_from_slice(&b.to_le_bytes()));
    result
}

#[cfg(test)]
mod test_crypto {
    use super::*;

    fn hex(data: &[u8]) -> String {
        data.iter().map(|x| format!("{x:02x}")).collect()
    }

    /// From the MD5 standard, and lengths around the size of a block.
    #[test]
    fn md5_is_right() {
        assert_eq!(hex(&md5(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(hex(&md5(b"message digest")), "f96b697d7cb7938d525a2f31aaf161d0");
        assert_eq!(hex(&md5("1234567890".repeat(8).as_bytes())), "57edf4a22be3c955ac49da2e2107b67a");
        for (length, expected) in [
            (55, "ef1772b6dff9a122358552954ad0df65"),
            (56, "3b0c8ac703f828b04c6c197006d17218"),
            (64, "014842d480b571495a4a0363793f7367"),
        ] {
            assert_eq!(hex(&md5(&vec![b'a'; length])), expected, "{length}");
        }
    }

    /// The same example as in OpenVPN's own tests.
    #[test]
    fn makes_the_same_keys_as_openvpn() {
        let secret = b"Lorem ipsum dolor sit amet, consectetur adipisici elit, sed eiusmod tempor incidunt \
            ut labore et dolore magna aliqua.";
        let mut out = [0; 32];
        expand(secret, b"Quis aute iure reprehenderit in voluptate velit esse cillum dolore", &mut out);
        assert_eq!(hex(&out), "d98c8518c85e946927916acfc2d592fbb1567e4b4b1459e6a904ac2ddab72d67");
    }

    #[test]
    fn data_comes_back_once() {
        let material: Vec<u8> = (0..=255).collect();
        let material = &material.try_into().unwrap();
        for cipher in [Cipher::Aes256, Cipher::Aes128, Cipher::ChaCha] {
            let (mut client, mut server) = (DataKeys::new(cipher, material, false), DataKeys::new(cipher, material, true));
            for (head, signed) in [(&[0x48, 0, 0, 7][..], true), (&[0x30][..], false)] {
                let packets: Vec<_> = (0..5).map(|x| client.seal(head, signed, vec![x; 50]).unwrap()).collect();
                for i in [0, 3, 1, 4, 2] {
                    assert_eq!(server.open(&packets[i], head.len(), signed), Some(vec![i as u8; 50]));
                    assert_eq!(server.open(&packets[i], head.len(), signed), None);
                }
                let mut damaged = client.seal(head, signed, vec![1; 50]).unwrap();
                *damaged.last_mut().unwrap() ^= 1;
                assert_eq!(server.open(&damaged, head.len(), signed), None);
            }
        }
    }

    #[test]
    fn framing_comes_back() {
        let data = vec![0x50, 1, 2, 3];
        for framing in [Framing::None, Framing::Front, Framing::Swap, Framing::Second] {
            assert_eq!(framing.remove(framing.add(data.clone())), Some(data.clone()), "{framing:?}");
        }
        assert_eq!(Framing::Swap.add(data.clone()), [0xfb, 1, 2, 3, 0x50]);
        assert_eq!(Framing::Swap.remove(vec![0x69, 1, 2]), None);
    }
}
