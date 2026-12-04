#!/bin/sh
# Build the Linux x86_64 internal package in a manylinux2014 container, whose
# glibc is 2.17: the package then runs with glibc 2.17 or newer, on Linux 3.2
# or newer, as the Rust standard library does. package-internal.py refuses an
# executable that needs a newer glibc, wherever it is built.
#
#   scripts/package-linux.sh /absolute/path/to/alt-internal.tar.gz
#
# The image is pinned by digest and its identity goes into the manifest. The
# Rust toolchain is the one of this host unless ALT_RUST_TOOLCHAIN names
# another; the container's rustc must report the same commit as the host's.
# The toolchain, the crates and the build are kept in ALT_PACKAGE_CACHE
# (default ~/.cache/alt-linux-package) between builds.
set -eu
[ "$#" -eq 1 ] || { echo 'usage: scripts/package-linux.sh <new .tar.gz path>' >&2; exit 2; }
case $1 in /*) ;; *) echo 'package-linux: the output path must be absolute' >&2; exit 2 ;; esac
root=$(cd "$(dirname "$0")/.." && pwd)
out_dir=$(dirname "$1")
name=$(basename "$1")
[ -d "$out_dir" ] || { echo "package-linux: no directory $out_dir" >&2; exit 2; }
image=${ALT_LINUX_PACKAGE_IMAGE:-quay.io/pypa/manylinux2014_x86_64@sha256:f692870e18898b109597578301d09967789cc5f83d1efaf16bfe2f5c2a995e41}
case $image in *[\"\\{}]*) echo "package-linux: unsupported image reference $image" >&2; exit 2 ;; esac
# rustup-init is downloaded by version and checked against this digest
rustup_version=1.29.3
rustup_sha256=b1c8cb14e30889e7e2999e6b69e62d9e9b9ffc0f4df8180564d306d9680e6c55
toolchain=${ALT_RUST_TOOLCHAIN:-$(rustc --version | cut -d' ' -f2)}
rust_commit=$(rustc ${ALT_RUST_TOOLCHAIN:+"+$ALT_RUST_TOOLCHAIN"} -Vv | sed -n 's/^commit-hash: //p')
[ -n "$rust_commit" ] || { echo 'package-linux: the host rustc reports no commit hash' >&2; exit 1; }
cache=${ALT_PACKAGE_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/alt-linux-package}
mkdir -p "$cache"
docker image inspect "$image" >/dev/null 2>&1 || docker pull --quiet "$image" >/dev/null
build_image=$(docker image inspect "$image" \
    --format '{"reference":"'"$image"'","id":{{json .Id}},"repo_digests":{{json .RepoDigests}}}')
echo "build image: $build_image" >&2
echo "rust toolchain: $toolchain ($rust_commit)" >&2
docker run --rm --user "$(id -u):$(id -g)" \
    -v "$root":/src:ro -v "$cache":/cache -v "$out_dir":/out \
    -e HOME=/cache/home -e RUSTUP_HOME=/cache/rustup -e CARGO_HOME=/cache/cargo \
    -e CARGO_TARGET_DIR=/cache/target -e TOOLCHAIN="$toolchain" -e NAME="$name" \
    -e RUST_COMMIT="$rust_commit" -e ALT_BUILD_IMAGE="$build_image" \
    -e RUSTUP_VERSION="$rustup_version" -e RUSTUP_SHA256="$rustup_sha256" \
    -w /src "$image" sh -euc '
        mkdir -p "$HOME"
        PATH=$CARGO_HOME/bin:$PATH
        # rustup installs a copy of rustup-init, so a cached rustup with
        # another digest is replaced by the checked one
        if ! [ -x "$CARGO_HOME/bin/rustup" ] ||
                ! echo "$RUSTUP_SHA256  $CARGO_HOME/bin/rustup" | sha256sum -c --status -; then
            init=$HOME/rustup-init
            curl --proto =https --tlsv1.2 -sSf -o "$init" \
                "https://static.rust-lang.org/rustup/archive/$RUSTUP_VERSION/x86_64-unknown-linux-gnu/rustup-init"
            echo "$RUSTUP_SHA256  $init" | sha256sum -c - >&2
            chmod +x "$init"
            "$init" -y --profile minimal --default-toolchain none --no-modify-path >&2
            rm -f "${init:?}"
        fi
        rustup set auto-self-update disable >&2
        rustup toolchain install --profile minimal "$TOOLCHAIN" >&2
        rustup default "$TOOLCHAIN" >&2
        got=$(rustc -Vv | sed -n "s/^commit-hash: //p")
        [ "$got" = "$RUST_COMMIT" ] || {
            echo "package-linux: container rustc commit $got is not the host commit $RUST_COMMIT" >&2
            exit 1
        }
        ldd --version | head -1 >&2
        /opt/python/cp312-cp312/bin/python3 scripts/package-internal.py --output "/out/$NAME"
    '
