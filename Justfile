# Standard tasks. `just` lists them.

# Scratch config and Collection for manual testing, kept apart from the real ones.
scratch := justfile_directory() / "target/scratch"

# Where `just install` puts the app (binary in bin/, launcher in share/).
prefix := env("PREFIX", env("HOME") / ".local")
desktop := "io.github.shaneanders.Temper.desktop"
icon := "share/icons/hicolor/scalable/apps/io.github.shaneanders.Temper.svg"
metainfo := "share/metainfo/io.github.shaneanders.Temper.metainfo.xml"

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

# Build a release and install it for this user, with an app launcher entry and icon
install: && refresh-icons
    cargo build --release -p temper
    install -Dm755 target/release/temper {{ quote(prefix / "bin/temper") }}
    sed 's|^Exec=temper$|Exec={{ prefix }}/bin/temper|' crates/temper/data/{{ desktop }} \
        | install -Dm644 /dev/stdin {{ quote(prefix / "share/applications" / desktop) }}
    install -Dm644 crates/temper/data/icons/hicolor/scalable/apps/io.github.shaneanders.Temper.svg {{ quote(prefix / icon) }}
    install -Dm644 crates/temper/data/io.github.shaneanders.Temper.metainfo.xml {{ quote(prefix / metainfo) }}
    @echo "Installed {{ prefix }}/bin/temper"

# Build the release tarball into target/dist (what a tagged release attaches)
dist:
    #!/usr/bin/env sh
    set -eu
    version=$(cargo metadata --no-deps --format-version 1 \
        | python3 -Ic 'import json,sys; print(json.load(sys.stdin)["packages"][0]["version"])')
    name="temper-$version-$(uname -m)-linux"
    stage="target/dist/$name"
    cargo build --release --locked -p temper
    rm -rf "$stage"
    install -Dm755 target/release/temper "$stage/bin/temper"
    install -Dm644 crates/temper/data/{{ desktop }} "$stage/share/applications/{{ desktop }}"
    install -Dm644 crates/temper/data/icons/hicolor/scalable/apps/io.github.shaneanders.Temper.svg "$stage/{{ icon }}"
    install -Dm644 crates/temper/data/io.github.shaneanders.Temper.metainfo.xml "$stage/{{ metainfo }}"
    install -Dm755 scripts/dist-install.sh "$stage/install.sh"
    install -Dm644 LICENSE "$stage/LICENSE"
    install -Dm644 README.md "$stage/README.md"
    tar -C target/dist -czf "target/dist/$name.tar.gz" "$name"
    echo "target/dist/$name.tar.gz"

# Remove what `just install` added (the Collection and config are kept)
uninstall: && refresh-icons
    rm -f {{ quote(prefix / "bin/temper") }} {{ quote(prefix / "share/applications" / desktop) }} \
        {{ quote(prefix / icon) }} {{ quote(prefix / metainfo) }}

# Tell icon theme users that the hicolor theme changed. A cache that is already
# there is rebuilt, or GTK would keep using it and miss the change; none is
# created, since other installs that skip this step would leave it stale.
# Without a cache tool this only warns: the install itself has succeeded.
[private]
refresh-icons:
    #!/usr/bin/env sh
    set -eu
    dir={{ quote(prefix / "share/icons/hicolor") }}
    [ -d "$dir" ] || exit 0
    touch "$dir"
    [ -f "$dir/icon-theme.cache" ] || exit 0
    for tool in gtk4-update-icon-cache gtk-update-icon-cache; do
        if command -v "$tool" >/dev/null; then
            exec "$tool" --quiet --ignore-theme-index --force "$dir"
        fi
    done
    echo "warning: no gtk4-update-icon-cache or gtk-update-icon-cache, so $dir/icon-theme.cache" \
        "may be stale; install one and run it on that folder, or delete the cache" >&2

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

# Check a release tag (vX.Y.Z) matches Cargo.toml and the metainfo, before tagging
release-check tag:
    python3 -I scripts/release_check.py {{ quote(tag) }}

# Enable the repo's git hooks (once per clone)
hooks:
    git config core.hooksPath .githooks

# Import an Anki Package or Profile into a throwaway Collection and print the summary
import path:
    cargo run -p temper-core --example import -- {{ quote(path) }}

# Open the app with a scratch config, Collection and window state
[positional-arguments]
scratch *args:
    mkdir -p {{ quote(scratch / "config") }} {{ quote(scratch / "data") }} {{ quote(scratch / "state") }}
    XDG_CONFIG_HOME={{ quote(scratch / "config") }} XDG_DATA_HOME={{ quote(scratch / "data") }} \
        XDG_STATE_HOME={{ quote(scratch / "state") }} \
        cargo run -p temper -- "$@"

# Serve the scratch Collection on http://127.0.0.1:8080 (the web app)
scratch-web:
    TEMPER_DATA_DIR={{ quote(scratch / "data/temper") }} TEMPER_LISTEN=127.0.0.1:8080 \
        cargo run -p temper-web

# Build the web app's container image
image:
    docker build -t temper .

# Delete the scratch config, Collection and window state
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
