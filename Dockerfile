FROM rust:1-bookworm AS rust-build
WORKDIR /build/hashtag-alert
COPY Cargo.toml Cargo.lock ./
COPY src/ ./src/
RUN cargo build --locked --release --bin hashtag-alert

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd -g 998 pulselab && useradd -u 998 -g 998 -m pulselab
WORKDIR /opt/pulselab/hashtag-alert
COPY --from=rust-build /build/hashtag-alert/target/release/hashtag-alert /usr/local/bin/hashtag-alert
USER pulselab
CMD ["/usr/local/bin/hashtag-alert"]
