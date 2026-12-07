#!/usr/bin/env bash
# Runs a command in a tooling image with the repository mounted at /workspace.
set -euo pipefail

image="${1:?usage: run-tooling.sh <image> <command> [args...]}"
shift

mkdir -p .cache/cargo/git .cache/cargo/registry .cache/home .cache/npm

run=(
  docker run --rm --init
  --user "$(id -u):$(id -g)"
  --volume "${PWD}:/workspace"
  --workdir /workspace
  --env HOME=/workspace/.cache/home
  # Debugging switches pass through when set. Other host Rust variables, such
  # as CARGO_HOME or RUSTUP_TOOLCHAIN, would point at host paths and toolchains.
  --env RUST_BACKTRACE
  --env RUST_LOG
)
# Publishing credentials reach only the release image, never the dependencies'
# build scripts and proc macros the other images run. They pass through when
# set: registry tokens, the RustRover plugin's signing key, which its Gradle
# plugin reads itself, and the GitHub Actions variables trusted publishing reads.
if [[ "${image}" == kaalang-release ]]; then
  run+=(
    --env CARGO_REGISTRY_TOKEN
    --env OVSX_PAT
    --env PUBLISH_TOKEN
    --env CERTIFICATE_CHAIN
    --env PRIVATE_KEY
    --env PRIVATE_KEY_PASSWORD
    --env GITHUB_ACTIONS
    --env ACTIONS_ID_TOKEN_REQUEST_URL
    --env ACTIONS_ID_TOKEN_REQUEST_TOKEN
  )
fi
# A server publishes its port on the loopback interface only.
if [[ -n "${TOOLING_PORT:-}" ]]; then
  run+=(--publish "127.0.0.1:${TOOLING_PORT}:${TOOLING_PORT}")
fi
if [[ -t 0 && -t 1 ]]; then
  run+=(--interactive --tty)
fi

"${run[@]}" "${image}" mise exec -- "$@"
