# Stage 1: Build Rust smart-media-transcoder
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
    cargo build --release --locked --bin smp-transcoder \
    && mkdir -p /out && cp /src/target/release/smp-transcoder /out/smp-transcoder

# Stage 2: Runtime with FFmpeg + open-source Intel/AMD VAAPI drivers
FROM debian:bookworm-slim AS runtime
ARG APT_MIRROR=mirrors.aliyun.com
RUN sed -i "s|deb.debian.org|${APT_MIRROR}|g" /etc/apt/sources.list.d/debian.sources 2>/dev/null || true \
    && apt-get update \
    && apt-get install -y --no-install-recommends \
      ca-certificates \
      curl \
      ffmpeg \
      intel-media-va-driver \
      mesa-va-drivers \
      vainfo \
      libva-drm2 \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd -g 10001 smp && useradd -u 10001 -g smp -m -s /usr/sbin/nologin smp \
    && mkdir -p /app/cache/transcode /app/logs \
    && chown -R smp:smp /app

WORKDIR /app
COPY --from=rust-builder /out/smp-transcoder /usr/local/bin/smp-transcoder

USER smp
EXPOSE 8081

ENV SMP_TRANSCODER_BIND=0.0.0.0:8081 \
    SMP_TRANSCODE_DIR=/app/cache/transcode \
    RUST_LOG=info

HEALTHCHECK --interval=15s --timeout=5s --start-period=15s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8081/internal/health || exit 1

ENTRYPOINT ["/usr/local/bin/smp-transcoder"]
