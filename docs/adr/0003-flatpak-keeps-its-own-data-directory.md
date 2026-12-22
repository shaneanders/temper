---
status: superseded by ADR-0004
---

# The Flatpak keeps its own Data Directory

Temper's Flatpak uses the Data Directory and config inside its sandbox (`~/.var/app/io.github.shaneanders.Temper/`), not `~/.local/share/temper` and `~/.config/temper`, so a Flatpak install and a native install (`just install` or the release tarball) each have their own Collection. The rejected alternative was granting the Flatpak access to the native folders and reading Flatpak's `HOST_XDG_*` variables so that every install shares one Collection. That would need home-folder access, which Flathub reviewers push back on. It would also let two installs open the same SQLite file at once, and a `data_dir` set in the config would still fall outside the sandbox. Keeping them apart is the Flatpak norm, needs no extra permissions, and leaves the native install unchanged.

## Consequences

Someone switching between a Flatpak and a native install sees an empty Collection until they copy `collection.db` across with Temper closed; the release notes and README say so. Finding Anki Profiles is the one exception: Temper looks for them in the host's data folder (`HOST_XDG_DATA_HOME`), and the Flatpak gets read-only access to `xdg-data/Anki2`, because importing from Anki on the same machine should work in either install. Changing this decision later means migrating existing Flatpak users' Collections.
