# syntax=docker/dockerfile:1
# lib·rand web app: one static Rust binary plus ffmpeg, nothing else.
FROM rust:1.100.1-alpine AS build
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY librand/web/static ./librand/web/static
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p librand-server \
    && cp target/release/librand-web /librand-web

FROM scratch
ENV LIBRAND_CONFIG=/config \
    LIBRAND_MEDIA_ROOT=/media \
    LIBRAND_PORT=8765 \
    PUID=568 \
    PGID=568 \
    PATH=/bin
# Static ffmpeg build (ffprobe is not needed: durations are read from ffmpeg itself).
COPY --from=mwader/static-ffmpeg:7.1 /ffmpeg /bin/
COPY --from=build /librand-web /bin/

EXPOSE 8765
VOLUME ["/config"]
HEALTHCHECK --interval=60s --timeout=5s --start-period=20s CMD ["librand-web", "healthcheck"]

# Starts as root to give /config to PUID:PGID, then drops to that user by itself.
ENTRYPOINT ["librand-web"]
