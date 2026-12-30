#!/usr/bin/env bash
set -euo pipefail

cd /opt/aether-signaling

for c in aether-host aether-client aether-client-core aether-win-native aether-android-jni; do
    mkdir -p "crates/$c/src"
    cat > "crates/$c/Cargo.toml" <<EOF
[package]
name = "$c"
version = "0.1.0"
edition = "2021"
EOF
    echo "pub fn stub() {}" > "crates/$c/src/lib.rs"
done

mkdir -p "apps/aether-windows/src-tauri/src"
cat > "apps/aether-windows/src-tauri/Cargo.toml" <<'EOF'
[package]
name = "aether-windows"
version = "0.1.0"
edition = "2021"
EOF
echo "pub fn stub() {}" > "apps/aether-windows/src-tauri/src/lib.rs"

# Ensure swap is active on e2-micro (1GB RAM) during release build
if [ ! -f /swapfile ]; then
    sudo fallocate -l 2G /swapfile
    sudo chmod 600 /swapfile
    sudo mkswap /swapfile
    sudo swapon /swapfile
fi

# Persist a stable HMAC secret so saved QR device_tokens survive restarts
if [ ! -f /etc/aether-signaling.env ]; then
    SECRET=$(head -c 32 /dev/urandom | base64 | tr -d '\n')
    sudo tee /etc/aether-signaling.env > /dev/null <<EOF
AETHER_AUTH_SECRET=${SECRET}
EOF
    sudo chmod 600 /etc/aether-signaling.env
fi

source "$HOME/.cargo/env"
cargo build --release -j 2 -p aether-signaling
sudo install -m 755 target/release/aether-signaling /usr/local/bin/aether-signaling.new
sudo mv -f /usr/local/bin/aether-signaling.new /usr/local/bin/aether-signaling

sudo tee /etc/systemd/system/aether-signaling.service > /dev/null <<'EOF'
[Unit]
Description=Aether Signaling & STUN Server
After=network-online.target

[Service]
EnvironmentFile=-/etc/aether-signaling.env
ExecStart=/usr/local/bin/aether-signaling
Environment=RUST_LOG=info
Environment=AETHER_SIGNAL_ADDR=0.0.0.0:8443
Environment=AETHER_STUN_ADDR=0.0.0.0:3478
Environment=AETHER_DEV_MODE=1
Restart=always
RestartSec=3

[Install]
WantedBy=multi-user.target
EOF

sudo systemctl daemon-reload
sudo systemctl enable --now aether-signaling
sudo systemctl restart aether-signaling
sleep 1
sudo systemctl status aether-signaling --no-pager
