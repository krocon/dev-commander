//! TLS 1.2/1.3 transport helpers (`rustls` + `tokio-rustls`) for Live Share:
//! - Standard WebPKI verification for public/team `wss://` relays,
//! - Optional custom CA PEM bundle verification,
//! - Explicit constant-time SHA-256 leaf certificate pinning (`#certfp=...` in invite links)
//!   with full TLS handshake signature verification (never blind certificate skipping),
//! - Zero-dependency pure-Rust ephemeral Ed25519 X.509v3 certificate generator (`ring`) for
//!   automatic LAN TLS and deterministic TLS integration tests.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use dc_core::{DcError, DcErrorCode, DcResult};
use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{Ed25519KeyPair, KeyPair};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::{
    ClientConfig, DigitallySignedStruct, Error as TlsError, RootCertStore, SignatureScheme,
};
use rustls_pki_types::pem::PemObject;
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Once};
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::Connector;

static RUSTLS_INIT: Once = Once::new();

/// Ensures the `ring` crypto provider is installed globally for `rustls`.
#[allow(deprecated)] // Workspace standardizes on the ring rustls provider (no CMake/aws-lc-rs build dependency).
pub fn ensure_rustls_provider() {
    RUSTLS_INIT.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

#[allow(deprecated)] // Workspace standardizes on the ring rustls provider.
fn ring_crypto_provider() -> CryptoProvider {
    rustls::crypto::ring::default_provider()
}

/// Generated ephemeral TLS identity (DER + PEM + SHA-256 fingerprint).
#[derive(Clone)]
pub struct GeneratedTlsIdentity {
    pub cert_der: Vec<u8>,
    pub key_pkcs8_der: Vec<u8>,
    pub cert_pem: String,
    pub key_pem: String,
    pub sha256_fingerprint_hex: String,
}

impl std::fmt::Debug for GeneratedTlsIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GeneratedTlsIdentity")
            .field("sha256_fingerprint_hex", &self.sha256_fingerprint_hex)
            .finish()
    }
}

/// Client-side TLS verification configuration for `wss://` connections.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CollabTlsClientConfig {
    /// Optional custom CA certificate PEM file path (for self-hosted enterprise relays).
    pub ca_cert_path: Option<PathBuf>,
    /// Optional expected SHA-256 hex digest of the server's leaf certificate DER (pinned via invite `#fragment`).
    pub pinned_cert_sha256: Option<String>,
}

/// Computes lowercase hex SHA-256 fingerprint of a DER-encoded X.509 certificate.
pub fn cert_sha256_hex(cert_der: &[u8]) -> String {
    let d = digest(&SHA256, cert_der);
    encode_hex(d.as_ref())
}

/// Builds a [`TlsAcceptor`] from PEM certificate chain and private key files.
pub fn build_tls_acceptor_from_pem_files(
    cert_path: &Path,
    key_path: &Path,
) -> DcResult<(TlsAcceptor, String)> {
    ensure_rustls_provider();
    let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(cert_path)
        .map_err(|err| {
            DcError::with_path(
                DcErrorCode::IoError,
                format!("Failed to read TLS certificate PEM: {err}"),
                cert_path,
            )
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| {
            DcError::with_path(
                DcErrorCode::InvalidInput,
                format!("Invalid TLS certificate PEM: {err}"),
                cert_path,
            )
        })?;
    let first_fp = certs
        .first()
        .map(|c| cert_sha256_hex(c.as_ref()))
        .ok_or_else(|| {
            DcError::with_path(
                DcErrorCode::InvalidInput,
                "TLS certificate PEM contains no certificates",
                cert_path,
            )
        })?;
    let key = PrivateKeyDer::from_pem_file(key_path).map_err(|err| {
        DcError::with_path(
            DcErrorCode::InvalidInput,
            format!("Failed to read TLS private key PEM: {err}"),
            key_path,
        )
    })?;
    let cfg = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Failed to construct TLS server config: {err}"),
            )
        })?;
    Ok((TlsAcceptor::from(Arc::new(cfg)), first_fp))
}

/// Builds a [`TlsAcceptor`] directly from an ephemeral [`GeneratedTlsIdentity`].
pub fn build_tls_acceptor_from_identity(identity: &GeneratedTlsIdentity) -> DcResult<TlsAcceptor> {
    ensure_rustls_provider();
    let cert = CertificateDer::from(identity.cert_der.clone());
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(identity.key_pkcs8_der.clone()));
    let cfg = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to build ephemeral TLS acceptor: {err}"),
            )
        })?;
    Ok(TlsAcceptor::from(Arc::new(cfg)))
}

/// Builds a `tokio-tungstenite` [`Connector`] honoring WebPKI roots, custom CA PEM, or SHA-256 pinning.
pub fn build_tls_connector(tls_cfg: &CollabTlsClientConfig) -> DcResult<Connector> {
    ensure_rustls_provider();

    if let Some(ref pin_hex) = tls_cfg.pinned_cert_sha256 {
        let expected = decode_sha256_hex(pin_hex)?;
        let provider = Arc::new(ring_crypto_provider());
        let verifier = Arc::new(PinnedSha256CertVerifier { expected, provider });
        let client_cfg = ClientConfig::builder()
            .dangerous()
            .with_custom_certificate_verifier(verifier)
            .with_no_client_auth();
        return Ok(Connector::Rustls(Arc::new(client_cfg)));
    }

    let mut roots = RootCertStore::empty();
    if let Some(ref ca_path) = tls_cfg.ca_cert_path {
        let ca_certs: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(ca_path)
            .map_err(|err| {
                DcError::with_path(
                    DcErrorCode::IoError,
                    format!("Failed to read custom CA PEM: {err}"),
                    ca_path,
                )
            })?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|err| {
                DcError::with_path(
                    DcErrorCode::InvalidInput,
                    format!("Invalid custom CA PEM: {err}"),
                    ca_path,
                )
            })?;
        for cert in ca_certs {
            roots.add(cert).map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Failed to trust custom CA cert: {err}"),
                )
            })?;
        }
    } else {
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    }

    let client_cfg = ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Connector::Rustls(Arc::new(client_cfg)))
}

/// Generates an ephemeral self-signed Ed25519 X.509 v3 certificate with SAN entries for `san_hosts`.
pub fn generate_ephemeral_ed25519_cert(san_hosts: &[String]) -> DcResult<GeneratedTlsIdentity> {
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).map_err(|_| {
        DcError::new(
            DcErrorCode::Internal,
            "Failed to generate ephemeral Ed25519 key pair",
        )
    })?;
    let key_pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).map_err(|_| {
        DcError::new(
            DcErrorCode::Internal,
            "Failed to parse generated Ed25519 PKCS#8 key",
        )
    })?;

    let mut serial = [0u8; 16];
    rng.fill(&mut serial).map_err(|_| {
        DcError::new(
            DcErrorCode::Internal,
            "Failed to generate certificate serial number",
        )
    })?;
    serial[0] &= 0x7F;
    if serial[0] == 0 {
        serial[0] = 0x01;
    }

    // Ed25519 OID 1.3.101.112 -> 06 03 2B 65 70
    let ed25519_alg_id = der_seq(&[der_oid(&[0x2B, 0x65, 0x70])]);
    let cn_rdn = der_seq(&[der_set(&[der_seq(&[
        der_oid(&[0x55, 0x04, 0x03]), // commonName 2.5.4.3
        der_utf8_string("dev-commander-collab"),
    ])])]);
    let validity = der_seq(&[
        der_utc_time(b"200101000000Z"),
        der_utc_time(b"491231235959Z"),
    ]);
    let spki = der_seq(&[
        ed25519_alg_id.clone(),
        der_bit_string(key_pair.public_key().as_ref()),
    ]);

    // Extensions: BasicConstraints (CA=FALSE), KeyUsage (digitalSignature), EKU (serverAuth), SAN
    let ext_basic_constraints = der_seq(&[
        der_oid(&[0x55, 0x1D, 0x13]),
        der_bool(true),
        der_octet_string(&der_seq(&[])),
    ]);
    let ext_key_usage = der_seq(&[
        der_oid(&[0x55, 0x1D, 0x0F]),
        der_bool(true),
        der_octet_string(&der_bit_string_unused(&[0x80], 7)),
    ]);
    let ext_eku = der_seq(&[
        der_oid(&[0x55, 0x1D, 0x25]),
        der_octet_string(&der_seq(&[der_oid(&[
            0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x01,
        ])])),
    ]);

    let mut san_entries = Vec::new();
    let hosts: Vec<String> = if san_hosts.is_empty() {
        vec!["localhost".to_string(), "127.0.0.1".to_string()]
    } else {
        san_hosts.to_vec()
    };
    for host in &hosts {
        if let Ok(ip) = host.parse::<IpAddr>() {
            match ip {
                IpAddr::V4(v4) => san_entries.push(der_tlv(0x87, &v4.octets())),
                IpAddr::V6(v6) => san_entries.push(der_tlv(0x87, &v6.octets())),
            }
        } else if !host.trim().is_empty() {
            san_entries.push(der_tlv(0x82, host.trim().as_bytes()));
        }
    }
    let ext_san = der_seq(&[
        der_oid(&[0x55, 0x1D, 0x11]),
        der_octet_string(&der_seq(&san_entries)),
    ]);
    let extensions = der_explicit(
        3,
        &der_seq(&[ext_basic_constraints, ext_key_usage, ext_eku, ext_san]),
    );

    let tbs = der_seq(&[
        der_explicit(0, &der_integer(&[2])), // X.509 v3
        der_integer(&serial),
        ed25519_alg_id.clone(),
        cn_rdn.clone(),
        validity,
        cn_rdn,
        spki,
        extensions,
    ]);

    let signature = key_pair.sign(&tbs);
    let cert_der = der_seq(&[tbs, ed25519_alg_id, der_bit_string(signature.as_ref())]);
    let key_pkcs8_der = pkcs8.as_ref().to_vec();
    let sha256_fingerprint_hex = cert_sha256_hex(&cert_der);
    let cert_pem = encode_pem("CERTIFICATE", &cert_der);
    let key_pem = encode_pem("PRIVATE KEY", &key_pkcs8_der);

    Ok(GeneratedTlsIdentity {
        cert_der,
        key_pkcs8_der,
        cert_pem,
        key_pem,
        sha256_fingerprint_hex,
    })
}

#[derive(Debug)]
struct PinnedSha256CertVerifier {
    expected: [u8; 32],
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for PinnedSha256CertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        let actual = digest(&SHA256, end_entity.as_ref());
        if constant_time_eq_32(actual.as_ref(), &self.expected) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(TlsError::InvalidCertificate(
                rustls::CertificateError::BadSignature,
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn constant_time_eq_32(a: &[u8], b: &[u8; 32]) -> bool {
    if a.len() != 32 {
        return false;
    }
    let mut diff = 0u8;
    for i in 0..32 {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn decode_sha256_hex(raw: &str) -> DcResult<[u8; 32]> {
    let clean: String = raw
        .trim()
        .strip_prefix("sha256:")
        .unwrap_or(raw.trim())
        .chars()
        .filter(|c| *c != ':')
        .collect();
    if clean.len() != 64 {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "TLS certificate SHA-256 fingerprint must be 64 hex characters",
        ));
    }
    let mut out = [0u8; 32];
    for (idx, chunk) in clean.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        let pair = std::str::from_utf8(chunk).map_err(|_| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "Invalid UTF-8 in TLS fingerprint",
            )
        })?;
        out[idx] = u8::from_str_radix(pair, 16).map_err(|_| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "Invalid hex digit in TLS certificate fingerprint",
            )
        })?;
    }
    Ok(out)
}

fn encode_pem(label: &str, der: &[u8]) -> String {
    let b64 = BASE64_STD.encode(der);
    let mut out = format!("-----BEGIN {label}-----\n");
    for chunk in b64.as_bytes().chunks(64) {
        if let Ok(line) = std::str::from_utf8(chunk) {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.push_str(&format!("-----END {label}-----\n"));
    out
}

// Minimal pure-Rust ASN.1 DER primitives for X.509v3 Ed25519 certificates.
fn der_tlv(tag: u8, value: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + 5 + value.len());
    out.push(tag);
    let len = value.len();
    if len < 0x80 {
        out.push(len as u8);
    } else if len <= 0xFF {
        out.push(0x81);
        out.push(len as u8);
    } else {
        out.push(0x82);
        out.push((len >> 8) as u8);
        out.push((len & 0xFF) as u8);
    }
    out.extend_from_slice(value);
    out
}

fn der_seq(items: &[Vec<u8>]) -> Vec<u8> {
    let total: usize = items.iter().map(Vec::len).sum();
    let mut body = Vec::with_capacity(total);
    for item in items {
        body.extend_from_slice(item);
    }
    der_tlv(0x30, &body)
}

fn der_set(items: &[Vec<u8>]) -> Vec<u8> {
    let total: usize = items.iter().map(Vec::len).sum();
    let mut body = Vec::with_capacity(total);
    for item in items {
        body.extend_from_slice(item);
    }
    der_tlv(0x31, &body)
}

fn der_explicit(tag_num: u8, inner: &[u8]) -> Vec<u8> {
    der_tlv(0xA0 | tag_num, inner)
}

fn der_integer(bytes: &[u8]) -> Vec<u8> {
    let mut trimmed = bytes;
    while trimmed.len() > 1 && trimmed[0] == 0 && (trimmed[1] & 0x80) == 0 {
        trimmed = &trimmed[1..];
    }
    let mut body = Vec::with_capacity(trimmed.len() + 1);
    if trimmed.first().is_some_and(|b| (b & 0x80) != 0) {
        body.push(0x00);
    }
    body.extend_from_slice(trimmed);
    der_tlv(0x02, &body)
}

fn der_bool(v: bool) -> Vec<u8> {
    der_tlv(0x01, &[if v { 0xFF } else { 0x00 }])
}

fn der_oid(encoded: &[u8]) -> Vec<u8> {
    der_tlv(0x06, encoded)
}

fn der_utf8_string(s: &str) -> Vec<u8> {
    der_tlv(0x0C, s.as_bytes())
}

fn der_utc_time(s: &[u8]) -> Vec<u8> {
    der_tlv(0x17, s)
}

fn der_octet_string(bytes: &[u8]) -> Vec<u8> {
    der_tlv(0x04, bytes)
}

fn der_bit_string(bytes: &[u8]) -> Vec<u8> {
    der_bit_string_unused(bytes, 0)
}

fn der_bit_string_unused(bytes: &[u8], unused_bits: u8) -> Vec<u8> {
    let mut body = Vec::with_capacity(bytes.len() + 1);
    body.push(unused_bits);
    body.extend_from_slice(bytes);
    der_tlv(0x03, &body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    #[tokio::test]
    async fn ephemeral_ed25519_tls_handshake_verifies_pin_and_rejects_wrong_pin() {
        let identity = generate_ephemeral_ed25519_cert(&["127.0.0.1".into(), "localhost".into()])
            .expect("generate cert");
        let acceptor = build_tls_acceptor_from_identity(&identity).expect("acceptor");
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");

        let server_task = tokio::spawn(async move {
            for _ in 0..2 {
                let (tcp, _) = listener.accept().await.expect("accept");
                let acc = acceptor.clone();
                tokio::spawn(async move {
                    if let Ok(mut tls) = acc.accept(tcp).await {
                        let mut buf = [0u8; 4];
                        if tls.read_exact(&mut buf).await.is_ok() {
                            let _ = tls.write_all(b"PONG").await;
                        }
                    }
                });
            }
        });

        // 1. Valid pinned fingerprint succeeds over real TLS 1.3
        let good_cfg = CollabTlsClientConfig {
            ca_cert_path: None,
            pinned_cert_sha256: Some(identity.sha256_fingerprint_hex.clone()),
        };
        let Connector::Rustls(client_cfg) = build_tls_connector(&good_cfg).expect("connector")
        else {
            panic!("expected rustls connector");
        };
        let connector = tokio_rustls::TlsConnector::from(client_cfg);
        let tcp = TcpStream::connect(addr).await.expect("connect");
        let server_name = ServerName::try_from("localhost").expect("sni");
        let mut tls = connector
            .connect(server_name, tcp)
            .await
            .expect("pinned TLS handshake");
        tls.write_all(b"PING").await.expect("write");
        let mut reply = [0u8; 4];
        tls.read_exact(&mut reply).await.expect("read");
        assert_eq!(&reply, b"PONG");

        // 2. Wrong fingerprint MUST fail TLS handshake!
        let bad_cfg = CollabTlsClientConfig {
            ca_cert_path: None,
            pinned_cert_sha256: Some("00".repeat(32)),
        };
        let Connector::Rustls(bad_client) = build_tls_connector(&bad_cfg).expect("bad connector")
        else {
            panic!("expected rustls connector");
        };
        let bad_connector = tokio_rustls::TlsConnector::from(bad_client);
        let tcp2 = TcpStream::connect(addr).await.expect("connect 2");
        let sni2 = ServerName::try_from("localhost").expect("sni");
        assert!(bad_connector.connect(sni2, tcp2).await.is_err());

        server_task.abort();
    }
}
