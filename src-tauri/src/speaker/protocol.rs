//! How Chromecasts are spoken to: small messages over an encrypted connection.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, aws_lc_rs};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, Error, SignatureScheme};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};
use tokio_rustls::TlsConnector;

pub const PORT: u16 = 8009;
pub const CONNECTION: &str = "urn:x-cast:com.google.cast.tp.connection";
const HEARTBEAT: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
pub const RECEIVER: &str = "urn:x-cast:com.google.cast.receiver";
pub const MEDIA: &str = "urn:x-cast:com.google.cast.media";
/// The speaker itself, instead of an app on it.
pub const PLATFORM: &str = "receiver-0";
const SENDER: &str = "sender-0";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(6);
const PING_EVERY: Duration = Duration::from_secs(5);
/// It answers every ping, so by then it's gone.
const SILENCE: Duration = Duration::from_secs(16);
const MAX_MESSAGE: usize = 1 << 20;

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub source: String,
    pub destination: String,
    pub namespace: String,
    pub payload: String,
}

/// Which field of a message is which.
const SOURCE: u64 = 2;
const DESTINATION: u64 = 3;
const NAMESPACE: u64 = 4;
const PAYLOAD: u64 = 6;

fn write_number(to: &mut Vec<u8>, mut number: u64) {
    while number > 0x7f {
        to.push(number as u8 | 0x80);
        number >>= 7;
    }
    to.push(number as u8);
}

fn read_number(from: &mut &[u8]) -> Option<u64> {
    let mut number = 0;
    for place in 0..10 {
        let (first, rest) = from.split_first()?;
        *from = rest;
        number |= u64::from(first & 0x7f) << (7 * place);
        if first & 0x80 == 0 {
            return Some(number);
        }
    }
    None
}

fn skip(from: &mut &[u8], length: usize) -> Option<()> {
    *from = from.get(length..)?;
    Some(())
}

impl Message {
    pub fn encode(&self) -> Vec<u8> {
        // Version 0 of the protocol.
        let mut message = vec![0x08, 0];
        let texts = [
            (SOURCE, &self.source),
            (DESTINATION, &self.destination),
            (NAMESPACE, &self.namespace),
            (PAYLOAD, &self.payload),
        ];
        for (field, text) in texts {
            if field == PAYLOAD {
                // The kind of payload: text.
                message.extend([0x28, 0]);
            }
            write_number(&mut message, field << 3 | 2);
            write_number(&mut message, text.len() as u64);
            message.extend(text.as_bytes());
        }
        message
    }

    /// Skips whatever it doesn't know.
    pub fn decode(mut from: &[u8]) -> Option<Self> {
        let mut message = Self {
            source: String::new(),
            destination: String::new(),
            namespace: String::new(),
            payload: String::new(),
        };
        while !from.is_empty() {
            let tag = read_number(&mut from)?;
            match tag & 7 {
                0 => {
                    read_number(&mut from)?;
                }
                1 => skip(&mut from, 8)?,
                5 => skip(&mut from, 4)?,
                2 => {
                    let length = usize::try_from(read_number(&mut from)?).ok()?;
                    let value = from.get(..length)?;
                    skip(&mut from, length)?;
                    let text = match tag >> 3 {
                        SOURCE => &mut message.source,
                        DESTINATION => &mut message.destination,
                        NAMESPACE => &mut message.namespace,
                        PAYLOAD => &mut message.payload,
                        _ => continue,
                    };
                    *text = String::from_utf8(value.to_vec()).ok()?;
                }
                _ => return None,
            }
        }
        Some(message)
    }

    pub fn json(&self) -> Value {
        serde_json::from_str(&self.payload).unwrap_or_default()
    }
}

/// Speakers make their own certificates, which nobody vouches for. They only get the name of what plays
/// and an address on this PC.
#[derive(Debug)]
struct AnyCertificate(Arc<CryptoProvider>);

impl ServerCertVerifier for AnyCertificate {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

fn get_connector() -> Result<TlsConnector> {
    let provider = Arc::new(aws_lc_rs::default_provider());
    let mut config = ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AnyCertificate(provider)))
        .with_no_client_auth();
    config.enable_sni = false;
    Ok(TlsConnector::from(Arc::new(config)))
}

pub struct Connection {
    outgoing: Option<mpsc::UnboundedSender<Message>>,
    incoming: mpsc::UnboundedReceiver<Message>,
    writer: JoinHandle<()>,
    reader: JoinHandle<()>,
    /// This PC's own address, as the speaker sees it.
    pub local: IpAddr,
}

impl Connection {
    pub async fn open(address: SocketAddr) -> Result<Self> {
        let connecting = async {
            let stream = TcpStream::connect(address).await?;
            stream.set_nodelay(true)?;
            let local = stream.local_addr()?.ip();
            let name = ServerName::try_from("speaker.invalid")?;
            Ok::<_, anyhow::Error>((get_connector()?.connect(name, stream).await?, local))
        };
        let (stream, local) = timeout(CONNECT_TIMEOUT, connecting).await.context("no answer")??;
        let (mut from, mut to) = tokio::io::split(stream);
        let (outgoing, mut to_send) = mpsc::unbounded_channel::<Message>();
        let (received, incoming) = mpsc::unbounded_channel();

        let writer = tokio::spawn(async move {
            loop {
                let message = tokio::select! {
                    message = to_send.recv() => match message {
                        Some(message) => message,
                        None => break,
                    },
                    _ = sleep(PING_EVERY) => create(PLATFORM, HEARTBEAT, &json!({ "type": "PING" })),
                };
                let message = message.encode();
                let mut frame = (message.len() as u32).to_be_bytes().to_vec();
                frame.extend(message);
                if to.write_all(&frame).await.is_err() || to.flush().await.is_err() {
                    break;
                }
            }
            _ = to.shutdown().await;
        });
        // A weak one, so the writer stops when the connection is no longer used.
        let answers = outgoing.downgrade();
        let reader = tokio::spawn(async move {
            while let Ok(Ok(message)) = timeout(SILENCE, read_message(&mut from)).await {
                if message.namespace == HEARTBEAT {
                    if message.json()["type"] == "PING"
                        && let Some(answers) = answers.upgrade()
                    {
                        _ = answers.send(create(&message.source, HEARTBEAT, &json!({ "type": "PONG" })));
                    }
                } else if received.send(message).is_err() {
                    break;
                }
            }
        });
        let connection = Self { outgoing: Some(outgoing), incoming, writer, reader, local };
        connection.join(PLATFORM);
        Ok(connection)
    }

    /// Has to be done before anything else is said to an app.
    pub fn join(&self, destination: &str) {
        self.send(destination, CONNECTION, &json!({ "type": "CONNECT" }));
    }

    pub fn send(&self, destination: &str, namespace: &str, payload: &Value) {
        if let Some(outgoing) = &self.outgoing {
            // Fails when the connection was lost, which `receive` tells.
            _ = outgoing.send(create(destination, namespace, payload));
        }
    }

    /// Nothing when the connection was lost.
    pub async fn receive(&mut self) -> Option<Message> {
        self.incoming.recv().await
    }

    /// Sends what is still waiting first.
    pub async fn close(mut self) {
        self.outgoing = None;
        _ = timeout(Duration::from_secs(1), &mut self.writer).await;
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

fn create(destination: &str, namespace: &str, payload: &Value) -> Message {
    Message {
        source: SENDER.into(),
        destination: destination.into(),
        namespace: namespace.into(),
        payload: payload.to_string(),
    }
}

async fn read_message(from: &mut (impl AsyncRead + Unpin)) -> Result<Message> {
    let length = from.read_u32().await? as usize;
    if length > MAX_MESSAGE {
        bail!("Too long");
    }
    let mut message = vec![0; length];
    from.read_exact(&mut message).await?;
    Message::decode(&message).ok_or_else(|| anyhow!("Unreadable"))
}

#[cfg(test)]
mod test_protocol {
    use super::*;

    #[test]
    fn writes_messages_the_way_speakers_read_them() {
        let message = create("receiver-0", "ns", &json!({}));
        let expected = b"\x08\x00\x12\x08sender-0\x1a\x0areceiver-0\x22\x02ns\x28\x00\x32\x02{}";
        assert_eq!(message.encode(), expected);
        assert_eq!(Message::decode(expected), Some(message));
    }

    #[test]
    fn reads_long_texts_and_skips_the_unknown() {
        let long = "x".repeat(300);
        let message = create("a", "b", &json!(long));
        let mut bytes = message.encode();
        // An unknown number and an unknown text.
        bytes.extend([0x50, 0x96, 0x01, 0x5a, 1, b'?']);
        assert_eq!(Message::decode(&bytes), Some(message));
    }

    #[test]
    fn refuses_what_is_cut_off() {
        let bytes = create("a", "b", &json!({ "type": "PING" })).encode();
        assert_eq!(Message::decode(&bytes[..bytes.len() - 1]), None);
        assert_eq!(Message::decode(&[0x12, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f]), None);
    }
}
