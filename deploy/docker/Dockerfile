# Image of an S-Cart site: one binary for the web server, the queue worker, the scheduler and every command.
#
#   docker build -t s-cart:local -f deploy/docker/Dockerfile .        (from the root of the repository)
#
# The base images follow the branches their authors still patch; `docker build --pull` brings the patches in. Only the Rust
# version is fixed: it is the one of rust-toolchain.toml.
# Build arguments: CARGO_JOBS limits the parallel compilations on a server with little memory.

# --- Stylesheets and scripts of the admin area -----------------------------------------------------------------------
FROM node:24-slim AS assets
WORKDIR /src
COPY package.json package-lock.json ./
# No package runs a script of its own while it is installed (`.npmrc` says the same on developers' machines).
RUN npm ci --ignore-scripts --no-audit --no-fund
COPY tsconfig.json vite.config.ts ./
COPY public public
COPY resources resources
COPY crates crates
# WHY: admin pages of bundled plugins (product-rating) are part of the same bundle.
COPY extensions extensions
RUN npm run build

# --- Binary ----------------------------------------------------------------------------------------------------------
# An older Debian than the one the site runs on, so that the same binary also starts on servers with an older glibc (the
# archive made by deploy/systemd/bundle.sh).
FROM rust:1.100.1-slim-bookworm AS binary
ARG CARGO_JOBS=
WORKDIR /src
COPY Cargo.toml Cargo.lock build.rs ./
COPY database database
COPY extensions extensions
# WHY: the GP247Front template is compiled into the binary by build.rs.
COPY templates templates
COPY src src
COPY crates crates
# Sources unpacked from an archive can be older than the last build, which Cargo would take for "nothing changed" and
# keep the previous version: `touch` makes it compile them again. Dependencies stay in the cache.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,id=s-cart-target,target=/src/target,sharing=locked \
    find . -path ./target -prune -o -type f -exec touch {} + \
    && cargo build --release --locked --package s-cart ${CARGO_JOBS:+--jobs "$CARGO_JOBS"} \
    && cp target/release/s-cart /usr/local/bin/s-cart

# --- What runs -------------------------------------------------------------------------------------------------------
FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install --yes --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --gid 10001 s-cart \
    && useradd --uid 10001 --gid s-cart --no-create-home --home-dir /app --shell /usr/sbin/nologin s-cart
WORKDIR /app
COPY --from=binary /usr/local/bin/s-cart /usr/local/bin/s-cart
COPY public public
COPY --from=assets /src/public/build public/build
COPY resources/views resources/views
# The only two folders the site writes to; each is a volume.
RUN install -d -o s-cart -g s-cart storage public/data
USER 10001:10001
EXPOSE 8000
ENTRYPOINT ["s-cart"]
CMD ["serve"]
