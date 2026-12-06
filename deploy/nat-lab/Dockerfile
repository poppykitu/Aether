FROM rust:1.83-slim AS builder
RUN apt-get update && apt-get install -y --no-install-recommends cmake build-essential pkg-config && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY Cargo.toml Cargo.lock* ./
COPY crates/aether-proto ./crates/aether-proto
COPY crates/aether-nat ./crates/aether-nat
COPY crates/aether-signaling ./crates/aether-signaling

# Stub non-lab workspace members so cargo builds cleanly
RUN mkdir -p crates/aether-host/src crates/aether-client/src crates/aether-win-native/src crates/aether-android-jni/src && \
    echo '[package]\nname="aether-host"\nversion="0.1.0"\nedition="2021"' > crates/aether-host/Cargo.toml && \
    echo 'pub fn stub() {}' > crates/aether-host/src/lib.rs && \
    echo '[package]\nname="aether-client"\nversion="0.1.0"\nedition="2021"' > crates/aether-client/Cargo.toml && \
    echo 'pub fn stub() {}' > crates/aether-client/src/lib.rs && \
    echo '[package]\nname="aether-win-native"\nversion="0.1.0"\nedition="2021"' > crates/aether-win-native/Cargo.toml && \
    echo 'pub fn stub() {}' > crates/aether-win-native/src/lib.rs && \
    echo '[package]\nname="aether-android-jni"\nversion="0.1.0"\nedition="2021"' > crates/aether-android-jni/Cargo.toml && \
    echo 'pub fn stub() {}' > crates/aether-android-jni/src/lib.rs && \
    cargo build --release -p aether-signaling && \
    cargo build --release -p aether-nat --example nat_probe

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates iptables iproute2 conntrack iputils-ping curl && \
    rm -rf /var/lib/apt/lists/*
COPY --from=builder /app/target/release/aether-signaling /usr/local/bin/aether-signaling
COPY --from=builder /app/target/release/examples/nat_probe /usr/local/bin/nat_probe
COPY deploy/nat-lab/nat-router.sh /usr/local/bin/nat-router.sh
RUN chmod +x /usr/local/bin/nat-router.sh
