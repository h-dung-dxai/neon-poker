# Room server image (used by Render; see render.yaml)
FROM rust:1-bookworm AS build
RUN apt-get update && apt-get install -y --no-install-recommends libasound2-dev libssl-dev pkg-config && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY . .
RUN cargo build --release --bin neon-server

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends libasound2 libssl3 && rm -rf /var/lib/apt/lists/*
COPY --from=build /app/target/release/neon-server /usr/local/bin/neon-server
CMD ["neon-server"]
