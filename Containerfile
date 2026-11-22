# OpenScreenTime — the server image: the server, the built console, and the
# agent binary computers download.
#
#   /app/openscreentime-server   server/ (+ rules/), axum + SQLite
#   /app/web                     the console (web/), served via OST_WEB_DIR
#   /app/agent/ost               the agent (agent/ + rules/), served at
#                                /download/ost via OST_AGENT_DIR; built on
#                                Debian bookworm, so it needs glibc 2.34 at
#                                most: Debian 12+, Ubuntu 22.04+
#   /var/lib/openscreentime      the SQLite database (a volume, compose.yaml)
#
# Build from the repo root:  podman build -f Containerfile -t openscreentime-server .

# ---- Rust: server and agent -------------------------------------------------
FROM docker.io/library/rust:1.90-slim-bookworm AS rust
# libssl-dev: webauthn-rs links openssl. SQLite is compiled in by sqlx.
RUN apt-get update && apt-get install -y --no-install-recommends \
        pkg-config libssl-dev ca-certificates \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /build
COPY rules/ rules/
COPY server/ server/
COPY agent/ agent/
# The server embeds deploy/install.sh (the fallback for GET /install.sh).
COPY deploy/install.sh deploy/install.sh
RUN cd server && cargo build --release --locked \
    && install -Dm755 target/release/openscreentime-server /out/openscreentime-server
RUN cd agent && cargo build --release --locked \
    && install -Dm755 target/release/ost /out/agent/ost \
    && cd /out/agent && sha256sum ost > ost.sha256

# ---- The console ------------------------------------------------------------
FROM docker.io/oven/bun:1 AS web
WORKDIR /build/web
# The console draws its icons from brand/icons, and its tests (type-checked
# by `tsc -b`) read the rules crate's shared vectors.
COPY brand/icons/ /build/brand/icons/
COPY rules/tests/ /build/rules/tests/
COPY web/ .
RUN bun install --frozen-lockfile && bun run build

# ---- Runtime ----------------------------------------------------------------
FROM docker.io/library/debian:bookworm-slim
# libssl3 for the server; sqlite3 for deploy/backup.sh's online `.backup`.
RUN apt-get update && apt-get install -y --no-install-recommends \
        ca-certificates libssl3 sqlite3 \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --gid 10001 openscreentime \
    && useradd --uid 10001 --gid openscreentime --no-create-home --shell /usr/sbin/nologin openscreentime \
    && install -d -o openscreentime -g openscreentime /var/lib/openscreentime
COPY --from=rust /out/openscreentime-server /app/openscreentime-server
COPY --from=rust /out/agent/ /app/agent/
COPY --from=web /build/web/dist/ /app/web/

ENV OST_WEB_DIR=/app/web \
    OST_AGENT_DIR=/app/agent \
    OST_DB=/var/lib/openscreentime/ost.db \
    BIND_ADDR=0.0.0.0:8080
USER openscreentime:openscreentime
WORKDIR /app
VOLUME /var/lib/openscreentime
EXPOSE 8080
# The server shuts down cleanly on Ctrl-C (SIGINT); stop sends that.
STOPSIGNAL SIGINT
ENTRYPOINT ["/app/openscreentime-server"]
