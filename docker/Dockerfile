# syntax=docker/dockerfile:1
FROM rust:1-bookworm AS build
WORKDIR /src
# The mxl-sys crate generates its bindings with bindgen at build time (libclang);
# libmxl itself is not needed to build (feature mxl-not-built) and is loaded at run time.
RUN apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends clang libclang-dev \
 && rm -rf /var/lib/apt/lists/*
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates ./crates
RUN cargo build --release --locked -p arec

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
RUN groupadd --gid 1000 arec \
 && useradd --uid 1000 --gid 1000 --no-create-home --shell /usr/sbin/nologin arec \
 && mkdir -p /config /data/library \
 && chown -R 1000:1000 /config /data
COPY --from=build /src/target/release/arec /usr/local/bin/arec
USER 1000:1000
# WEB_PORT default (decision by Jan, 31 Dec 2026; check against the real port overview)
EXPOSE 8210
ENTRYPOINT ["/usr/local/bin/arec"]
