# Temper is a single-user web app with no login

Temper started as a GTK desktop app, but its Cards should be reachable from a phone as well as a desktop. So Temper becomes a web app that runs in a container on the person's own server, reached over their Tailscale network, and the GTK app is retired once the web app does everything it does. The server holds the only Collection. There is no login: whoever can reach the server can read and change every Card, and Tailscale's access rules decide who that is.

## Considered Options

- **Keep the GTK app alongside the web app, each with its own Collection.** The two would need syncing, and ADR 0002 rules out sharing or file-syncing a live SQLite database.
- **Make the GTK app a client of the server.** One Collection, but two UIs to build and maintain when a desktop browser already covers the desktop.
- **Work offline on the phone and sync later.** That needs a second data model in the browser and conflict handling. Temper needs a connection instead.
- **A password, or Tailscale identity headers.** Either adds work for one person on a network that already authenticates them. A login can be added later without changing the Collection.

## Consequences

The server's port must be published only on the host's Tailscale address or through `tailscale serve`. Published on every interface, it gives anyone on the local network full access.

The server's `collection.db` is the only copy, so Temper has to take the backup snapshots that ADR 0002 mentions but that were never built.

Importing straight from an Anki Profile goes away, because the server can't see the Anki data on the person's desktop. Anki Packages are uploaded through the browser instead.

The Flatpak and the tarball are retired along with the GTK app, and this ADR then supersedes ADR 0003. Until then, ADR 0003 still applies.
