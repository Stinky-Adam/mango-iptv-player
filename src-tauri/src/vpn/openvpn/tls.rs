//! Checks that the server is the right one. OpenVPN has its own rules for that: the file says who to trust.

use std::sync::Arc;

use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, Error, RootCertStore, SignatureScheme,
    client::{
        Resumption,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
        verify_server_cert_signed_by_trust_anchor,
    },
    crypto::{CryptoProvider, aws_lc_rs, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, ServerName, UnixTime},
    server::ParsedCertificate,
};

use super::{
    config::{self, Config},
    session::Failure,
};

/// In certificates that are for servers.
const FOR_SERVERS: [u8; 10] = [6, 8, 0x2b, 6, 1, 5, 5, 7, 3, 1];
const COMMON_NAME: [u8; 5] = [6, 3, 0x55, 4, 3];

/// Isn't sent or checked. What does count is in the file.
pub fn name() -> ServerName<'static> {
    ServerName::try_from("vpn.invalid").expect("a name")
}

pub fn get_config(config: &Config) -> Result<Arc<ClientConfig>, Failure> {
    let impossible = |_: Error| Failure::Impossible("The certificate in this OpenVPN file can't be used. Try another file".into());
    let provider = Arc::new(aws_lc_rs::default_provider());
    let mut roots = RootCertStore::empty();
    let (added, _) = roots.add_parsable_certificates(config.ca.iter().cloned());
    if added == 0 {
        return Err(impossible(Error::General(String::new())));
    }
    let verifier = Verifier {
        roots,
        provider: provider.clone(),
        server_only: config.server_only,
        name: config.server_name.clone(),
    };
    let builder = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(impossible)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier));
    let mut tls = match &config.key {
        Some(key) => {
            builder.with_client_auth_cert(config.certificate.clone(), key.clone_key()).map_err(impossible)?
        }
        None => builder.with_no_client_auth(),
    };
    tls.enable_sni = false;
    tls.resumption = Resumption::disabled();
    Ok(Arc::new(tls))
}

/// Never repeats what's in the file.
pub fn explain(error: &Error) -> Failure {
    match error {
        Error::InvalidCertificate(CertificateError::Expired | CertificateError::ExpiredContext { .. }) => {
            Failure::Impossible("This OpenVPN file has expired. Download a new one from your VPN provider".into())
        }
        Error::InvalidCertificate(_) => Failure::Impossible(
            "This isn't the server that the OpenVPN file is for. Download a new file from your VPN provider".into(),
        ),
        Error::PeerIncompatible(_) => Failure::Impossible(
            "This server uses an old kind of encryption that Mango IPTV Player can't use. Try the WireGuard file".into(),
        ),
        Error::AlertReceived(_) => Failure::Impossible(
            "The VPN server doesn't accept this OpenVPN file anymore. Download a new one from your VPN provider".into(),
        ),
        _ => Failure::Lost,
    }
}

#[derive(Debug)]
struct Verifier {
    roots: RootCertStore,
    provider: Arc<CryptoProvider>,
    server_only: bool,
    name: Option<config::ServerName>,
}

impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        others: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let algorithms = self.provider.signature_verification_algorithms.all;
        let parsed = ParsedCertificate::try_from(certificate)?;
        verify_server_cert_signed_by_trust_anchor(&parsed, &self.roots, others, now, algorithms)?;
        if self.server_only && !certificate.windows(FOR_SERVERS.len()).any(|x| x == FOR_SERVERS) {
            return Err(CertificateError::InvalidPurpose.into());
        }
        if let Some(expected) = &self.name {
            let name = get_common_name(certificate).ok_or(CertificateError::BadEncoding)?;
            let right = match expected {
                config::ServerName::Exactly(expected) => name == *expected,
                config::ServerName::StartsWith(expected) => name.starts_with(expected),
            };
            if !right {
                return Err(CertificateError::NotValidForName.into());
            }
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(message, certificate, signature, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, certificate, signature, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// The name of who the certificate is for. Not of who made it, which comes first.
fn get_common_name(certificate: &[u8]) -> Option<String> {
    let (_, whole, _) = read_part(certificate)?;
    let (_, mut rest, _) = read_part(whole)?;
    let mut parts = Vec::new();
    while let Some((kind, value, next)) = read_part(rest) {
        // The version, which isn't always there.
        if kind != 0xa0 {
            parts.push(value);
        }
        rest = next;
    }
    // Number, kind of signature, maker, dates, owner.
    let owner = *parts.get(4)?;
    let at = owner.windows(COMMON_NAME.len()).position(|x| x == COMMON_NAME)?;
    let (_, name, _) = read_part(&owner[at + COMMON_NAME.len()..])?;
    String::from_utf8(name.to_vec()).ok()
}

/// The kind, the value, and what comes after it.
fn read_part(data: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (kind, rest) = data.split_first()?;
    let (length, mut rest) = rest.split_first()?;
    let mut length = *length as usize;
    if length >= 0x80 {
        let (bytes, after) = rest.split_at_checked(length & 0x7f)?;
        if bytes.len() > 4 {
            return None;
        }
        length = bytes.iter().fold(0, |sum, x| sum << 8 | *x as usize);
        rest = after;
    }
    let (value, rest) = rest.split_at_checked(length)?;
    Some((*kind, value, rest))
}

#[cfg(test)]
mod test_tls {
    use super::{super::test_openvpn, *};
    use rustls::pki_types::pem::PemObject;

    #[test]
    fn finds_the_name() {
        let get = |x: &str| get_common_name(&CertificateDer::from_pem_slice(x.as_bytes()).unwrap()).unwrap();
        assert_eq!(get(test_openvpn::SERVER), "Test server");
        assert_eq!(get(test_openvpn::CLIENT), "Test client");
    }
}
