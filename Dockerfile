# syntax=docker/dockerfile:1.7
# Harmonia backend image. Multi-arch friendly (amd64 + arm64).

FROM rust:1.95-bookworm AS builder
WORKDIR /src

# Build with Cargo registry and target caches so rebuilds are fast.
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p harmonia-backend \
    && cp /src/target/release/harmonia-backend /usr/local/bin/harmonia-backend

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system --gid 10001 harmonia \
    && useradd --system --uid 10001 --gid harmonia --home-dir /data --shell /usr/sbin/nologin harmonia \
    && mkdir -p /data \
    && chown harmonia:harmonia /data \
    && chmod 700 /data

COPY --from=builder /usr/local/bin/harmonia-backend /usr/local/bin/harmonia-backend

ENV BIND_ADDR=0.0.0.0:8787 \
    DATABASE_URL=sqlite:///data/harmonia.db \
    RUST_LOG=harmonia_backend=info,warn

USER 10001:10001
WORKDIR /data
VOLUME ["/data"]
EXPOSE 8787

HEALTHCHECK --interval=30s --timeout=5s --start-period=15s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8787/healthz || exit 1

ENTRYPOINT ["/usr/local/bin/harmonia-backend"]
