# Standard tasks. `just` lists them.

# Scratch config and Collection for manual testing, kept apart from the real ones.
scratch := justfile_directory() / "target/scratch"

[private]
default:
    @just --list

# Build the whole workspace
build:
    cargo build --workspace --all-targets

# Run a development build
[positional-arguments]
run *args:
    cargo run -p temper -- "$@"

# Run every automated test
test:
    cargo test --workspace

# Format all code
fmt:
    cargo fmt --all

# Fail if any code is unformatted
fmt-check:
    cargo fmt --all --check

# Lint with warnings as errors
clippy:
    cargo clippy --workspace --all-targets -- -D warnings

# Everything CI would run, slowest last
check: fmt-check clippy test

# Import an Anki Package or Profile into a throwaway Collection and print the summary
import path:
    cargo run -p temper-core --example import -- {{ quote(path) }}

# Open the app with a scratch config and Collection
[positional-arguments]
scratch *args:
    mkdir -p {{ quote(scratch / "config") }} {{ quote(scratch / "data") }}
    XDG_CONFIG_HOME={{ quote(scratch / "config") }} XDG_DATA_HOME={{ quote(scratch / "data") }} \
        cargo run -p temper -- "$@"

# Delete the scratch config and Collection
reset-scratch:
    rm -rf {{ quote(scratch) }}

# Rebuild the Anki test fixtures from real exports (Python 3.14+)
fixtures apkg profile:
    python3 -I scripts/make_fixtures.py {{ quote(apkg) }} {{ quote(profile) }} crates/temper-core/tests/fixtures

# Pick a git worktree and run a recipe there (default: open its scratch Collection)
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
