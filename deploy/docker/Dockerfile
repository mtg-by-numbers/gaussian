# The gaussian demo image: gx-web serving the reference web client, restyled.
#
#   docker build -f deploy/docker/Dockerfile -t gaussian .
#   docker compose -f deploy/docker/compose.yaml up --build
#
# Three stages:
#   server  builds gx-web with the repository's release profile (rust-toolchain.toml's Rust, --locked)
#   client  builds the reference project's web client at GORGE_REF (tools/spike/pins.toml's
#           [gorge] sha) with gaussian's overlay (deploy/client/overlay) copied over it;
#           tools/web/client.sh does the same outside Docker
#   final   a small pinned base, a non-root user, the binary, the built client, the entrypoint
#
# Card data is never baked in: entrypoint.sh fetches the pinned release into the
# /gaussian/.cards volume on first start (tools/cards/fetch.sh, checksum verified).
# The card data set (carddb) is read, read only, from /carddb when it is mounted there
# (GX_CARDDB); saved decks are kept in the /data volume (GX_DATA).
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
# The commit the image is built from: a game record names it as its engine build
# (docs/hld/18-production-service.md, "Version pins"). Without it: "unpinned".
ARG GX_BUILD_ID=
ENV GX_BUILD_ID=${GX_BUILD_ID}
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/gaussian/target \
    cargo build --release --locked -p gx-web --bin gx-web \
 && install -D target/release/gx-web /out/gx-web

FROM ${NODE_IMAGE} AS client
# The pinned commit of the reference project whose web/ is the browser client.
ARG GORGE_REF=28d54c578e2addac839f9cc5b159087290a9160e
ADD https://codeload.github.com/adams-shaun/gorge/tar.gz/${GORGE_REF} /tmp/gorge.tar.gz
WORKDIR /src
RUN tar -xzf /tmp/gorge.tar.gz --strip-components=1 --wildcards '*/web' \
 && rm /tmp/gorge.tar.gz \
 && mkdir -p server/gorged
# The overlay replaces only the files replaced.sha256 names, and only while the
# pinned originals are the ones it was written against; then the client's own build
# (vite.config.ts writes the bundle to ../server/gorged/webdist).
COPY deploy/client/replaced.sha256 /src/replaced.sha256
RUN cd web && sha256sum -c /src/replaced.sha256
COPY deploy/client/overlay/ web/
RUN cd web \
 && npm ci --ignore-scripts --no-audit --no-fund \
 && npm run build

FROM ${BASE_IMAGE} AS final
# curl and ca-certificates: tools/cards/fetch.sh downloads the card release over HTTPS;
# python3: it rebuilds the release's schema file with tools/cards/schema.py (standard library only).
RUN apt-get update \
 && apt-get install -y --no-install-recommends curl ca-certificates python3 \
 && rm -rf /var/lib/apt/lists/* \
 && groupadd --gid 10001 gaussian \
 && useradd --uid 10001 --gid 10001 --no-create-home --shell /usr/sbin/nologin gaussian \
 && mkdir -p /gaussian/.cards /app/web /data \
 && chown 10001:10001 /gaussian/.cards /data
COPY --from=server /out/gx-web /usr/local/bin/gx-web
COPY --from=client /src/server/gorged/webdist/ /app/web/
# The client is the reference project's (Apache-2.0); its notice travels with it.
COPY NOTICE LICENSE /usr/share/doc/gaussian/
# What fetch.sh reads to find the pin; ogram.rs also makes crates/gx-front/ exist,
# which the binary's compiled-in card path passes through.
COPY crates/gx-front/src/ogram.rs /gaussian/crates/gx-front/src/ogram.rs
COPY tools/spike/pins.toml /gaussian/tools/spike/pins.toml
COPY tools/cards/fetch.sh tools/cards/schema.py /gaussian/tools/cards/
COPY deploy/docker/entrypoint.sh /usr/local/bin/entrypoint.sh
ENV HOME=/tmp GX_ORACLE_DIR=/gaussian/.cards/store GX_CARDDB=/carddb GX_DATA=/data
USER 10001:10001
VOLUME ["/gaussian/.cards", "/data"]
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=600s --retries=3 \
  CMD curl -fsS -o /dev/null http://127.0.0.1:8080/api/capabilities || exit 1
ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
CMD ["gx-web", "--listen", "0.0.0.0:8080", "--web", "/app/web"]
