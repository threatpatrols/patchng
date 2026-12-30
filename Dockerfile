# --- Stage 1: Build static musl binary ---
ARG RUST_VERSION=1.101.0
FROM rust:${RUST_VERSION}-alpine AS builder

RUN apk add --no-cache musl-dev file

WORKDIR /src

# Cache dependency compilation
COPY Cargo.toml Cargo.lock* ./
RUN TARGET="$(rustc -vV | sed -n 's/host: //p')" \
    && mkdir -p src && echo 'fn main() {}' > src/main.rs \
    && RUSTFLAGS="-C target-feature=+crt-static" cargo build --release --target "$TARGET" \
    && rm -rf src

# Build and test actual source
COPY src ./src
COPY tests ./tests
RUN TARGET="$(rustc -vV | sed -n 's/host: //p')" \
    && touch src/main.rs \
    && cargo test --release --target "$TARGET" \
    && RUSTFLAGS="-C target-feature=+crt-static" cargo build --release --target "$TARGET" \
    && cp "/src/target/$TARGET/release/patchng" /patchng \
    && file /patchng \
    && /patchng --version \
    && ls -lh /patchng

# --- Stage 2: Export static artifact ---
FROM scratch
COPY --from=builder /patchng /patchng
