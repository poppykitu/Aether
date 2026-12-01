# Deploying Aether Signaling + STUN on GCP Free Tier (`e2-micro`)

`aether-signaling` is a single ~15MB Rust binary using ~10–20MB RAM, including both:
- **WebSocket Signaling** (`/ws` on TCP `8443`) for Google OAuth verification, device discovery, invite links, and ICE candidate exchange.
- **Built-in STUN Server** (UDP `3478`) for P2P NAT hole punching.

## GCP Firewall Rules
In GCP VPC Firewall, allow:
- `tcp:8443` (Signaling WebSocket, or front with Caddy/Nginx on `443` for `wss://`)
- `udp:3478` (STUN Binding requests)

## Run with Docker Compose
```bash
cd deploy/gcp
GOOGLE_CLIENT_ID="your-google-client-id.apps.googleusercontent.com" docker compose up -d --build
```
