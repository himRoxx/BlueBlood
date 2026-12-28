# syntax=docker/dockerfile:1

FROM debian:bookworm-slim AS blueblood
RUN apt-get update && apt-get install -y --no-install-recommends \
        python3 \
        binutils \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY bbc.py bbc.bb runtime.s build.sh hello.bb md.bb health.bb ./
RUN python3 bbc.py bbc.bb \
    && chmod +x bbc build.sh \
    && ./build.sh hello \
    && ./build.sh md \
    && ./build.sh health

FROM rust:1-bookworm AS render
RUN apt-get update && apt-get install -y --no-install-recommends \
        cmake \
        libclang-dev \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY renderer ./renderer
# BoringSSL is compiled from source; -j keeps the build's memory use bounded.
RUN cargo build --release -j 4 --manifest-path renderer/Cargo.toml

FROM debian:bookworm-slim
# Proves to the MCP Registry that this image belongs to the name in server.json.
LABEL io.modelcontextprotocol.server.name="io.github.himRoxx/blueblood"
RUN apt-get update && apt-get install -y --no-install-recommends \
        ca-certificates \
        curl \
        libgcc-s1 \
        libstdc++6 \
        python3 \
        tzdata \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --create-home --uid 1000 blueblood
WORKDIR /app
COPY --from=blueblood /src/bbc /src/hello /src/md /src/health ./
COPY --from=render /src/renderer/target/release/render ./
COPY get.sh r2 proxy.sh proxies.txt docker-entrypoint.sh mcp_server.py serve.py ./
RUN chmod +x bbc hello md health render get.sh r2 proxy.sh docker-entrypoint.sh \
    && chown -R blueblood:blueblood /app
USER blueblood
ENV PROXY_STATE=/tmp/.proxy_index
ENTRYPOINT ["./docker-entrypoint.sh"]
CMD ["serve"]
