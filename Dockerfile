# syntax=docker/dockerfile:1
# The images the `just` recipes run in, each under the one it starts from:
#
# - `base`, the setup they share
#   - `rust` builds and tests
#     - `release` adds the RustRover plugin's tools and the publishing tools
#     - `eval` reproduces the evals
#   - `jvm` builds the RustRover plugin
#   - `fmt` formats the sources and type-checks the VS Code extension
#
# Versions live in mise/; the base image tag pins mise itself.
FROM ghcr.io/jdx/mise:2026.12.6-debian AS base

ENV CARGO_HOME=/opt/cargo
ENV RUSTUP_HOME=/opt/rustup
ENV MISE_TRUSTED_CONFIG_PATHS=/workspace
ENV MISE_YES=1
# Tools are baked at build time; a run never installs anything.
ENV MISE_EXEC_AUTO_INSTALL=false
# The Rust CDN is sometimes unstable. rustup times out a stalled read and
# retries with resume; allow it more attempts than the default three.
ENV RUSTUP_MAX_RETRIES=10

WORKDIR /workspace

# Downloaded crates live in the mounted repository so they survive between runs.
RUN mkdir -p /opt/cargo /workspace/.cache/cargo/git /workspace/.cache/cargo/registry \
    && ln -s /workspace/.cache/cargo/git /opt/cargo/git \
    && ln -s /workspace/.cache/cargo/registry /opt/cargo/registry

FROM base AS rust

ENV MISE_ENV=rust,wasm

# Only a linker: no dependency builds C code.
RUN apt-get update \
    && DEBIAN_FRONTEND=noninteractive apt-get install --yes --no-install-recommends gcc libc6-dev \
    && rm -rf /var/lib/apt/lists/*

COPY mise/config.rust.toml mise/config.wasm.toml mise/

# A token lifts GitHub's anonymous rate limit for the wasm-bindgen download.
RUN --mount=type=secret,id=github_token,env=GITHUB_TOKEN mise install \
    && chmod -R a+rwX /opt/cargo /opt/rustup /mise \
    && mise exec -- cargo clippy --version \
    && mise exec -- sh -c 'test -d "$(rustc --print sysroot)/lib/rustlib/src/rust/library"' \
    && mise exec -- wasm-bindgen --version \
    && mise exec -- node --version

FROM base AS jvm

ENV MISE_ENV=jvm

COPY mise/config.jvm.toml mise/

RUN mise install \
    && chmod -R a+rwX /mise \
    && mise exec -- java -version \
    && mise exec -- gradle --version

FROM rust AS release

ENV MISE_ENV=rust,wasm,jvm,release

COPY mise/config.jvm.toml mise/config.release.toml mise/

RUN mise install \
    && chmod -R a+rwX /mise \
    && mise exec -- java -version \
    && mise exec -- gradle --version \
    && mise exec -- vsce --version \
    && mise exec -- ovsx --version

FROM rust AS eval

ENV MISE_ENV=eval

COPY mise/config.eval.toml mise/

# A token lifts GitHub's anonymous rate limit for the Python download.
RUN --mount=type=secret,id=github_token,env=GITHUB_TOKEN mise install \
    && chmod -R a+rwX /opt/cargo /opt/rustup /mise \
    && mise exec -- cargo clippy --version \
    && mise exec -- python3 --version

FROM base AS fmt

ENV MISE_ENV=fmt

COPY mise/config.fmt.toml mise/

# A token lifts GitHub's anonymous rate limit for the ktfmt download.
RUN --mount=type=secret,id=github_token,env=GITHUB_TOKEN mise install \
    && chmod -R a+rwX /opt/cargo /opt/rustup /mise \
    && mise exec -- cargo fmt --version \
    && mise exec -- node --version \
    && mise exec -- prettier --version \
    && mise exec -- ktfmt --version \
    && mise exec -- ruff --version

# Runtime settings, after the installs so changing them reinstalls nothing.
ENV NPM_CONFIG_CACHE=/workspace/.cache/npm
ENV NPM_CONFIG_UPDATE_NOTIFIER=false
