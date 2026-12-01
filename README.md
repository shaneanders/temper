# Temper

A GNOME flashcard app. Write Cards in Markdown, organise them into Decks with Tags, Practice them, and import your Cards from Anki.

## Install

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

## Build from source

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
