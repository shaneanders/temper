# Standard tasks. `just` lists them.

# A Collection for manual testing, kept apart from the real one.
scratch := justfile_directory() / "target/scratch"

[private]
default:
    @just --list

# Build the whole workspace
build:
    cargo build --workspace --all-targets

# Run every automated test: Rust crates and the cooldown script
test:
    cargo test --workspace
    python3 -I scripts/test_cooldown_check.py
    python3 -I scripts/test_release_check.py

# Format all code
fmt:
    cargo fmt --all

# Fail if any code is unformatted
fmt-check:
    cargo fmt --all --check

# Lint with warnings as errors
clippy:
    cargo clippy --workspace --all-targets -- -D warnings

# Licences, sources and advisories (needs network)
deny:
    cargo deny check

# RustSec advisories (needs network)
audit:
    cargo audit

# Check Cargo.lock against the 7-day cooldown (needs network)
cooldown:
    python3 -I scripts/cooldown_check.py

# Everything CI would run, slowest last
check: fmt-check clippy test cooldown deny audit

# Check a release tag (vX.Y.Z) matches Cargo.toml, before tagging
release-check tag:
    python3 -I scripts/release_check.py {{ quote(tag) }}

# Enable the repo's git hooks (once per clone)
hooks:
    git config core.hooksPath .githooks

# Import an Anki Package or Profile into a throwaway Collection and print the summary
import path:
    cargo run -p temper-core --example import -- {{ quote(path) }}

# Serve a scratch Collection on http://127.0.0.1:8080
scratch:
    TEMPER_DATA_DIR={{ quote(scratch / "data/temper") }} TEMPER_LISTEN=127.0.0.1:8080 \
        cargo run -p temper-web

# Build the container image
image:
    docker build -t temper .

# Delete the scratch Collection
reset-scratch:
    rm -rf {{ quote(scratch) }}

# Rebuild the Anki test fixtures from real exports (Python 3.14+)
fixtures apkg profile:
    python3 -I scripts/make_fixtures.py {{ quote(apkg) }} {{ quote(profile) }} crates/temper-core/tests/fixtures

# Pick a git worktree and run a recipe there (default: serve its scratch Collection)
[positional-arguments]
wt recipe="scratch" *args:
    #!/usr/bin/env sh
    set -eu
    status=0
    dir=$(git worktree list --porcelain | sed -n 's/^worktree //p' | fzf --prompt="worktree> ") || status=$?
    # fzf exits 1 for no match and 130 when cancelled; anything else is a real failure.
    case $status in
        0) ;;
        1 | 130) exit 0 ;;
        *) exit "$status" ;;
    esac
    shift
    just -f "$dir/Justfile" {{ quote(recipe) }} "$@"
