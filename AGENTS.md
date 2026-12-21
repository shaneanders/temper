# Agent instructions

Temper is a GTK/libadwaita flashcard app in Rust: `crates/temper-core` holds the Collection and Anki import, `crates/temper` the UI, and `crates/temper-web` the web app that will replace it (`docs/adr/0004`). Tasks run through `just` (bare `just` lists them).

## Language and decisions

Name things with the terms in `GLOSSARY.md` (Card, not Note; Collection, not library). Read `docs/adr/` before changing how Cards or the Collection are modelled or stored.

## Done means `just check` passes

`just check` runs formatting, clippy with warnings as errors, the tests, the crate cooldown, `cargo deny` and `cargo audit`. Run `just fmt` before committing. Run `just hooks` once in a new clone.

## The person's real Collection

`~/.local/share/temper/collection.db` holds the person's real cards. To try the app, use `just scratch` or `just scratch-web`, which point it at `target/scratch`; `just reset-scratch` starts that over.

Test fixtures contain no real cards. `just fixtures` rebuilds them from real Anki exports and replaces every note.

## Dependencies

Crates come only from crates.io, and Cargo resolves versions at least 7 days old (`.cargo/config.toml`). When `cargo update` or `cargo add` hits the cooldown, pick an older version. A younger one goes in `cooldown-exceptions.toml` only for a security fix the person has approved, with its reason.

A new crate's licence must be in the `deny.toml` allow list. Ask the person before you add a licence to that list.

## Releases

A pushed `vX.Y.Z` tag publishes a GitHub Release (`.github/workflows/release.yml`). Bumping the version means changing `Cargo.toml` and adding a `<release>` to the metainfo; `just release-check vX.Y.Z` confirms both. See the README's "Releasing".
