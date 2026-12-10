#!/bin/sh
# Test gate — the single entrypoint for every test class.
#
# Class    What                                   When to run
#   lint   fmt --check + clippy -D warnings       before every commit
#          + the LLM isolation check
#   unit   per-crate library tests (--lib)        after every change
#   it     integration test binaries              before finishing a feature
#   corpus ignored library/integration tests     at checkpoint exits
#   package internal installer boundaries        after packaging changes
#   all    everything above                       at checkpoint exits
#
# Fast tier = default (non-ignored). Full tier adds the corpus class.
# Every #[ignore] must carry a reason string.
set -eu
cd "$(dirname "$0")/.."

usage() {
    cat <<'EOF'
Usage: scripts/gate.sh <lint|unit|it|corpus|package|all> [options]
  -p, --package NAME   Check one package (default: the entire workspace)
      --workspace      Explicitly check the entire workspace
      --test NAME      Select an integration target (it/corpus, requires -p)
      --filter NAME    Select matching tests (unit/it/corpus, requires -p)
      --exact          Match the full test name (requires --filter)
      --release        Use the release profile
  -h, --help           Show this help

Examples:
  scripts/gate.sh lint -p alt-cli
  scripts/gate.sh it -p alt-cli --test it --filter workspace::
  scripts/gate.sh unit -p alt-refs --filter tests::example --exact

Scoped lint formats and compiles only the selected package; the read-only
LLM isolation policy still checks the whole repository. Unknown arguments
are errors. The package class takes no scope/profile options and does not build
Rust code. Workspace/release checks belong on a remote runner.
Corpus runs ignored library and integration tests; --test restricts it to that
integration target. Filters apply to both kinds when no target is selected.
A corpus run that reaches alt-cli needs ALT_OLD_BIN: an alt built from the
previous release, which its mixed-version tests run against this build.
It also needs ALT_CASEFOLD_DIR: a directory on a file system that takes names
differing in case for one, where its casefold tests run; "it" runs those
tests as well where the variable is set. They make what they bring in TMPDIR,
which is to be where case is told apart. On Linux the directory above
ALT_CASEFOLD_DIR is to be on its file system and tell case apart: the tests
of a directory that folds case within a tree are made there.
A package with an ignored test marked "needs --release" has its corpus run
built with --release.
EOF
}

die() { echo "gate.sh: $*" >&2; exit 2; }
value() {
    [ -n "$2" ] || die "$1 needs a value"
    case "$2" in -*) die "$1 needs a value, got $2" ;; esac
}

[ "$#" -gt 0 ] || { usage >&2; exit 2; }
class=$1
shift
case "$class" in
    -h|--help) [ "$#" -eq 0 ] || die "unexpected arguments after help"; usage; exit 0 ;;
    lint|unit|it|corpus|package|all) ;;
    *) die "unknown class: $class" ;;
esac
package='' scope='' target='' filter='' exact='' release='' help='' excluded=''
while [ "$#" -gt 0 ]; do
    case "$1" in
        -p|--package)
            [ -z "$scope" ] || die "specify --package or --workspace only once"
            value "$1" "${2-}"
            case "$2" in *[!a-zA-Z0-9_-]*) die "--package needs one literal package name" ;; esac
            package=$2; scope=package; shift ;;
        --workspace)
            [ -z "$scope" ] || die "specify --package or --workspace only once"
            scope=workspace ;;
        --test)
            [ -z "$target" ] || die "duplicate --test"
            value "$1" "${2-}"; target=$2; shift ;;
        --filter)
            [ -z "$filter" ] || die "duplicate --filter"
            value "$1" "${2-}"; filter=$2; shift ;;
        --exact) [ -z "$exact" ] || die "duplicate --exact"; exact=1 ;;
        --release) [ -z "$release" ] || die "duplicate --release"; release=1 ;;
        -h|--help) help=1 ;;
        *) die "unknown argument: $1" ;;
    esac
    shift
done
if [ -n "$target$filter" ]; then
    [ -n "$package" ] || die "--test/--filter require --package"
    case "$class" in lint|all) die "--test/--filter are not valid for $class" ;; esac
fi
if [ "$class" = package ] && [ -n "$scope$target$filter$exact$release" ]; then
    die "package does not accept scope, test, filter or profile options"
fi
[ -z "$target" ] || [ "$class" != unit ] || die "--test is not valid for unit"
[ -z "$exact" ] || [ -n "$filter" ] || die "--exact requires --filter"
[ -z "$help" ] || { usage; exit 0; }

# Packages whose tests make the code under test do what no machine does on
# its own, through a feature `hooks` that no manifest asks for. A workspace
# build therefore has none of it, and the binaries the other tests run are
# the ones that ship. A run of one of these packages names the feature; a
# run of the workspace runs them once more by themselves with it, which
# builds nothing but the package and what it depends on.
HOOKED='alt-oplog alt-refs'
hooked() { case " $HOOKED " in *" $1 "*) return 0 ;; esac; return 1; }

# Runs "$@" for each hooked package after a run of the whole workspace.
with_hooks() {
    [ -z "$package" ] || return 0
    for package in $HOOKED; do
        case " $excluded " in *" $package "*) continue ;; esac
        "$@"
    done
    package=''
}

# Build argv without eval or unquoted user input. Keep the scope in one place
# so every class uses the same package selection.
scoped_cargo() {
    command=$1
    shift
    if [ -n "$package" ]; then
        [ "$command" = fmt ] || ! hooked "$package" || set -- --features hooks "$@"
        set -- "$command" --package "$package" "$@"
    elif [ "$command" = fmt ]; then
        set -- "$command" --all "$@"
    else
        set -- "$command" --workspace "$@"
    fi
    cargo "$@"
}

run_clippy() {
    set -- --all-targets
    [ -z "$release" ] || set -- "$@" --release
    scoped_cargo clippy "$@" -- -D warnings
}

run_lint() {
    scoped_cargo fmt --check
    run_clippy
    with_hooks run_clippy
    sh scripts/llm-isolation.sh
}

run_tests() {
    tests_of "$1"
    with_hooks tests_of "$1"
}

tests_of() {
    kind=$1
    if [ "$kind" = unit ]; then
        set -- --lib
    elif [ -n "$target" ]; then
        set -- --test "$target"
    else
        set -- --tests
    fi
    [ -z "$release" ] || set -- "$@" --release
    [ -n "$package" ] || for skipped in $excluded; do set -- "$@" --exclude "$skipped"; done
    set -- "$@" --
    [ "$kind" != corpus ] || set -- "$@" --ignored
    [ -z "$exact" ] || set -- "$@" --exact
    [ -z "$filter" ] || set -- "$@" "$filter"
    scoped_cargo test "$@"
}

# whether this corpus run reaches alt-cli's tests against an older alt
needs_old_bin() {
    case "$package" in ''|alt-cli) ;; *) return 1 ;; esac
    case "$target" in ''|it) ;; *) return 1 ;; esac
    case "$filter" in ''|*mixed_versions*) ;; *) return 1 ;; esac
}

# whether this corpus run reaches alt-cli's tests of a file system that
# takes names differing in case for one
needs_casefold_dir() {
    case "$package" in ''|alt-cli) ;; *) return 1 ;; esac
    case "$target" in ''|it) ;; *) return 1 ;; esac
    case "$filter" in ''|*casefold*) ;; *) return 1 ;; esac
}

# whether the directory $1 takes names differing in case for one; 2 where
# it cannot be written in
folds() {
    tried=$1/.gate-case-tried.$$
    # in a subshell: a redirection that fails ends some shells
    ( : > "$tried" ) 2>/dev/null || return 2
    [ -e "$1/.GATE-CASE-TRIED.$$" ] || { rm -f "$tried"; return 1; }
    rm -f "$tried"
}

# takes the directory ALT_CASEFOLD_DIR names for the casefold tests of the
# class $1
casefold_dir() {
    folds "$ALT_CASEFOLD_DIR" || case $? in
        2) die "$1: cannot write in ALT_CASEFOLD_DIR ($ALT_CASEFOLD_DIR)" ;;
        *) die "$1: ALT_CASEFOLD_DIR ($ALT_CASEFOLD_DIR) is on a file system that tells case apart" ;;
    esac
    ALT_CASEFOLD_DIR=$(cd "$ALT_CASEFOLD_DIR" && pwd -P) || exit 2
    export ALT_CASEFOLD_DIR
}

# The casefold tests of alt-cli beside the fast tier, where ALT_CASEFOLD_DIR
# names their directory: a runner that has one runs them with every "it".
run_folded() {
    needs_casefold_dir || return 0
    if [ -z "${ALT_CASEFOLD_DIR:-}" ]; then
        echo "gate.sh it: casefold tests of alt-cli not run: ALT_CASEFOLD_DIR is not set" >&2
        return 0
    fi
    (
        casefold_dir it
        package=alt-cli target=it filter=${filter:-casefold}
        tests_of corpus
    )
}

# Packages with an ignored test whose reason says it needs --release: the
# corpus class builds these optimized, whatever profile the rest uses.
release_packages() {
    grep -rl --include='*.rs' '#\[ignore = ".*needs --release"\]' crates |
        sed -n 's|^crates/\([^/]*\)/.*|\1|p' | sort -u
}

run_corpus() {
    # absolute path: cargo test sets the package dir, not the workspace
    # root, as the tests' working directory
    (
        ALT_CORPUS="${ALT_CORPUS:-$PWD/.dev/corpus}"
        # Resolve overrides too, before Cargo changes the working directory.
        ALT_CORPUS=$(cd "$ALT_CORPUS" && pwd -P) || exit 2
        export ALT_CORPUS
        if needs_old_bin; then
            [ -n "${ALT_OLD_BIN:-}" ] && [ -x "$ALT_OLD_BIN" ] ||
                die "corpus: set ALT_OLD_BIN to an alt built from the previous release (the mixed_versions tests run it)"
            ALT_OLD_BIN=$(cd "$(dirname "$ALT_OLD_BIN")" && pwd -P)/$(basename "$ALT_OLD_BIN")
            export ALT_OLD_BIN
        fi
        if needs_casefold_dir; then
            [ -n "${ALT_CASEFOLD_DIR:-}" ] ||
                die "corpus: set ALT_CASEFOLD_DIR to a directory on a file system that takes names differing in case for one (the casefold tests of alt-cli run there and do not run without it); on Linux: mkfs.ext4 -O casefold,^has_journal -E encoding=utf8 <image>, mount it with -o loop, mkdir <mount>/t, chattr +F <mount>/t, and name <mount>/t; on macOS any directory of a default APFS volume, with TMPDIR on a volume that tells case apart, where the tests make what they bring"
            casefold_dir corpus
        fi
        optimized=$(release_packages)
        if [ -n "$package" ]; then
            case " $(echo $optimized) " in *" $package "*) release=1 ;; esac
            run_tests corpus
        elif [ -n "$release" ]; then
            run_tests corpus
        else
            excluded=$optimized
            run_tests corpus
            excluded='' release=1
            for package in $optimized; do run_tests corpus; done
        fi
    )
}

run_package() {
    for tests in scripts/test-package*.py; do python3 "$tests"; done
    # the zone database a binary carries is the file its sums name; made
    # again from its sources by the same script without --offline
    python3 scripts/zone-database.py --check --offline
}

# The tests make what they bring in a directory of this run under TMPDIR,
# removed when the run ends, interrupted or not, after what was left in it
# is named. One a run killed outright left is removed by the next run that
# finds its process gone. Not on macOS: TMPDIR is long there, and with a
# directory more the sockets of the daemons the tests start no longer fit
# in the 104 bytes macOS gives the path of one.
own_tmp() {
    tmp_root=${TMPDIR:-/tmp}
    for left in "$tmp_root"/alt-gate.*; do
        case "${left##*.}" in ''|*[!0-9]*) continue ;; esac
        [ -d "$left" ] || continue
        ps -p "${left##*.}" >/dev/null 2>&1 || rm -rf "${left:?}"
    done
    run_tmp=$tmp_root/alt-gate.$$
    mkdir "$run_tmp"
    trap ended EXIT
    trap 'exit 129' HUP
    trap 'exit 130' INT
    trap 'exit 143' TERM
    TMPDIR=$run_tmp
    export TMPDIR
}
ended() {
    left=$(ls -A "$run_tmp")
    [ -z "$left" ] || echo "gate.sh: left in TMPDIR by the tests:" $left >&2
    rm -rf "${run_tmp:?}"
}
[ "$(uname)" = Darwin ] || own_tmp

case "$class" in
lint) run_lint ;;
unit) run_tests unit ;;
it) run_tests it; run_folded ;;
corpus) run_corpus ;;
package) run_package ;;
all)
    run_lint
    run_tests unit
    case "$package" in ''|alt-cli) run_package ;; esac
    run_tests it
    run_corpus
    ;;
*)
    echo "unknown class: $class" >&2
    exit 2
    ;;
esac
echo "gate.sh $class: OK"
