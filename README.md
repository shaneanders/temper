# Temper

A self-hosted flashcard app for people who like Markdown. Write Cards in Markdown, organise them into Decks with Tags, Practice them, and import your Cards from Anki. Run it on your own server, then add Cards from your desktop and Practice on your phone.

Temper is for one person, and needs a connection to your server: it doesn't work offline. It doesn't schedule Cards yet either. Practice is an ungraded pass through a Deck; spaced repetition is planned.

## Run it

**It has no login.** Anyone who can reach its port can read and change your whole Collection, so publish it only on a private network. With Docker and [Tailscale](https://tailscale.com), publish it on the server's own Tailscale address:

```sh
docker run -d --name temper --restart unless-stopped \
  -v temper-data:/data -p "$(tailscale ip -4):8080:8080" ghcr.io/shaneanders/temper
```

Or publish it on `127.0.0.1:8080:8080` and run `tailscale serve --bg 8080`, which also gives you HTTPS. Don't use a plain `-p 8080:8080`, which opens it to your local network too.

The image is for x86_64. To update, run `docker pull ghcr.io/shaneanders/temper`, then `docker rm -f temper`, then the same `docker run` command again. Your Collection stays in the `temper-data` volume.

The container runs as user 1000. If you mount a folder at `/data` instead of a volume, that user must be able to write to it. To start from a Collection you already have, put a copy of its `collection.db` in there before you start the container.

| Variable | Default | |
| --- | --- | --- |
| `TEMPER_DATA_DIR` | `/data` | The Data Directory |
| `TEMPER_LISTEN` | `0.0.0.0:8080` | Address and port to listen on |
| `TEMPER_HOSTS` | | Extra domain names to answer to, separated by commas |

Temper answers to IP addresses, single-word names such as `server`, and Tailscale's `*.ts.net` names. If you reach it by any other domain name, list that name in `TEMPER_HOSTS`. This stops other websites from reaching your Collection through your browser.

## Backups

Every day (in UTC) Temper saves a snapshot to `backups/collection-YYYY-MM-DD.db` in the Data Directory, and keeps the newest 14. They're safe to copy or sync while Temper runs, unlike `collection.db` itself. They sit on the same disk as your Collection, so have your server's own backups copy that folder somewhere else. The Decks page shows when the last one was taken, and warns you if they stop.

To go back to a snapshot, stop Temper first. In the Data Directory, delete `collection.db`, `collection.db-wal` and `collection.db-shm` (the last two may not be there), copy the snapshot to `collection.db`, then start Temper again.

## Import from Anki

In Anki, choose File → Export and leave "Support older Anki versions" unticked. Then upload the `.apkg` or `.colpkg` file from Temper's Decks page. Each Anki note becomes one Card and keeps its Tags and review history. Cloze notes are left out, and pictures and sound are replaced by their file names.

## Development

You need Rust (rustup picks up the version from `rust-toolchain.toml`), [`just`](https://github.com/casey/just), a C compiler, `pkg-config`, Python 3.11 or later, and the SQLite development files (`sqlite-devel` on Fedora, `libsqlite3-dev` on Debian).

```sh
just scratch   # serve a throwaway Collection on http://127.0.0.1:8080
just image     # build the container image
just           # list every task
```

`just check` runs everything CI runs: formatting, clippy, the tests, the crate cooldown, `cargo deny` and `cargo audit`. The last two need [`cargo-deny`](https://github.com/EmbarkStudios/cargo-deny) and [`cargo-audit`](https://crates.io/crates/cargo-audit).

## Releasing

1. Set the new `version` in the workspace `Cargo.toml`, and run `cargo check` to update `Cargo.lock`.
2. Run `just release-check vX.Y.Z`, then commit.
3. Tag that commit and push the tag: `git tag vX.Y.Z && git push origin vX.Y.Z`.

The release workflow checks that the tag matches the version and runs `just check`. It then pushes the container image to `ghcr.io/shaneanders/temper` and publishes a GitHub Release. A tag with a suffix, such as `v0.2.0-rc.1`, becomes a pre-release.

## Licence

[GPL-3.0-or-later](LICENSE).
