# Stage 1: Build React + TypeScript + Shaka Player SPA (unified with CI: Node 22 + npm ci + package-lock.json, GFR-014)
FROM node:22-bookworm-slim AS web-builder
WORKDIR /web
COPY apps/web/package.json apps/web/package-lock.json ./
RUN npm ci
COPY apps/web ./
RUN npm run build

# Stage 2: Build Rust smart-media-player server
FROM debian:bookworm-slim AS rust-builder
ARG APT_MIRROR=mirrors.aliyun.com
ARG RUSTUP_DIST_SERVER=https://rsproxy.cn
ARG RUSTUP_UPDATE_ROOT=https://rsproxy.cn/rustup
ARG RUSTUP_INIT_URL=https://rsproxy.cn/rustup-init.sh
ARG CARGO_MIRROR=
WORKDIR /src
ENV CARGO_BUILD_JOBS=2 \
    RUSTUP_DIST_SERVER=${RUSTUP_DIST_SERVER} \
    RUSTUP_UPDATE_ROOT=${RUSTUP_UPDATE_ROOT} \
    PATH="/root/.cargo/bin:${PATH}"
RUN sed -i "s|deb.debian.org|${APT_MIRROR}|g" /etc/apt/sources.list.d/debian.sources 2>/dev/null || true \
    && apt-get update \
    && apt-get install -y --no-install-recommends build-essential pkg-config ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && curl --proto '=https' --tlsv1.2 -sSf "${RUSTUP_INIT_URL}" | sh -s -- -y --profile minimal --default-toolchain 1.91.1 \
    && if [ "${CARGO_MIRROR}" = "rsproxy-sparse" ]; then \
         mkdir -p /root/.cargo && printf '[source.crates-io]\nreplace-with = "rsproxy-sparse"\n[source.rsproxy-sparse]\nregistry = "sparse+https://rsproxy.cn/index/"\n' > /root/.cargo/config.toml; \
       fi
COPY rust-toolchain.toml Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN --mount=type=cache,target=/root/.cargo/registry \
    --mount=type=cache,target=/root/.cargo/git \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked --bin smp-server \
    && mkdir -p /out && cp /src/target/release/smp-server /out/smp-server

# Stage 3: Minimal non-root runtime
FROM debian:bookworm-slim AS runtime
ARG APT_MIRROR=mirrors.aliyun.com
RUN sed -i "s|deb.debian.org|${APT_MIRROR}|g" /etc/apt/sources.list.d/debian.sources 2>/dev/null || true \
    && apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl libx264-164 smbclient \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd -g 10001 smp && useradd -u 10001 -g smp -m -s /usr/sbin/nologin smp \
    && mkdir -p /app/data /app/config /app/logs /app/web /app/cache/transcode /app/extensions /app/media \
    && chown -R smp:smp /app

WORKDIR /app
COPY --from=rust-builder /out/smp-server /usr/local/bin/smp-server
COPY --chown=smp:smp --from=web-builder /web/dist /app/web

USER smp
EXPOSE 8080

ENV SMP_BIND_ADDR=0.0.0.0:8080 \
    SMP_DATA_DIR=/app/data \
    SMP_CONFIG_DIR=/app/config \
    SMP_STATIC_DIR=/app/web \
    SMP_TRANSCODE_DIR=/app/cache/transcode \
    SMP_TRANSCODER_URL=http://smart-media-transcoder:8081 \
    RUST_LOG=info

HEALTHCHECK --interval=15s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8080/api/v1/health || exit 1

ENTRYPOINT ["/usr/local/bin/smp-server"]
