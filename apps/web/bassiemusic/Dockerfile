# Build container
FROM rust:1.100-slim-bookworm AS builder

ARG TARGETARCH

WORKDIR /src

# hadolint ignore=DL3008
RUN apt-get update && \
    apt-get install -y --no-install-recommends curl musl-tools && \
    curl -fsSL https://deb.nodesource.com/setup_26.x -o nodesource_setup.sh && \
    bash nodesource_setup.sh && \
    apt-get install -y --no-install-recommends nodejs && \
    rm -rf /var/lib/apt/lists/*

COPY rust-toolchain.toml .

RUN if [ "$TARGETARCH" = "arm64" ]; then \
        rustup target add aarch64-unknown-linux-musl; \
    else \
        rustup target add x86_64-unknown-linux-musl; \
    fi

COPY . .

RUN if [ "$TARGETARCH" = "arm64" ]; then \
        cargo build --release --target aarch64-unknown-linux-musl --bin bassiemusic && \
        cp target/aarch64-unknown-linux-musl/release/bassiemusic /bassiemusic; \
    else \
        cargo build --release --target x86_64-unknown-linux-musl --bin bassiemusic && \
        cp target/x86_64-unknown-linux-musl/release/bassiemusic /bassiemusic; \
    fi

# Run container
FROM scratch

LABEL org.opencontainers.image.source="https://github.com/bplaat/bron"
LABEL org.opencontainers.image.description="A self-hosted music server for your own music files"
LABEL org.opencontainers.image.licenses=MIT

COPY --from=builder /bassiemusic /app/bassiemusic

WORKDIR /app

EXPOSE 8080

VOLUME ["/data", "/music"]

ENV DATA_PATH=/data
ENV MUSIC_PATH=/music

ENTRYPOINT ["/app/bassiemusic"]
