# syntax=docker/dockerfile:1.7
FROM rust:1.100-bookworm AS build
WORKDIR /app
COPY Cargo.toml Cargo.lock build.rs ./
COPY .cargo ./.cargo
COPY src ./src
COPY database ./database
COPY docs ./docs
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked && cp target/release/everyday /usr/local/bin/everyday

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home-dir /app everyday
WORKDIR /app
COPY --from=build /usr/local/bin/everyday /app/everyday
COPY --chown=everyday:everyday storage ./storage
ENV APP_ENV=production APP_DEBUG=false SERVER_HOST=0.0.0.0 LOG_CHANNEL=stderr LOG_FORMAT=json \
    SERVER_SHUTDOWN_TIMEOUT=25
USER everyday
EXPOSE 8000
CMD ["sh", "-c", "SERVER_PORT=${PORT:-8000} exec /app/everyday"]
