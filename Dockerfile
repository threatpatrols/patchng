# --- Stage 1: Base toolchain & dependency manifests ---
ARG RUST_VERSION=1.101.0
FROM rust:${RUST_VERSION}-alpine AS base

RUN apk add --no-cache musl-dev file

WORKDIR /src
COPY Cargo.toml Cargo.lock* ./

# --- Stage 2: Fast unit + integration test suite (dev profile, no LTO) ---
FROM base AS tester

COPY src ./src
COPY tests ./tests
RUN TARGET="$(rustc -vV | sed -n 's/host: //p')" \
    && cargo test --target "$TARGET" \
    && touch /tmp/.tests-passed

# --- Stage 3: Build static musl release binary (single LTO pass) ---
FROM base AS builder

# Cache release dependency compilation with matching RUSTFLAGS
RUN TARGET="$(rustc -vV | sed -n 's/host: //p')" \
    && mkdir -p src && echo 'fn main() {}' > src/main.rs \
    && RUSTFLAGS="-C target-feature=+crt-static" cargo build --release --target "$TARGET" \
    && rm -rf src

# Build actual source after tests pass
COPY src ./src
COPY --from=tester /tmp/.tests-passed /tmp/.tests-passed
RUN TARGET="$(rustc -vV | sed -n 's/host: //p')" \
    && touch src/main.rs \
    && RUSTFLAGS="-C target-feature=+crt-static" cargo build --release --target "$TARGET" \
    && cp "/src/target/$TARGET/release/patchng" /patchng \
    && file /patchng \
    && /patchng --version \
    && ls -lh /patchng

# --- Stage 4: Export static artifact ---
FROM scratch
COPY --from=builder /patchng /patchng
