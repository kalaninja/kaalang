set working-directory := '..'

# List the available recipes.
[default]
list:
    @just --list tooling

# CI builds the images it uses in cached steps of their own and sets SKIP_IMAGE_BUILD.
# Build one tooling image, a target of `Dockerfile`, which says what each holds.
build image:
    @if [ -z "${SKIP_IMAGE_BUILD:-}" ]; then docker build --target {{ image }} --tag kaalang-{{ image }} .; fi
