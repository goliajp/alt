#!/bin/sh
# The LLM isolation check of the lint class: read-only, of the whole
# repository.
set -eu
cd "$(dirname "$0")/.."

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

fail=0
# A partial source tree cannot establish the repository-wide policy.
# Some grep versions silently skip missing paths with --include filters.
for source_root in crates vendor fuzz; do
    if [ ! -d "$source_root" ]; then
        echo "llm isolation: missing source directory: $source_root" >&2
        exit 1
    fi
done
# a check of the check: the one known HTTP edge must show up, or cargo tree itself
# failed and every check below would pass vacuously
if ! dependents ureq 1 | grep -qx alt-wire-http; then
    echo "llm isolation: cannot read the dependency graph" >&2
    exit 1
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
