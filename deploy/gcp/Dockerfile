FROM rust:1-slim-bookworm AS builder
ENV CMAKE_POLICY_VERSION_MINIMUM=3.5
RUN apt-get update && apt-get install -y --no-install-recommends cmake build-essential pkg-config libopus-dev && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY Cargo.toml Cargo.lock* ./
COPY crates/aether-proto ./crates/aether-proto
COPY crates/aether-nat ./crates/aether-nat
COPY crates/aether-signaling ./crates/aether-signaling

# Stub non-signaling workspace members so cargo builds aether-signaling cleanly
RUN mkdir -p crates/aether-host/src crates/aether-client/src crates/aether-client-core/src crates/aether-win-native/src crates/aether-android-jni/src apps/aether-windows/src-tauri/src && \
    printf '[package]\nname="aether-host"\nversion="0.1.0"\nedition="2021"\n' > crates/aether-host/Cargo.toml && \
    echo 'pub fn stub() {}' > crates/aether-host/src/lib.rs && \
    printf '[package]\nname="aether-client"\nversion="0.1.0"\nedition="2021"\n' > crates/aether-client/Cargo.toml && \
    echo 'pub fn stub() {}' > crates/aether-client/src/lib.rs && \
    printf '[package]\nname="aether-client-core"\nversion="0.1.0"\nedition="2021"\n' > crates/aether-client-core/Cargo.toml && \
    echo 'pub fn stub() {}' > crates/aether-client-core/src/lib.rs && \
    printf '[package]\nname="aether-win-native"\nversion="0.1.0"\nedition="2021"\n' > crates/aether-win-native/Cargo.toml && \
    echo 'pub fn stub() {}' > crates/aether-win-native/src/lib.rs && \
    printf '[package]\nname="aether-android-jni"\nversion="0.1.0"\nedition="2021"\n' > crates/aether-android-jni/Cargo.toml && \
    echo 'pub fn stub() {}' > crates/aether-android-jni/src/lib.rs && \
    printf '[package]\nname="aether-windows"\nversion="0.1.0"\nedition="2021"\n' > apps/aether-windows/src-tauri/Cargo.toml && \
    echo 'pub fn stub() {}' > apps/aether-windows/src-tauri/src/lib.rs && \
    cargo build --release -p aether-signaling

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates libopus0 && rm -rf /var/lib/apt/lists/*
COPY --from=builder /app/target/release/aether-signaling /usr/local/bin/aether-signaling
ENV PORT=8080
EXPOSE 8080
CMD ["aether-signaling"]
