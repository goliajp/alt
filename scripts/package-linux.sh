#!/bin/sh
# Build the Linux x86_64 internal package in a manylinux2014 container, whose
# glibc is 2.17: the package then runs with glibc 2.17 or newer, on Linux 3.2
# or newer, as the Rust standard library does. package-internal.py refuses an
# executable that needs a newer glibc, wherever it is built.
#
#   scripts/package-linux.sh /absolute/path/to/alt-internal.tar.gz
#
# The Rust toolchain is the one of this host unless ALT_RUST_TOOLCHAIN names
# another; it, the crates and the build are kept in ALT_PACKAGE_CACHE
# (default ~/.cache/alt-linux-package) between builds.
set -eu
[ "$#" -eq 1 ] || { echo 'usage: scripts/package-linux.sh <new .tar.gz path>' >&2; exit 2; }
case $1 in /*) ;; *) echo 'package-linux: the output path must be absolute' >&2; exit 2 ;; esac
root=$(cd "$(dirname "$0")/.." && pwd)
out_dir=$(dirname "$1")
name=$(basename "$1")
[ -d "$out_dir" ] || { echo "package-linux: no directory $out_dir" >&2; exit 2; }
image=${ALT_LINUX_PACKAGE_IMAGE:-quay.io/pypa/manylinux2014_x86_64:latest}
toolchain=${ALT_RUST_TOOLCHAIN:-$(rustc --version | cut -d' ' -f2)}
cache=${ALT_PACKAGE_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/alt-linux-package}
mkdir -p "$cache"
docker pull --quiet "$image" >/dev/null
docker image inspect "$image" --format 'build image: {{.Id}} {{json .RepoDigests}}' >&2
echo "rust toolchain: $toolchain" >&2
docker run --rm --user "$(id -u):$(id -g)" \
    -v "$root":/src:ro -v "$cache":/cache -v "$out_dir":/out \
    -e HOME=/cache/home -e RUSTUP_HOME=/cache/rustup -e CARGO_HOME=/cache/cargo \
    -e CARGO_TARGET_DIR=/cache/target -e TOOLCHAIN="$toolchain" -e NAME="$name" \
    -w /src "$image" sh -euc '
        mkdir -p "$HOME"
        PATH=$CARGO_HOME/bin:$PATH
        if ! [ -x "$CARGO_HOME/bin/rustup" ]; then
            curl --proto =https --tlsv1.2 -sSf https://sh.rustup.rs |
                sh -s -- -y --profile minimal --default-toolchain none --no-modify-path >&2
        fi
        rustup toolchain install --profile minimal "$TOOLCHAIN" >&2
        rustup default "$TOOLCHAIN" >&2
        ldd --version | head -1 >&2
        /opt/python/cp312-cp312/bin/python3 scripts/package-internal.py --output "/out/$NAME"
    '
