# syntax=docker/dockerfile:1

# ---------------------------------------------------------------------------
# CosmicFace — multi-stage image (dependency cache via cargo-chef).
#
# Layer layout: dependencies (recipe.json) are compiled in a separate layer;
# on commits that only change source, not the dependencies, only our own crates
# are rebuilt (~1-2 min).
#
# Data locations:
#   /data/models   → downloaded models/datasets (mount the NAS here)
#   /data          → SQLite catalog and settings (keep on a local volume)
#
# SQLite is not reliable over CIFS/SMB, so the catalog is kept separately.
# ---------------------------------------------------------------------------

# Local toolchain is rustc 1.100.0 → the image must be at least 1.100 too.
# `chef`: cargo-chef is installed once; planner and builder share this layer.
FROM rust:1.100-slim-bookworm AS chef
RUN apt-get update \
    && apt-get install -y --no-install-recommends build-essential pkg-config ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && cargo install --locked cargo-chef
WORKDIR /src

FROM chef AS planner
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /src/recipe.json recipe.json
# Dependencies (locked to Cargo.lock): this layer comes from cache even when
# source changes.
RUN cargo chef cook --release --locked --recipe-path recipe.json
# Sources. The UI files (crates/cf-web/assets/**, fonts included) are embedded
# into the binary via include_str!/include_bytes!; COPY crates is enough.
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release --locked

# Debian 12 (bookworm) pinned version tag.
FROM debian:12-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl gosu \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /src/target/release/cosmicface /usr/local/bin/cosmicface
COPY docker/entrypoint.sh /usr/local/bin/entrypoint.sh

RUN mkdir -p /data/models && chmod +x /usr/local/bin/entrypoint.sh

WORKDIR /data
ENV HOME=/data \
    COSMICFACE_DATA_DIR=/data/models \
    COSMICFACE_DB_PATH=/data/cosmicface.db \
    COSMICFACE_HOST=0.0.0.0 \
    COSMICFACE_PORT=8080 \
    PUID=1000 \
    PGID=1000 \
    RUST_LOG=info,tower_http=warn,sqlx=warn,hyper=warn,reqwest=warn,h2=warn

# `docker stop` / Coolify redeploys send SIGTERM; the binary catches it too
# (see crates/cosmicface/src/main.rs) and shuts down gracefully.
STOPSIGNAL SIGTERM

# The entrypoint starts as root and switches to PUID/PGID (see docker/entrypoint.sh).
EXPOSE 8080
VOLUME ["/data"]

HEALTHCHECK --interval=30s --timeout=3s --start-period=20s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8080/health || exit 1

ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
CMD ["serve"]