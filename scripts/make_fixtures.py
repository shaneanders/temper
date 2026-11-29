#!/usr/bin/env python3
"""Builds Anki test fixtures from real Anki exports, with every note replaced.

The database structure stays exactly what Anki produced, but none of the
original notes, cards, reviews or tags survive (the file is VACUUMed, so
deleted rows don't linger in free pages).

Usage:
  scripts/make_fixtures.py REAL.apkg "PROFILE_DIR" OUT_DIR

Writes OUT_DIR/sample.apkg and OUT_DIR/profile/User 1/collection.anki2.
Needs Python 3.14+ (for compression.zstd).
"""

import shutil
import sqlite3
import sys
import tempfile
import zipfile
from compression import zstd
from pathlib import Path

# (deck, note type, fields, tags)
NOTES = [
    ("Default", "Basic", ["What does <code>ls [gpq]*</code> match?",
                          "Files starting with g, p or q.<br><br>Also: [^gpq]* negates."], "shell globbing"),
    ("Default", "Basic", ["Name the stages<div>of C compilation</div>",
                          "1. Pre-processing<br>2. Compilation<br>3. Assembly<br>4. Linking"], "c"),
    ("Default", "Basic", ["What does &lt;b&gt; do in HTML?", "Bold&nbsp;text &amp; more, with `tr` in backticks"], "html"),
    ("Default", "Basic", ["<b>Bold</b> and <i>italic</i>", "<img src=\"diagram.png\"> see [sound:hello.mp3]"], "media"),
    ("Linux::Shell", "Basic (and reversed card)", ["Reversed front", "Reversed back"], "Shell shell::builtins"),
    ("Default", "Cloze", ["Variables are {{c1::global}} by default.", ""], "shell"),
    ("Default", "Basic", ["", "A note with an empty front"], ""),
]


def unicase(a, b):
    a, b = a.lower(), b.lower()
    return (a > b) - (a < b)


def connect(path):
    db = sqlite3.connect(path)
    db.create_collation("unicase", unicase)
    return db


def rewrite(db):
    """Replaces all content in an Anki collection with NOTES."""
    for table in ["notes", "cards", "revlog", "graves", "tags"]:
        db.execute(f"DELETE FROM {table}")
    types = {name: ntid for ntid, name in db.execute("SELECT id, name FROM notetypes")}
    template = db.execute("SELECT id, mtime_secs, usn, common, kind FROM decks ORDER BY id DESC LIMIT 1").fetchone()
    db.execute("DELETE FROM decks WHERE id != ?", (template[0],))
    db.execute("UPDATE decks SET name = 'Default' WHERE id = ?", (template[0],))
    decks = {"Default": template[0]}
    for i, name in enumerate(["Linux", "Linux::Shell", "Empty"]):
        did = 1700000000000 + i
        db.execute("INSERT INTO decks VALUES (?, ?, ?, ?, ?, ?)",
                   (did, name.replace("::", "\x1f"), template[1], template[2], template[3], template[4]))
        decks[name] = did
    nid = 1700000001000
    for i, (deck, ntype, fields, tags) in enumerate(NOTES):
        nid += 1000
        flds = "\x1f".join(fields)
        db.execute("INSERT INTO notes VALUES (?, ?, ?, ?, -1, ?, ?, ?, 0, 0, '')",
                   (nid, f"fixture{i}", types[ntype], 1700000500 + i, f" {tags} " if tags else "", flds, fields[0]))
        n_cards = 2 if "reversed" in ntype else 1
        for ord_ in range(n_cards):
            cid = nid + ord_ + 1
            db.execute("INSERT INTO cards VALUES (?, ?, ?, ?, 0, -1, 0, 0, ?, 0, 0, 0, 0, 0, 0, 0, 0, '')",
                       (cid, nid, decks[deck], ord_, i))
    # Two reviews of the first note's card, one of the Cloze note's.
    first, cloze = 1700000002001, 1700000007001
    for rid, cid, ease in [(1700100000000, first, 3), (1700200000000, first, 4), (1700300000000, cloze, 1)]:
        db.execute("INSERT INTO revlog VALUES (?, ?, -1, ?, 1, 0, 2500, 4200, 1)", (rid, cid, ease))
    db.commit()
    # Index statistics hold samples of old values; rebuild them from the new data.
    db.execute("ANALYZE")
    db.commit()
    db.execute("VACUUM")


def main(apkg, profile_dir, out_dir):
    out = Path(out_dir)
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        with zipfile.ZipFile(apkg) as z:
            z.extractall(tmp / "pkg")
        raw = tmp / "collection.sqlite"
        raw.write_bytes(zstd.decompress((tmp / "pkg/collection.anki21b").read_bytes()))
        # The package only carries the note types it used; borrow the rest from the profile.
        shutil.copy(Path(profile_dir) / "collection.anki2", tmp / "profile.anki2")
        if (Path(profile_dir) / "collection.anki2-wal").exists():
            shutil.copy(Path(profile_dir) / "collection.anki2-wal", tmp / "profile.anki2-wal")
        prof = connect(tmp / "profile.anki2")
        db = connect(raw)
        have = {r[0] for r in db.execute("SELECT name FROM notetypes")}
        for table in ["notetypes", "fields", "templates"]:
            key = "id" if table == "notetypes" else "ntid"
            names = dict(prof.execute("SELECT id, name FROM notetypes"))
            for row in prof.execute(f"SELECT * FROM {table}"):
                ntid = row[0]
                if names[ntid] not in have:
                    marks = ",".join("?" * len(row))
                    db.execute(f"INSERT OR IGNORE INTO {table} VALUES ({marks})", row)
        rewrite(db)
        db.close()
        rewrite(prof)
        prof.execute("PRAGMA journal_mode = DELETE")
        prof.close()

        out.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(out / "sample.apkg", "w", zipfile.ZIP_STORED) as z:
            z.writestr("meta", (tmp / "pkg/meta").read_bytes())
            z.writestr("collection.anki21b", zstd.compress(raw.read_bytes()))
            z.writestr("collection.anki2", (tmp / "pkg/collection.anki2").read_bytes())
            z.writestr("media", (tmp / "pkg/media").read_bytes())
        profile_out = out / "profile/User 1"
        profile_out.mkdir(parents=True, exist_ok=True)
        shutil.copy(tmp / "profile.anki2", profile_out / "collection.anki2")


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    main(*sys.argv[1:])
