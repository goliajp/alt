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
differing in case for one, where its casefold tests run.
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

# The core never talks to a language model: no LLM, tokenizer or
# embedding crate anywhere in the dependency graph, and the only crates
# allowed an HTTP dependency are the protocol transports (git wire, LFS,
# authenticated server, fixed-origin Cloud client and paired change-link
# transport). The server uses axum over hyper for ingress; the Cloud adapter owns
# platform HTTP and golia-change-link-http owns peer delivery. Domain/store and public
# contract crates remain isolated. A
# future LLM integration lives in its own opt-in crate, `alt-llm-bridge`,
# which is the one exemption on both counts.
LLM_CRATES='async-openai openai openai-api-rs anthropic anthropic-sdk
misanthropy tiktoken-rs tokenizers llm llm-chain ollama-rs rust-bert
candle-core candle-transformers ort fastembed genai langchain-rust'
HTTP_CRATES='reqwest hyper axum ureq isahc surf attohttpc curl awc'
HTTP_OWNERS='alt-wire-http alt-lfs alt-server alt-cloud-client golia-change-link-http alt-llm-bridge'
LLM_SOURCE='\b(openai|anthropic|claude|gemini|cohere|mistral|ollama|tiktoken|huggingface)\b|\bllm_|\buse llm\b|api\.openai\.com|api\.anthropic\.com|generativelanguage\.googleapis\.com'

# workspace members that depend on $1, directly when $2 = 1
dependents() {
    cargo tree -i "$1" --workspace --prefix none ${2:+--depth "$2"} 2>/dev/null |
        sed -n "s|^\([a-z0-9_-]*\) v[^ ]* ($PWD/.*|\1|p" | sort -u
}

run_isolation() {
    fail=0
    # A partial source tree cannot establish the repository-wide policy.
    # Some grep versions silently skip missing paths with --include filters.
    for source_root in crates vendor fuzz; do
        if [ ! -d "$source_root" ]; then
            echo "llm isolation: missing source directory: $source_root" >&2
            return 1
        fi
    done
    # probe: the one known HTTP edge must show up, or cargo tree itself
    # failed and every check below would pass vacuously
    if ! dependents ureq 1 | grep -qx alt-wire-http; then
        echo "llm isolation: cannot read the dependency graph" >&2
        return 1
    fi
    for c in $LLM_CRATES; do
        for m in $(dependents "$c"); do
            [ "$m" = alt-llm-bridge ] && continue
            echo "llm isolation: $m pulls in $c" >&2
            fail=1
        done
    done
    for c in $HTTP_CRATES; do
        for m in $(dependents "$c" 1); do
            case " $HTTP_OWNERS " in *" $m "*) continue ;; esac
            echo "llm isolation: $m depends on HTTP client $c" >&2
            fail=1
        done
    done
    if grep -rniE "$LLM_SOURCE" crates vendor fuzz --include='*.rs' --include=Cargo.toml \
        --exclude-dir=alt-llm-bridge --exclude-dir=target >&2; then
        echo "llm isolation: LLM reference in core source (above)" >&2
        fail=1
    else
        scan_status=$?
        if [ "$scan_status" -ne 1 ]; then
            echo "llm isolation: source scan failed (exit $scan_status)" >&2
            fail=1
        fi
    fi
    [ "$fail" = 0 ]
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
    run_isolation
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
            if [ -z "${ALT_CASEFOLD_DIR:-}" ]; then
                die "corpus: set ALT_CASEFOLD_DIR to a directory on a file system that takes names differing in case for one (the casefold tests of alt-cli run there and do not run without it); on Linux: mkfs.ext4 -O casefold,^has_journal -E encoding=utf8 <image>, mount it with -o loop, mkdir <mount>/t, chattr +F <mount>/t, and name <mount>/t; on macOS any directory of a default APFS volume"
            fi
            probe=$ALT_CASEFOLD_DIR/.gate-case-probe.$$
            # in a subshell: a redirection that fails ends some shells
            ( : > "$probe" ) 2>/dev/null ||
                die "corpus: cannot write in ALT_CASEFOLD_DIR ($ALT_CASEFOLD_DIR)"
            if [ -e "$ALT_CASEFOLD_DIR/.GATE-CASE-PROBE.$$" ]; then
                rm -f "$probe"
            else
                rm -f "$probe"
                die "corpus: ALT_CASEFOLD_DIR ($ALT_CASEFOLD_DIR) is on a file system that tells case apart"
            fi
            ALT_CASEFOLD_DIR=$(cd "$ALT_CASEFOLD_DIR" && pwd -P) || exit 2
            export ALT_CASEFOLD_DIR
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
    python3 scripts/test-package.py
    python3 scripts/test-package-shell.py
    # the zone database a binary carries is the file its sums name; made
    # again from its sources by the same script without --offline
    python3 scripts/zone-database.py --check --offline
}

case "$class" in
lint) run_lint ;;
unit) run_tests unit ;;
it) run_tests it ;;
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
