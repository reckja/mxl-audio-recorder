# syntax=docker/dockerfile:1
# Web UI: package files first, so the npm layer is cached while only sources change.
FROM node:22-bookworm-slim AS web
WORKDIR /web
COPY web/package.json web/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY web/ ./
RUN npm run build

# MediaMTX (MIT) for the built-in monitoring server (SPECIFICATION.md 8.1.2). Pinned, checked.
# The build image already has curl, ca-certificates and sha256sum.
FROM rust:1-bookworm AS mediamtx
ARG TARGETARCH=amd64
ARG MEDIAMTX_VERSION=v1.20.1
ARG MEDIAMTX_SHA256_AMD64=81b143f55a5d23d4a8c028d52869c14ea4a59919900528698fcc97a747fd69c6
ARG MEDIAMTX_SHA256_ARM64=d1689f0bfefb1864e5ed3dcc8495eb2d7ec0a654f90bf3cd48980cb3bd08718a
RUN set -eu; \
    case "$TARGETARCH" in amd64) sum=$MEDIAMTX_SHA256_AMD64 ;; arm64) sum=$MEDIAMTX_SHA256_ARM64 ;; *) exit 1 ;; esac; \
    curl -fsSL -o /tmp/m.tgz "https://github.com/bluenviron/mediamtx/releases/download/${MEDIAMTX_VERSION}/mediamtx_${MEDIAMTX_VERSION}_linux_${TARGETARCH}.tar.gz"; \
    echo "$sum  /tmp/m.tgz" | sha256sum -c; \
    mkdir /opt/mediamtx && tar xzf /tmp/m.tgz -C /opt/mediamtx mediamtx LICENSE && rm /tmp/m.tgz

FROM rust:1-bookworm AS build
WORKDIR /src
# The mxl-sys crate generates its bindings with bindgen at build time (libclang);
# libmxl itself is not needed to build (feature mxl-not-built) and is loaded at run time.
# cmake: the opusic-sys crate builds libopus (BSD-3-Clause) from its bundled source and links
# it statically, so the runtime image needs no libopus.
RUN apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends clang libclang-dev cmake \
 && rm -rf /var/lib/apt/lists/*
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates ./crates
RUN cargo build --release --locked -p arec \
 && install -D -m 0644 "$(ls -d /usr/local/cargo/registry/src/*/opusic-sys-*/opus | head -1)/COPYING" \
        /usr/local/share/doc/libopus/COPYING

FROM debian:bookworm-slim
ARG VERSION=0.0.0
ARG REVISION=unknown
ARG CREATED=unknown
LABEL org.opencontainers.image.title="arec" \
      org.opencontainers.image.description="aRec - MXL multitrack recorder/player" \
      org.opencontainers.image.source="https://github.com/reckja/mxl-audio-recorder" \
      org.opencontainers.image.licenses="MIT" \
      org.opencontainers.image.version="${VERSION}" \
      org.opencontainers.image.revision="${REVISION}" \
      org.opencontainers.image.created="${CREATED}" \
      io.dmf.mxl.revision="218ddaa0a08c12ffe75fc475ae65aa3d9eef16d7"
# ca-certificates: the HTTP client (reqwest/rustls) loads a root store when it is built, even
# for plain-HTTP targets; without it the process panics at start.
RUN apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && groupadd --gid 1000 arec \
 && useradd --uid 1000 --gid 1000 --no-create-home --shell /usr/sbin/nologin arec \
 && mkdir -p /config /data/library \
 && chown -R 1000:1000 /config /data
COPY --from=build /src/target/release/arec /usr/local/bin/arec
# The built-in MediaMTX (runs as a child of arec when PREVIEW_PUBLISH_URL is not set) and the
# licence texts of the parts in this image that require them.
COPY --from=mediamtx /opt/mediamtx/mediamtx /usr/local/bin/mediamtx
COPY --from=mediamtx /opt/mediamtx/LICENSE /usr/share/doc/mediamtx/LICENSE
COPY --from=build /usr/local/share/doc/libopus/COPYING /usr/share/doc/libopus/COPYING
# The built UI (single index.html); arec serves it when WEB_ROOT is set (SPECIFICATION.md 12.6).
COPY --from=web /web/dist /app/web
ENV WEB_ROOT=/app/web
USER 1000:1000
# WEB_PORT default (decision by Jan, 31 Dec 2026; check against the real port overview).
# The built-in MediaMTX listens on 127.0.0.1 (RTSP 8974, WHEP 8619) and on UDP 8219 (WebRTC
# audio, MEDIAMTX_ICE_UDP_PORT); the browser must reach the UDP port directly.
EXPOSE 8210
EXPOSE 8219/udp
ENTRYPOINT ["/usr/local/bin/arec"]
