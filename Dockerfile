# Two stages: one compiles, one runs. The image that ships carries the binary
# and the screens, not the Rust toolchain, so it stays small and starts fast.
FROM rust:1-bookworm AS build
WORKDIR /src

# Dependencies first: they change far less often than the code, so a change in
# lib.rs does not rebuild every crate.
COPY backend/Cargo.toml backend/Cargo.lock ./backend/
RUN mkdir -p backend/src \
    && echo 'fn main() {}' > backend/src/main.rs \
    && echo '' > backend/src/lib.rs \
    && cargo build --release --manifest-path backend/Cargo.toml \
    && rm -rf backend/src

COPY backend ./backend
# cargo skips a rebuild when timestamps look older than the cached artefacts.
RUN touch backend/src/main.rs backend/src/lib.rs \
    && cargo build --release --manifest-path backend/Cargo.toml

FROM debian:bookworm-slim AS run
# The binary talks to Postgres over TLS and needs the public root certificates.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*

# Not root: a mistake inside the app should not own the container.
RUN useradd --system --create-home --uid 10001 nonah
WORKDIR /app
# The binary lives apart from the data it serves: a file named /app/backend
# would block the /app/backend/static directory the screens need.
COPY --from=build /src/backend/target/release/backend /usr/local/bin/nonah
# ServeDir reads the screens relative to the working directory.
COPY backend/static /app/backend/static
COPY backend/migrations /app/backend/migrations
USER nonah

# Inside a container the loopback reaches nobody.
ENV BIND_ADDRESS=0.0.0.0
ENV STATIC_DIR=/app/backend/static
ENV PORT=8080
EXPOSE 8080

# Tells the host the app is really answering, not merely running.
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
    CMD curl -fsS "http://127.0.0.1:${PORT}/health" || exit 1

CMD ["/usr/local/bin/nonah"]
