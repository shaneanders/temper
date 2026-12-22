# The Collection is one SQLite file in the Data Directory

Temper stores the whole Collection in a single SQLite database inside the Data Directory. The rejected alternative was a folder per Deck with one Markdown file per Card. Plain files would suit editors, grep and git, but the app would have to handle edits made outside it, and high-churn review state would have no good home. SQLite gives all-or-nothing writes, fast search and tag autocomplete, and maps cleanly onto Anki's model, both for import and for possible AnkiWeb sync later.

## Consequences

A live SQLite file must not be synced by a file-sync tool such as Syncthing or Dropbox, or shared over a network filesystem: either can corrupt it. So the default Data Directory was `$XDG_DATA_HOME/temper`, not a Documents folder that people tend to sync; since ADR 0004 it is `/data` in the container. On startup, Temper warns if the Data Directory sits inside a sync folder or on a network filesystem. A visible copy of the data, if wanted, comes from backup snapshots, which are safe to sync because Temper never keeps them open.
