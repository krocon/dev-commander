//! End-to-end encryption (ChaCha20-Poly1305 AEAD + HKDF-SHA256), sliding-window replay
//! protection, and RFC-3986 fragment-isolated invite links for Dev Commander Live Share.
//!
//! Security properties:
//! - Room keys (`32 bytes`) and invite tokens live strictly in the URL `#fragment` and never
//!   cross HTTP/WebSocket upgrade requests or `dc-collab-relay` registration payloads.
//! - Per-sender subkeys are derived via HKDF-SHA256 bound to `room_id` and `sender_id`.
//! - Every frame binds `v`, `room_id`, `sender_id`, `target_id`, `epoch_id`, and `seq` in AEAD AAD.
//! - Replay windows only commit `seq` *after* AEAD tag verification succeeds, so spoofed frames
//!   with inflated sequence numbers cannot poison a legitimate sender's window.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use dc_core::{DcError, DcErrorCode, DcResult};
use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use ring::hkdf::{HKDF_SHA256, Salt};
use ring::rand::{SecureRandom, SystemRandom};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{Ordering, compiler_fence};
use url::Url;

/// Current encrypted envelope wire protocol version.
pub const COLLAB_CRYPTO_VERSION: u8 = 1;
/// Size of the shared room master key in bytes (256-bit).
pub const ROOM_KEY_LEN: usize = 32;
/// Maximum tracked replay epochs per sender to bound memory against epoch-flooding attacks.
const MAX_EPOCHS_PER_SENDER: usize = 64;
/// Sliding replay window width in sequence numbers.
const REPLAY_WINDOW_SIZE: u64 = 128;

/// 256-bit shared room encryption key transported exclusively in the invite link `#fragment`.
#[derive(Clone, PartialEq, Eq)]
pub struct RoomKey {
    bytes: [u8; ROOM_KEY_LEN],
}

impl std::fmt::Debug for RoomKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RoomKey([REDACTED])")
    }
}

impl Drop for RoomKey {
    fn drop(&mut self) {
        for slot in &mut self.bytes {
            // SAFETY: `slot` is a valid, aligned, exclusively-owned `&mut u8` inside `self.bytes`.
            unsafe {
                std::ptr::write_volatile(slot, 0);
            }
        }
        compiler_fence(Ordering::SeqCst);
    }
}

/// Constant-time byte-slice comparison (compares lengths and every byte via `black_box` XOR fold).
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff: u8 = u8::from(a.len() != b.len());
    let max_len = a.len().max(b.len());
    for i in 0..max_len {
        let ba = a.get(i).copied().unwrap_or(0);
        let bb = b.get(i).copied().unwrap_or(0);
        diff |= std::hint::black_box(ba ^ bb);
    }
    std::hint::black_box(diff) == 0
}

/// Returns `true` iff `host` is an explicit loopback address (`localhost`, `127.0.0.0/8`, `::1`).
pub fn is_loopback_host(host: &str) -> bool {
    let trimmed = host.trim().trim_start_matches('[').trim_end_matches(']');
    if trimmed.eq_ignore_ascii_case("localhost") {
        return true;
    }
    trimmed
        .parse::<std::net::IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

/// Validates a Live Share WebSocket endpoint URL (`wss://` required for any non-loopback host;
/// unencrypted `ws://` is permitted exclusively for explicit loopback hosts for local dev/tests).
pub fn validate_collab_ws_url(raw_url: &str) -> DcResult<()> {
    let parsed = Url::parse(raw_url.trim()).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid Live Share WebSocket URL '{raw_url}': {err}"),
        )
    })?;
    let scheme = parsed.scheme();
    if scheme != "ws" && scheme != "wss" {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Live Share endpoint must use wss:// (or ws:// on loopback only): '{raw_url}'"),
        ));
    }
    let host = parsed.host_str().ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Live Share WebSocket URL is missing a valid host: '{raw_url}'"),
        )
    })?;
    if scheme == "ws" && !is_loopback_host(host) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "Unencrypted ws:// is forbidden for non-loopback endpoint '{raw_url}'. Use wss:// with TLS."
            ),
        ));
    }
    Ok(())
}

impl RoomKey {
    /// Generates a fresh 256-bit room key from the OS CSPRNG.
    pub fn generate() -> DcResult<Self> {
        let rng = SystemRandom::new();
        let mut bytes = [0u8; ROOM_KEY_LEN];
        rng.fill(&mut bytes).map_err(|_| {
            DcError::new(
                DcErrorCode::Internal,
                "Failed to obtain cryptographic randomness for Live Share room key",
            )
        })?;
        Ok(Self { bytes })
    }

    /// Constructs a [`RoomKey`] from raw 32-byte key material.
    pub fn from_bytes(bytes: [u8; ROOM_KEY_LEN]) -> Self {
        Self { bytes }
    }

    /// Encodes the key as unpadded base64url for inclusion in an invite link `#fragment`.
    pub fn to_base64url(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.bytes)
    }

    /// Decodes an unpadded base64url 256-bit room key.
    pub fn from_base64url(encoded: &str) -> DcResult<Self> {
        let decoded = URL_SAFE_NO_PAD.decode(encoded.trim()).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Invalid Live Share room encryption key encoding: {err}"),
            )
        })?;
        let bytes: [u8; ROOM_KEY_LEN] = decoded.try_into().map_err(|_| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "Live Share room encryption key must decode to exactly 32 bytes",
            )
        })?;
        Ok(Self { bytes })
    }
}

/// Encrypted WebSocket wire envelope forwarded verbatim across direct or relay connections.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EncryptedFrameEnvelope {
    pub v: u8,
    pub room_id: String,
    pub sender_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_id: Option<String>,
    pub epoch_id: u32,
    pub seq: u64,
    pub ciphertext_b64: String,
}

#[derive(Debug, Clone, Copy, Default)]
struct ReplayWindow {
    highest_seq: u64,
    /// Bit `k` (`0 <= k < 128`) is set iff `highest_seq - k` has already been accepted.
    seen_mask: u128,
}

impl ReplayWindow {
    fn check(&self, seq: u64) -> bool {
        if seq == 0 {
            return false;
        }
        if self.highest_seq == 0 || seq > self.highest_seq {
            return true;
        }
        let delta = self.highest_seq - seq;
        if delta >= REPLAY_WINDOW_SIZE {
            return false;
        }
        (self.seen_mask & (1u128 << delta)) == 0
    }

    fn commit(&mut self, seq: u64) {
        if seq == 0 {
            return;
        }
        if self.highest_seq == 0 {
            self.highest_seq = seq;
            self.seen_mask = 1;
            return;
        }
        if seq > self.highest_seq {
            let shift = seq - self.highest_seq;
            if shift >= REPLAY_WINDOW_SIZE {
                self.seen_mask = 1;
            } else {
                self.seen_mask = (self.seen_mask << shift) | 1;
            }
            self.highest_seq = seq;
        } else {
            let delta = self.highest_seq - seq;
            if delta < REPLAY_WINDOW_SIZE {
                self.seen_mask |= 1u128 << delta;
            }
        }
    }
}

/// Per-endpoint authenticated encryption & replay-protection state for a single Live Share room.
pub struct CollabCipher {
    room_id: String,
    room_key: RoomKey,
    epoch_id: u32,
    next_seq: u64,
    replay_windows: HashMap<String, HashMap<u32, ReplayWindow>>,
}

impl CollabCipher {
    /// Creates a new cipher state with a fresh random `epoch_id` for outbound frames.
    pub fn new(room_id: impl Into<String>, room_key: RoomKey) -> DcResult<Self> {
        let mut epoch_bytes = [0u8; 4];
        SystemRandom::new().fill(&mut epoch_bytes).map_err(|_| {
            DcError::new(
                DcErrorCode::Internal,
                "Failed to obtain cryptographic randomness for cipher epoch",
            )
        })?;
        let raw_epoch = u32::from_be_bytes(epoch_bytes);
        let epoch_id = if raw_epoch == 0 { 1 } else { raw_epoch };
        Ok(Self {
            room_id: room_id.into(),
            room_key,
            epoch_id,
            next_seq: 1,
            replay_windows: HashMap::new(),
        })
    }

    pub fn room_id(&self) -> &str {
        &self.room_id
    }

    pub fn room_key(&self) -> &RoomKey {
        &self.room_key
    }

    /// Encrypts and authenticates a JSON-serializable wire message.
    pub fn seal_json<T: Serialize>(
        &mut self,
        sender_id: &str,
        target_id: Option<&str>,
        msg: &T,
    ) -> DcResult<EncryptedFrameEnvelope> {
        let plaintext = serde_json::to_vec(msg).map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to serialize Live Share message: {err}"),
            )
        })?;
        self.seal_bytes(sender_id, target_id, &plaintext)
    }

    /// Encrypts and authenticates raw plaintext bytes under `sender_id`'s HKDF subkey.
    pub fn seal_bytes(
        &mut self,
        sender_id: &str,
        target_id: Option<&str>,
        plaintext: &[u8],
    ) -> DcResult<EncryptedFrameEnvelope> {
        if self.next_seq == u64::MAX {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Live Share cipher sequence counter exhausted; restart session to rekey",
            ));
        }
        let seq = self.next_seq;
        self.next_seq += 1;
        let epoch_id = self.epoch_id;

        let key = self.derive_sender_key(sender_id)?;
        let nonce = build_nonce(epoch_id, seq);
        let aad = build_aad(&self.room_id, sender_id, target_id, epoch_id, seq);

        let mut in_out = plaintext.to_vec();
        key.seal_in_place_append_tag(nonce, Aad::from(&aad), &mut in_out)
            .map_err(|_| {
                DcError::new(
                    DcErrorCode::Internal,
                    "ChaCha20-Poly1305 encryption failed for Live Share frame",
                )
            })?;

        Ok(EncryptedFrameEnvelope {
            v: COLLAB_CRYPTO_VERSION,
            room_id: self.room_id.clone(),
            sender_id: sender_id.to_string(),
            target_id: target_id.map(String::from),
            epoch_id,
            seq,
            ciphertext_b64: URL_SAFE_NO_PAD.encode(&in_out),
        })
    }

    /// Verifies AAD, AEAD authentication tag, and anti-replay window, then deserializes JSON.
    pub fn open_json<T: DeserializeOwned>(
        &mut self,
        expected_sender: Option<&str>,
        envelope: &EncryptedFrameEnvelope,
    ) -> DcResult<T> {
        let plaintext = self.open_bytes(expected_sender, envelope)?;
        serde_json::from_slice(&plaintext).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Malformed decrypted Live Share payload: {err}"),
            )
        })
    }

    /// Verifies AAD, AEAD tag, and anti-replay window, returning authenticated plaintext bytes.
    pub fn open_bytes(
        &mut self,
        expected_sender: Option<&str>,
        envelope: &EncryptedFrameEnvelope,
    ) -> DcResult<Vec<u8>> {
        if envelope.v != COLLAB_CRYPTO_VERSION {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!("Unsupported encrypted frame version {}", envelope.v),
            ));
        }
        if envelope.room_id != self.room_id {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Encrypted frame room_id does not match active session",
            ));
        }
        if envelope.sender_id.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Encrypted frame missing sender_id",
            ));
        }
        if let Some(expected) = expected_sender
            && envelope.sender_id != expected
        {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "Encrypted frame sender_id '{}' does not match authenticated peer '{}'",
                    envelope.sender_id, expected
                ),
            ));
        }
        if envelope.seq == 0 {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Encrypted frame sequence number 0 is invalid",
            ));
        }

        // Dry-check replay window BEFORE decrypting, but DO NOT mutate until tag verification succeeds!
        if let Some(sender_epochs) = self.replay_windows.get(&envelope.sender_id)
            && let Some(win) = sender_epochs.get(&envelope.epoch_id)
            && !win.check(envelope.seq)
        {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "Replayed or stale Live Share frame rejected (sender={}, epoch={}, seq={})",
                    envelope.sender_id, envelope.epoch_id, envelope.seq
                ),
            ));
        }

        let mut buf = URL_SAFE_NO_PAD
            .decode(envelope.ciphertext_b64.as_bytes())
            .map_err(|_| {
                DcError::new(
                    DcErrorCode::PermissionDenied,
                    "Invalid base64url ciphertext in Live Share frame",
                )
            })?;

        let key = self.derive_sender_key(&envelope.sender_id)?;
        let nonce = build_nonce(envelope.epoch_id, envelope.seq);
        let aad = build_aad(
            &envelope.room_id,
            &envelope.sender_id,
            envelope.target_id.as_deref(),
            envelope.epoch_id,
            envelope.seq,
        );

        let plaintext = key
            .open_in_place(nonce, Aad::from(&aad), &mut buf)
            .map_err(|_| {
                DcError::new(
                    DcErrorCode::PermissionDenied,
                    "Live Share frame authentication failed (tampered or wrong room key)",
                )
            })?
            .to_vec();

        // AEAD succeeded -> commit sequence into replay window.
        let epochs = self
            .replay_windows
            .entry(envelope.sender_id.clone())
            .or_default();
        if !epochs.contains_key(&envelope.epoch_id)
            && epochs.len() >= MAX_EPOCHS_PER_SENDER
            && let Some(&oldest_epoch) = epochs.keys().next()
        {
            epochs.remove(&oldest_epoch);
        }
        epochs
            .entry(envelope.epoch_id)
            .or_default()
            .commit(envelope.seq);

        Ok(plaintext)
    }

    fn derive_sender_key(&self, sender_id: &str) -> DcResult<LessSafeKey> {
        let salt_str = format!("dc-collab-e2ee-v1:{}", self.room_id);
        let salt = Salt::new(HKDF_SHA256, salt_str.as_bytes());
        let prk = salt.extract(&self.room_key.bytes);
        let info = [b"dc-collab-aead-key-v1".as_slice(), sender_id.as_bytes()];
        let okm = prk.expand(&info, &CHACHA20_POLY1305).map_err(|_| {
            DcError::new(
                DcErrorCode::Internal,
                "HKDF key expansion failed for Live Share sender",
            )
        })?;
        let unbound = UnboundKey::from(okm);
        Ok(LessSafeKey::new(unbound))
    }
}

fn build_nonce(epoch_id: u32, seq: u64) -> Nonce {
    let mut raw = [0u8; 12];
    raw[0..4].copy_from_slice(&epoch_id.to_be_bytes());
    raw[4..12].copy_from_slice(&seq.to_be_bytes());
    Nonce::assume_unique_for_key(raw)
}

fn build_aad(
    room_id: &str,
    sender_id: &str,
    target_id: Option<&str>,
    epoch_id: u32,
    seq: u64,
) -> Vec<u8> {
    let target = target_id.unwrap_or("");
    let mut aad = Vec::with_capacity(16 + room_id.len() + sender_id.len() + target.len() + 4 + 8);
    aad.extend_from_slice(b"dc-collab-v1\0");
    aad.extend_from_slice(room_id.as_bytes());
    aad.push(0);
    aad.extend_from_slice(sender_id.as_bytes());
    aad.push(0);
    aad.extend_from_slice(target.as_bytes());
    aad.push(0);
    aad.extend_from_slice(&epoch_id.to_be_bytes());
    aad.extend_from_slice(&seq.to_be_bytes());
    aad
}

/// Transport mode embedded inside a Live Share invite URI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum CollabInviteMode {
    Direct,
    Relay,
}

/// Parsed Live Share invite link separating routing query params from `#fragment` secrets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollabInviteLink {
    pub mode: CollabInviteMode,
    pub endpoint_url: String,
    pub room_id: String,
    pub invite_token: String,
    pub room_key: RoomKey,
    pub tls_cert_fingerprint: Option<String>,
}

impl CollabInviteLink {
    /// Builds a `dc-collab://join?...#t=...&k=...` URI where secrets live strictly in `#fragment`.
    pub fn to_uri(&self) -> DcResult<String> {
        validate_collab_ws_url(&self.endpoint_url)?;
        let mut url = Url::parse("dc-collab://join").map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Invite URL base error: {err}"),
            )
        })?;
        {
            let mut qp = url.query_pairs_mut();
            match self.mode {
                CollabInviteMode::Direct => {
                    qp.append_pair("mode", "direct");
                    qp.append_pair("endpoint", &self.endpoint_url);
                }
                CollabInviteMode::Relay => {
                    qp.append_pair("mode", "relay");
                    qp.append_pair("relay", &self.endpoint_url);
                }
            }
            qp.append_pair("room", &self.room_id);
        }

        let mut fragment_builder = url::form_urlencoded::Serializer::new(String::new());
        fragment_builder.append_pair("t", &self.invite_token);
        fragment_builder.append_pair("k", &self.room_key.to_base64url());
        if let Some(ref fp) = self.tls_cert_fingerprint
            && !fp.trim().is_empty()
        {
            fragment_builder.append_pair("certfp", fp.trim());
        }
        url.set_fragment(Some(&fragment_builder.finish()));
        Ok(url.to_string())
    }

    /// Parses a `dc-collab://join?...#t=...&k=...` invite link and validates all fields.
    pub fn parse_uri(raw: &str) -> DcResult<Self> {
        let trimmed = raw.trim();
        let url = Url::parse(trimmed).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Invalid Live Share invite link: {err}"),
            )
        })?;
        if url.scheme() != "dc-collab" {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Invite link must use the dc-collab:// scheme",
            ));
        }

        let mut mode_raw: Option<String> = None;
        let mut endpoint: Option<String> = None;
        let mut relay: Option<String> = None;
        let mut room_id: Option<String> = None;
        for (k, v) in url.query_pairs() {
            match k.as_ref() {
                "mode" => mode_raw = Some(v.into_owned()),
                "endpoint" => endpoint = Some(v.into_owned()),
                "relay" => relay = Some(v.into_owned()),
                "room" => room_id = Some(v.into_owned()),
                _ => {}
            }
        }

        let (mode, endpoint_url) = match mode_raw.as_deref() {
            Some("relay") => (
                CollabInviteMode::Relay,
                relay.or(endpoint).ok_or_else(|| {
                    DcError::new(
                        DcErrorCode::InvalidInput,
                        "Relay invite link is missing relay URL",
                    )
                })?,
            ),
            Some("direct") | None => {
                if let Some(r) = relay {
                    (CollabInviteMode::Relay, r)
                } else {
                    (
                        CollabInviteMode::Direct,
                        endpoint.ok_or_else(|| {
                            DcError::new(
                                DcErrorCode::InvalidInput,
                                "Invite link is missing endpoint URL",
                            )
                        })?,
                    )
                }
            }
            Some(other) => {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Unknown invite link mode '{other}'"),
                ));
            }
        };

        validate_collab_ws_url(&endpoint_url)?;

        let room_id = room_id.filter(|r| !r.trim().is_empty()).ok_or_else(|| {
            DcError::new(DcErrorCode::InvalidInput, "Invite link is missing room ID")
        })?;

        let fragment = url.fragment().ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "Invite link is missing #fragment containing invite token and E2EE key",
            )
        })?;

        let mut token: Option<String> = None;
        let mut key_b64: Option<String> = None;
        let mut cert_fp: Option<String> = None;
        for (k, v) in url::form_urlencoded::parse(fragment.as_bytes()) {
            match k.as_ref() {
                "t" => token = Some(v.into_owned()),
                "k" => key_b64 = Some(v.into_owned()),
                "certfp" => {
                    let s = v.trim().to_string();
                    if !s.is_empty() {
                        cert_fp = Some(s);
                    }
                }
                _ => {}
            }
        }

        let invite_token = token.filter(|t| !t.trim().is_empty()).ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "Invite link fragment is missing invite token (t)",
            )
        })?;
        let key_encoded = key_b64.ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "Invite link fragment is missing E2EE room key (k)",
            )
        })?;
        let room_key = RoomKey::from_base64url(&key_encoded)?;

        Ok(Self {
            mode,
            endpoint_url,
            room_id,
            invite_token,
            room_key,
            tls_cert_fingerprint: cert_fp,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aead_roundtrip_rejects_tampering_wrong_key_aad_and_replays() {
        let key = RoomKey::generate().expect("key");
        let mut host = CollabCipher::new("collab-room-1", key.clone()).expect("host cipher");
        let mut guest = CollabCipher::new("collab-room-1", key).expect("guest cipher");

        let env = host
            .seal_bytes("host", Some("guest-2"), b"secret editor delta")
            .expect("seal");
        assert!(!env.ciphertext_b64.contains("secret"));

        // Valid open succeeds
        let opened = guest.open_bytes(Some("host"), &env).expect("open");
        assert_eq!(opened, b"secret editor delta");

        // Exact replay MUST be rejected
        assert!(guest.open_bytes(Some("host"), &env).is_err());

        // Fresh frame with tampered ciphertext MUST be rejected AND not advance replay window
        let env2 = host
            .seal_bytes("host", Some("guest-2"), b"second frame")
            .expect("seal 2");
        let mut tampered_ct = env2.clone();
        let mut raw_ct = URL_SAFE_NO_PAD
            .decode(&tampered_ct.ciphertext_b64)
            .expect("dec");
        raw_ct[0] ^= 0xFF;
        tampered_ct.ciphertext_b64 = URL_SAFE_NO_PAD.encode(raw_ct);
        assert!(guest.open_bytes(Some("host"), &tampered_ct).is_err());

        // Tampered AAD (room_id, sender_id, target_id, seq) MUST fail
        let mut tampered_aad = env2.clone();
        tampered_aad.target_id = Some("guest-999".to_string());
        assert!(guest.open_bytes(Some("host"), &tampered_aad).is_err());

        // Because tampered frames did NOT poison the replay window, genuine env2 STILL opens!
        assert_eq!(
            guest.open_bytes(Some("host"), &env2).expect("genuine env2"),
            b"second frame"
        );

        // Wrong room key MUST fail
        let wrong_key = RoomKey::generate().expect("wrong key");
        let mut eve = CollabCipher::new("collab-room-1", wrong_key).expect("eve");
        assert!(eve.open_bytes(Some("host"), &env2).is_err());
    }

    #[test]
    fn invite_link_keeps_key_and_token_exclusively_in_fragment() {
        let key = RoomKey::generate().expect("key");
        let link = CollabInviteLink {
            mode: CollabInviteMode::Relay,
            endpoint_url: "wss://relay.team.example:8443".to_string(),
            room_id: "collab-abcd1234".to_string(),
            invite_token: "dc-live-tok-9999".to_string(),
            room_key: key.clone(),
            tls_cert_fingerprint: Some("deadbeef".repeat(8)),
        };
        let uri = link.to_uri().expect("uri");
        let (before_hash, after_hash) = uri.split_once('#').expect("must contain fragment");
        assert!(!before_hash.contains(&key.to_base64url()));
        assert!(!before_hash.contains("dc-live-tok-9999"));
        assert!(after_hash.contains("k="));
        assert!(after_hash.contains("t=dc-live-tok-9999"));

        let parsed = CollabInviteLink::parse_uri(&uri).expect("parse");
        assert_eq!(parsed, link);
    }
}
