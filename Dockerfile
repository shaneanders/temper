# Temper's web server. Build with `just image`.
FROM rust:1-slim-trixie AS build
RUN apt-get update \
    && apt-get install -y --no-install-recommends libsqlite3-dev pkg-config
WORKDIR /src
# rust-toolchain.toml is left out, or rustup would download a second toolchain.
COPY Cargo.toml Cargo.lock ./
COPY .cargo .cargo
COPY crates crates
RUN cargo build --release --locked -p temper-web

FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends libsqlite3-0 \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/temper-web /usr/local/bin/temper-web
# A new named volume copies this folder's owner; a bind mount keeps its own.
RUN install -d -o 1000 -g 1000 /data
USER 1000:1000
VOLUME /data
EXPOSE 8080
CMD ["temper-web"]
