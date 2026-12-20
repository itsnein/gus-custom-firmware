# syntax=docker/dockerfile:1
# Reproducible standalone Linux builder for libasound_module_pcm_cmsp.so (Debian Bookworm glibc 2.36)

FROM rust:bookworm AS builder

RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential \
      pkg-config \
      libasound2-dev \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /src
COPY Cargo.toml Cargo.lock* ./
COPY src ./src
COPY tests ./tests

RUN cargo test --release && cargo build --release

FROM scratch AS export
COPY --from=builder /src/target/release/libasound_module_pcm_cmsp.so /libasound_module_pcm_cmsp.so
