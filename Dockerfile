# syntax=docker/dockerfile:1
# lib-rand web app: one static Rust binary plus ffmpeg, nothing else.
FROM lukemathwalker/cargo-chef:0.1.79-rust-1.100.1-alpine AS chef
RUN apk add --no-cache musl-dev
WORKDIR /src

# The recipe lists the dependencies, and changes only with them.
FROM chef AS recipe
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo chef prepare --recipe-path /recipe.json

# The dependencies are a layer of their own, which a change of our code keeps.
FROM chef AS build
COPY --from=recipe /recipe.json ./
RUN cargo chef cook --release --locked --package librand-server
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release --locked --package librand-server

FROM scratch
ENV LIBRAND_CONFIG=/config \
    LIBRAND_MEDIA_ROOT=/media \
    LIBRAND_PORT=8765 \
    PUID=568 \
    PGID=568 \
    PATH=/bin
# Static ffmpeg build (ffprobe is not needed: durations are read from ffmpeg itself).
COPY --from=mwader/static-ffmpeg:9.1-1 /ffmpeg /bin/
COPY --from=build /src/target/release/librand-web /bin/

EXPOSE 8765
VOLUME ["/config"]
HEALTHCHECK --interval=60s --timeout=5s --start-period=20s CMD ["librand-web", "healthcheck"]

# Starts as root to give /config to PUID:PGID, then drops to that user by itself.
ENTRYPOINT ["librand-web"]
