# Temper

A flashcard app for people who like Markdown. Write Cards in Markdown, organise them into Decks with Tags, Practice them, and import your Cards from Anki.

It comes in two forms:

- **[Web app](#web-app)**: run it on your own server, then add Cards from your desktop and Practice on your phone. This is where Temper is heading ([ADR 0004](docs/adr/0004-temper-is-a-single-user-web-app.md)).
- **[Desktop app](#desktop-app)**: a GNOME app for Linux. It will be retired once the web app has fully replaced it.

Temper doesn't schedule Cards yet. Practice is an ungraded pass through a Deck; spaced repetition is planned. It keeps the review history of Cards you import from Anki.

## Web app

The web app is for one person, on their own server. It can do what the desktop app does, with a few differences: code in Cards isn't coloured, deleting a Card asks first instead of offering Undo, and Anki Profiles have to be exported from Anki as a package and uploaded.

**It has no login.** Anyone who can reach its port can read and change your whole Collection, so publish it only on a private network. There's no published image yet, so build it from a clone of this repo, with Docker and [`just`](https://github.com/casey/just). With [Tailscale](https://tailscale.com), publish it on the server's own Tailscale address:

```sh
just image
docker run -d --name temper --restart unless-stopped \
  -v temper-data:/data -p "$(tailscale ip -4):8080:8080" temper
```

Or publish it on `127.0.0.1:8080:8080` and run `tailscale serve --bg 8080`, which also gives you HTTPS. Don't use a plain `-p 8080:8080`, which opens it to your local network too.

The container runs as user 1000. If you mount a folder at `/data` instead of a volume, that user must be able to write to it. To use your own Cards, close the desktop app and put a copy of `collection.db` in there before you start the container.

| Variable | Default | |
| --- | --- | --- |
| `TEMPER_DATA_DIR` | `/data` | The Data Directory |
| `TEMPER_LISTEN` | `0.0.0.0:8080` | Address and port to listen on |
| `TEMPER_HOSTS` | | Extra domain names to answer to, separated by commas |

Temper answers to IP addresses, single-word names such as `server`, and Tailscale's `*.ts.net` names. If you reach it by any other domain name, list that name in `TEMPER_HOSTS`. This stops other websites from reaching your Collection through your browser.

### Backups

Every day (in UTC) Temper saves a snapshot to `backups/collection-YYYY-MM-DD.db` in the Data Directory, and keeps the newest 14. They're safe to copy or sync while Temper runs, unlike `collection.db` itself. They sit on the same disk as your Collection, so have your server's own backups copy that folder somewhere else. The Decks page shows when the last one was taken, and warns you if they stop.

To go back to a snapshot, stop Temper first. In the Data Directory, delete `collection.db`, `collection.db-wal` and `collection.db-shm` (the last two may not be there), copy the snapshot to `collection.db`, then start Temper again.

## Desktop app

Download a release from the [Releases page](https://github.com/shaneanders/temper/releases).

**Flatpak, for any distro.** Download the `.flatpak` file and run:

```sh
flatpak install --user temper-*.flatpak
```

It needs the GNOME 49 runtime from Flathub, which Flatpak offers to install.

**Tarball, for x86_64 Arch, current Fedora and similar.** The binary is built on the latest Fedora, so it needs glibc and GNOME libraries at least that new; each release's notes say which Fedora. Unpack it and run `./install.sh` to install into `~/.local` (set `PREFIX` to install elsewhere). `./install.sh --uninstall` removes it again.

### Where your cards live

Your Collection is a single file, `collection.db`, in the Data Directory:

| Install | Data Directory | Config |
| --- | --- | --- |
| Tarball or from source | `~/.local/share/temper` | `~/.config/temper/config.toml` |
| Flatpak | `~/.var/app/io.github.shaneanders.Temper/data/temper` | `~/.var/app/io.github.shaneanders.Temper/config/temper/config.toml` |

The Flatpak keeps its own Collection, separate from the other installs (see [ADR 0003](docs/adr/0003-flatpak-keeps-its-own-data-directory.md)). To switch between them, close Temper and copy `collection.db` across.

Temper remembers how you left the window, such as the card list's width, in `~/.local/state/temper/state.toml` (`~/.var/app/io.github.shaneanders.Temper/.local/state/temper/state.toml` in the Flatpak). Deleting it only resets the layout.

Both installs can import Anki Packages (`.apkg`, `.colpkg`), and both find the Anki Profiles that Anki keeps in `~/.local/share/Anki2`.

## Build the desktop app from source

You need Rust (the version is set by `rust-toolchain.toml`, so rustup picks it up), [`just`](https://github.com/casey/just), and the development files for GTK 4, libadwaita 1.8 or later, GtkSourceView 5 and SQLite. On Fedora:

```sh
sudo dnf install gcc gtk4-devel libadwaita-devel gtksourceview5-devel sqlite-devel
```

Then:

```sh
just install   # build a release into ~/.local, with a launcher entry and icon
just scratch   # or try it against a throwaway Collection in target/scratch
just           # list every task
```

`just check` runs everything CI runs: formatting, clippy, the tests, the crate cooldown, `cargo deny` and `cargo audit`.

## Releasing

1. Set the new `version` in the workspace `Cargo.toml`.
2. Add a `<release>` for that version to `crates/temper/data/io.github.shaneanders.Temper.metainfo.xml`.
3. Run `just release-check vX.Y.Z`, then commit.
4. Tag that commit and push the tag: `git tag vX.Y.Z && git push origin vX.Y.Z`.

The release workflow checks that the tag matches both versions and runs `just check`. It then builds the Flatpak and the tarball, and publishes a GitHub Release with both attached. A tag with a suffix, such as `v0.2.0-rc.1`, becomes a pre-release.

## Licence

[GPL-3.0-or-later](LICENSE).
