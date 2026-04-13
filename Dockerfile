# syntax=docker/dockerfile:1.7
#
# Self-contained build of game-designer + its two MCP servers + the wasm runtime.
# The resulting image gives a consumer a single command:
#
#   docker run --rm -it \
#     -e ANTHROPIC_API_KEY -e GEMINI_API_KEY \
#     -v "$PWD/dist:/out" \
#     ghcr.io/andrewkrug/game-designer \
#     run --prompt "A side-scroller about..." --out /out
#
# The runtime.wasm + index.html are bundled, so the designer produces a
# ready-to-serve /out directory with no host toolchain required.

# ---------------------------------------------------------------------------
# Stage 1 — build
# ---------------------------------------------------------------------------
FROM rust:1.84-bookworm AS builder

# System deps for OpenSSL / reqwest-native-tls, tar/gzip, git.
RUN apt-get update && apt-get install -y --no-install-recommends \
        pkg-config libssl-dev ca-certificates git \
    && rm -rf /var/lib/apt/lists/*

# Add the wasm target (rustup is already installed in the rust:bookworm image).
RUN rustup target add wasm32-unknown-unknown

WORKDIR /src

# --- Build the two MCP servers from their public repos ---------------------
# Pin with a build-arg if you want reproducible builds.
ARG SPRITE_REPO=https://github.com/andrewkrug/sprite-generator.git
ARG SPRITE_REF=main
ARG MUSIC_REPO=https://github.com/andrewkrug/8bit-music-generator.git
ARG MUSIC_REF=main

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    git clone --depth 1 --branch "${SPRITE_REF}" "${SPRITE_REPO}" sprite-generator \
 && git clone --depth 1 --branch "${MUSIC_REF}"  "${MUSIC_REPO}"  8bit-music-generator \
 && cargo build --release --manifest-path sprite-generator/Cargo.toml \
 && cargo build --release --manifest-path 8bit-music-generator/Cargo.toml

# --- Build the designer workspace (native + wasm runtime) ------------------
# Copy in this repo last so MCP builds stay cached across designer-source
# edits.
COPY Cargo.toml Cargo.lock* ./
COPY crates ./crates
COPY templates ./templates

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/src/target \
    cargo build --release -p game-designer \
 && cargo build --release -p game-runtime --target wasm32-unknown-unknown \
 && mkdir -p /out/bin /out/runtime \
 && cp target/release/game-designer /out/bin/ \
 && cp target/wasm32-unknown-unknown/release/game-runtime.wasm /out/runtime/runtime.wasm \
 && cp sprite-generator/target/release/sprite-generator /out/bin/ \
 && cp 8bit-music-generator/target/release/music-generator /out/bin/ \
 && cp templates/index.html /out/runtime/index.html

# ---------------------------------------------------------------------------
# Stage 2 — runtime image (slim)
# ---------------------------------------------------------------------------
FROM debian:bookworm-slim AS runtime

RUN apt-get update && apt-get install -y --no-install-recommends \
        ca-certificates libssl3 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd -m -u 1000 gamedev

# Binaries + prebuilt wasm runtime baked in.
COPY --from=builder /out/bin/game-designer       /usr/local/bin/game-designer
COPY --from=builder /out/bin/sprite-generator    /usr/local/bin/sprite-generator
COPY --from=builder /out/bin/music-generator     /usr/local/bin/music-generator
COPY --from=builder /out/runtime/runtime.wasm    /opt/game-designer/runtime.wasm
COPY --from=builder /out/runtime/index.html      /opt/game-designer/index.html

# When the designer writes dist/, it expects runtime.wasm at a path relative
# to its CWD. We ship the prebuilt wasm at a fixed location and surface it
# via an env var the designer can consult.
ENV GAME_RUNTIME_WASM=/opt/game-designer/runtime.wasm \
    GAME_RUNTIME_INDEX=/opt/game-designer/index.html \
    SPRITE_GENERATOR_BIN=/usr/local/bin/sprite-generator \
    MUSIC_GENERATOR_BIN=/usr/local/bin/music-generator \
    RUST_LOG=info

USER gamedev
WORKDIR /work

ENTRYPOINT ["/usr/local/bin/game-designer"]
CMD ["--help"]
