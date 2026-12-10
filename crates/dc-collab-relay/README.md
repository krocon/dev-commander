# dc-collab-relay

Self-hostable, zero-knowledge WebSocket relay server for **Dev Commander Live Share**.

> **Owner Policy:** Dev Commander does **not** operate a public default relay server. Teams and individuals who want to collaborate across networks/NAT run their own `dc-collab-relay` instance and configure its `wss://...` address in **Settings > Tools > Live Share Relay**.

## Security Guarantees

- **Zero plaintext visibility:** The relay only routes opaque `EncryptedFrameEnvelope` blobs by `roomId`. Room encryption keys (`#k=...`) and invite tokens (`#t=...`) are exchanged exclusively in the URL `#fragment` of the invite link and are never sent to the relay.
- **End-to-end authentication:** Every inner Live Share message is encrypted with **ChaCha20-Poly1305** (`HKDF-SHA256` per-sender keys, unique nonces, AAD bound to room/sender/target/epoch/sequence, sliding-window replay protection) directly between Host and Guests.
- **Connection spoofing resistance:** The relay tags every forwarded payload with its authenticated `fromConnId`; the host binds each guest's `participantId` to that slot and independently verifies AEAD keys.
- **Built-in DoS hardening:**
  - Frame/message size limit (`--max-frame-bytes`, default `512 KiB`)
  - Max concurrent rooms (`--max-rooms`, default `256`)
  - Max clients per room (`--max-clients`, default `16`)
  - Max global connections (`--max-connections`, default `1024`)
  - Per-connection token-bucket rate limiting (`--rate-limit`, default `120 msg/s`)
  - Idle connection timeout (`--idle-timeout`, default `300s`)
  - Optional pre-shared team token (`--auth-token` / `DC_RELAY_AUTH_TOKEN`)

## Build & Run

```bash
# Build release binary
cargo build -p dc-collab-relay --release

# 1. Local test (loopback only)
./target/release/dc-collab-relay --bind 127.0.0.1:8787

# 2. Native TLS (wss://) with PEM cert and private key
./target/release/dc-collab-relay \
  --bind 0.0.0.0:8443 \
  --tls-cert /etc/ssl/live/relay.example.com/fullchain.pem \
  --tls-key /etc/ssl/live/relay.example.com/privkey.pem \
  --auth-token "your-optional-team-secret"
```

## Reverse Proxy Example (Caddy with Automatic TLS)

```caddyfile
collab-relay.example.com {
    reverse_proxy 127.0.0.1:8787
}
```

Then configure `wss://collab-relay.example.com` in **Settings > Tools > Live Share Relay** in Dev Commander.

## Environment Variables

| Variable | CLI Equivalent | Default |
|---|---|---|
| `DC_RELAY_BIND` | `--bind` | `127.0.0.1:8787` |
| `DC_RELAY_TLS_CERT` | `--tls-cert` | *(disabled)* |
| `DC_RELAY_TLS_KEY` | `--tls-key` | *(disabled)* |
| `DC_RELAY_AUTH_TOKEN` | `--auth-token` | *(none)* |

## Architecture Boundary

- Pure, Tauri-free Rust crate (`crates/dc-collab-relay`).
- Depends only on `dc-core`, `tokio`, `tokio-tungstenite`, `tokio-rustls`, `rustls`, `rustls-pki-types`, `serde`, `serde_json`, `futures-util`, `getrandom`.
