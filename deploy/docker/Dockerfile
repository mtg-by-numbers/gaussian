# The gaussian demo image: gx-web serving the reference browser client.
#
#   docker build -f deploy/docker/Dockerfile -t gaussian .
#   docker compose -f deploy/docker/compose.yaml up --build
#
# Three stages:
#   server  builds gx-web with the repository's release profile (rust-toolchain.toml's Rust, --locked)
#   client  builds the browser client from the sister project at GORGE_REF (pins.toml's
#           [gorge] sha); none of its files are kept in this repository
#   final   a small pinned base, a non-root user, the binary, the built client, the entrypoint
#
# Card data is never baked in: entrypoint.sh fetches the pinned release into the
# /gaussian/.cards volume on first start (tools/cards/fetch.sh, checksum verified).
# Docs: docs/hld/20-container-image.md.

ARG RUST_IMAGE=rust:1.98.0-bookworm@sha256:82150a52ec202c1b14d7817e14516c392bb7f5cfebd88f1ed531cb37ebd39922
ARG NODE_IMAGE=node:24.11.1-bookworm-slim@sha256:48abc13a19400ca3985071e287bd405a1d99306770eb81d61202fb6b65cf0b57
ARG BASE_IMAGE=debian:bookworm-20251020-slim@sha256:78d2f66e0fec9e5a39fb2c72ea5e052b548df75602b5215ed01a17171529f706

FROM ${RUST_IMAGE} AS server
# The image carries the pinned toolchain; naming it stops rustup fetching the
# components rust-toolchain.toml lists (clippy, rustfmt) that a build never uses.
ENV RUSTUP_TOOLCHAIN=1.98.0 CARGO_TERM_COLOR=never
# The binary reads the card release at <manifest dir>/../../.cards/oracle-grammar,
# a path fixed at build time, so the tree is built, and run, at /gaussian.
WORKDIR /gaussian
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY alloc alloc
COPY crates crates
# The byte layouts and event kinds are generated at build time by python3 from these.
COPY tools/gen tools/gen
COPY docs/hld/layouts docs/hld/layouts
COPY docs/hld/spec docs/hld/spec
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/gaussian/target \
    cargo build --release --locked -p gx-web --bin gx-web \
 && install -D target/release/gx-web /out/gx-web

FROM ${NODE_IMAGE} AS client
# The pinned commit of the sister project whose web/ is the browser client.
ARG GORGE_REF=28d54c578e2addac839f9cc5b159087290a9160e
ADD https://codeload.github.com/adams-shaun/gorge/tar.gz/${GORGE_REF} /tmp/gorge.tar.gz
WORKDIR /src
# vite.config.ts writes the bundle to ../server/gorged/webdist.
RUN tar -xzf /tmp/gorge.tar.gz --strip-components=1 --wildcards '*/web' \
 && mkdir -p server/gorged \
 && cd web \
 && npm ci --no-audit --no-fund \
 && npm run build

FROM ${BASE_IMAGE} AS final
# curl and ca-certificates: tools/cards/fetch.sh downloads the card release over HTTPS.
RUN apt-get update \
 && apt-get install -y --no-install-recommends curl ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && groupadd --gid 10001 gaussian \
 && useradd --uid 10001 --gid 10001 --no-create-home --shell /usr/sbin/nologin gaussian \
 && mkdir -p /gaussian/.cards /app/web \
 && chown 10001:10001 /gaussian/.cards
COPY --from=server /out/gx-web /usr/local/bin/gx-web
COPY --from=client /src/server/gorged/webdist/ /app/web/
# What fetch.sh reads to find the pin; ogram.rs also makes crates/gx-front/ exist,
# which the binary's compiled-in card path passes through.
COPY crates/gx-front/src/ogram.rs /gaussian/crates/gx-front/src/ogram.rs
COPY tools/spike/pins.toml /gaussian/tools/spike/pins.toml
COPY tools/cards/fetch.sh /gaussian/tools/cards/fetch.sh
COPY deploy/docker/entrypoint.sh /usr/local/bin/entrypoint.sh
ENV HOME=/tmp GX_CARD_DATA=/gaussian/.cards/store
USER 10001:10001
VOLUME ["/gaussian/.cards"]
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=600s --retries=3 \
  CMD curl -fsS -o /dev/null http://127.0.0.1:8080/api/capabilities || exit 1
ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
CMD ["gx-web", "--listen", "0.0.0.0:8080", "--web", "/app/web"]
