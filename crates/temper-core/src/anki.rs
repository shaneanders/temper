//! Importing from Anki: Anki Packages (`.apkg`, `.colpkg`) in Anki's current
//! format, and Anki Profiles on this machine.
//!
//! Each Anki Note of a non-Cloze note type becomes one Card (Front = first
//! field, Back = second). Cloze and Image Occlusion notes are skipped. Anki's
//! review history is kept; its scheduling state is not.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use crate::collection::{self, CardDraft, CardId, Collection, DeckId, Review};
use crate::html_to_md;

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("couldn't read the file: {0}")]
    Io(#[from] std::io::Error),
    #[error("this isn't an Anki package")]
    NotAnkiPackage,
    #[error(
        "this package uses Anki's legacy format. In Anki, export it again with “Support older Anki versions” unticked."
    )]
    LegacyPackage,
    #[error("this package unpacks to more than 4 GB of cards")]
    TooBig,
    #[error("the Anki data couldn't be read: {0}")]
    AnkiDb(#[from] rusqlite::Error),
    #[error(transparent)]
    Collection(#[from] collection::Error),
}

/// A shared package could be made to unpack to more than the disk holds. This
/// is far beyond any real one, since media isn't counted.
const MAX_UNPACKED: u64 = 4 << 30;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportSummary {
    pub cards_added: usize,
    pub already_imported: usize,
    /// Notes left out, by reason (e.g. the note type "Cloze").
    pub skipped: BTreeMap<String, usize>,
    pub decks_created: Vec<String>,
    pub reviews_imported: usize,
    pub media_replaced: usize,
}

/// An Anki Profile found on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnkiProfile {
    pub name: String,
    pub dir: PathBuf,
    pub note_count: usize,
}

/// Where Anki keeps its profiles: `$XDG_DATA_HOME/Anki2` on the host, even when
/// Temper runs in a Flatpak sandbox with its own `XDG_DATA_HOME`.
pub fn anki_base_dir(env: &crate::config::Env) -> PathBuf {
    env.host_data_home().join("Anki2")
}

/// Anki Profiles under `base`, by name.
pub fn find_profiles(base: &Path) -> Vec<AnkiProfile> {
    let Ok(entries) = std::fs::read_dir(base) else {
        return Vec::new();
    };
    let mut profiles: Vec<AnkiProfile> = entries
        .flatten()
        .filter(|e| e.path().join("collection.anki2").is_file())
        .filter_map(|e| {
            let dir = e.path();
            let snapshot = ProfileSnapshot::take(&dir).ok()?;
            let note_count = snapshot
                .conn
                .query_row("SELECT count(*) FROM notes", [], |r| r.get::<_, i64>(0))
                .ok()?;
            Some(AnkiProfile {
                name: e.file_name().to_string_lossy().into_owned(),
                dir,
                note_count: note_count as usize,
            })
        })
        .collect();
    profiles.sort_by(|a, b| a.name.cmp(&b.name));
    profiles
}

pub fn import_package(collection: &Collection, path: &Path) -> Result<ImportSummary, ImportError> {
    let file = std::fs::File::open(path)?;
    let mut zip = zip::ZipArchive::new(file).map_err(|_| ImportError::NotAnkiPackage)?;
    let names: Vec<String> = zip
        .file_names()
        .filter_map(|n| n.ok().map(|n| n.to_string()))
        .collect();
    let version = match zip.by_name("meta") {
        Ok(mut meta) => {
            let mut bytes = Vec::new();
            meta.read_to_end(&mut bytes)?;
            package_version(&bytes)
        }
        Err(_) => 1,
    };
    let has = |n: &str| names.iter().any(|x| x == n);
    if version < 3 || !has("collection.anki21b") {
        return Err(if has("collection.anki2") || has("collection.anki21") {
            ImportError::LegacyPackage
        } else {
            ImportError::NotAnkiPackage
        });
    }
    let mut entry = zip
        .by_name("collection.anki21b")
        .map_err(|_| ImportError::NotAnkiPackage)?;
    let mut db = tempfile::NamedTempFile::new()?;
    let mut unpacked = zstd::Decoder::new(&mut entry)?.take(MAX_UNPACKED + 1);
    if std::io::copy(&mut unpacked, db.as_file_mut())? > MAX_UNPACKED {
        return Err(ImportError::TooBig);
    }
    let conn = open_anki_db(db.path(), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    import_from(collection, &conn)
}

pub fn import_profile(
    collection: &Collection,
    profile_dir: &Path,
) -> Result<ImportSummary, ImportError> {
    let snapshot = ProfileSnapshot::take(profile_dir)?;
    import_from(collection, &snapshot.conn)
}

/// A private copy of a profile's database, so a running Anki (which keeps
/// its database locked) is neither blocked nor disturbed.
struct ProfileSnapshot {
    conn: Connection,
    _dir: tempfile::TempDir,
}

impl ProfileSnapshot {
    fn take(profile_dir: &Path) -> Result<Self, ImportError> {
        let dir = tempfile::tempdir()?;
        for suffix in ["", "-wal"] {
            let src = profile_dir.join(format!("collection.anki2{suffix}"));
            if src.exists() {
                std::fs::copy(&src, dir.path().join(format!("collection.anki2{suffix}")))?;
            }
        }
        let conn = open_anki_db(
            &dir.path().join("collection.anki2"),
            OpenFlags::SQLITE_OPEN_READ_WRITE,
        )?;
        Ok(Self { conn, _dir: dir })
    }
}

/// The `version` field (protobuf field 1) of a package's `meta` entry.
fn package_version(meta: &[u8]) -> u64 {
    if meta.first() != Some(&0x08) {
        return 0;
    }
    read_varint(&meta[1..]).unwrap_or(0)
}

fn read_varint(bytes: &[u8]) -> Option<u64> {
    let mut value = 0u64;
    for (i, b) in bytes.iter().take(10).enumerate() {
        value |= u64::from(b & 0x7f) << (7 * i);
        if b & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

fn open_anki_db(path: &Path, flags: OpenFlags) -> Result<Connection, ImportError> {
    let conn = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    // Anki's schema sorts names with a custom collation.
    conn.create_collation("unicase", |a: &str, b: &str| {
        a.to_lowercase().cmp(&b.to_lowercase())
    })?;
    let has_notetypes: i64 = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE name = 'notetypes'",
        [],
        |r| r.get(0),
    )?;
    if has_notetypes == 0 {
        return Err(ImportError::LegacyPackage);
    }
    Ok(conn)
}

struct NoteType {
    name: String,
    cloze: bool,
}

fn import_from(collection: &Collection, anki: &Connection) -> Result<ImportSummary, ImportError> {
    let mut note_types: HashMap<i64, NoteType> = HashMap::new();
    for row in anki
        .prepare("SELECT id, name, config FROM notetypes")?
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Vec<u8>>(2)?,
            ))
        })?
    {
        let (id, name, config) = row?;
        // NotetypeConfig.kind is field 1; 1 means Cloze (Image Occlusion is Cloze too).
        let cloze = config.first() == Some(&0x08) && read_varint(&config[1..]) == Some(1);
        note_types.insert(id, NoteType { name, cloze });
    }

    let mut deck_names: HashMap<i64, String> = HashMap::new();
    for row in anki
        .prepare("SELECT id, name FROM decks")?
        .query_map([], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))?
    {
        let (id, name) = row?;
        // Anki stores the `::` between deck levels as \x1f.
        deck_names.insert(id, name.replace('\x1f', "::"));
    }

    // A note's Deck is the Deck of its first card (its home deck if the card
    // is in a filtered deck).
    let mut note_deck: HashMap<i64, i64> = HashMap::new();
    let mut card_note: HashMap<i64, i64> = HashMap::new();
    for row in anki
        .prepare("SELECT id, nid, did, odid FROM cards ORDER BY nid, ord")?
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?
    {
        let (cid, nid, did, odid) = row?;
        card_note.insert(cid, nid);
        note_deck
            .entry(nid)
            .or_insert(if odid != 0 { odid } else { did });
    }

    let mut summary = ImportSummary::default();
    let mut deck_ids: HashMap<String, DeckId> = HashMap::new();
    let mut imported: HashMap<i64, CardId> = HashMap::new();
    let tx = collection.transaction()?;

    let mut notes = anki.prepare("SELECT id, guid, mid, mod, tags, flds FROM notes ORDER BY id")?;
    let rows = notes.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
        ))
    })?;
    for row in rows {
        let (nid, guid, mid, modified_secs, tags, fields) = row?;
        let skip = |summary: &mut ImportSummary, why: String| {
            *summary.skipped.entry(why).or_insert(0) += 1
        };
        match note_types.get(&mid) {
            Some(t) if t.cloze => {
                skip(&mut summary, format!("{} notes", t.name));
                continue;
            }
            None => {
                skip(&mut summary, "notes of an unknown type".into());
                continue;
            }
            Some(_) => {}
        }
        if collection.card_guid_exists(&guid)? {
            summary.already_imported += 1;
            continue;
        }
        let mut fields = fields.split('\x1f');
        let front = html_to_md::convert(fields.next().unwrap_or(""));
        let back = html_to_md::convert(fields.next().unwrap_or(""));
        if front.markdown.trim().is_empty() {
            skip(&mut summary, "notes with an empty front".into());
            continue;
        }
        summary.media_replaced += front.media_replaced + back.media_replaced;

        let deck_name = note_deck
            .get(&nid)
            .and_then(|d| deck_names.get(d))
            .cloned()
            .unwrap_or_else(|| "Default".into());
        let deck_id = match deck_ids.get(&deck_name.to_lowercase()) {
            Some(id) => *id,
            None => {
                let id = match collection.find_deck(&deck_name)? {
                    Some(id) => id,
                    None => {
                        summary.decks_created.push(deck_name.clone());
                        collection.create_deck(&deck_name)?
                    }
                };
                deck_ids.insert(deck_name.to_lowercase(), id);
                id
            }
        };

        let draft = CardDraft {
            deck_id,
            front: front.markdown,
            back: back.markdown,
            tags: tags.split_whitespace().map(str::to_string).collect(),
        };
        // Anki note ids are creation times in milliseconds.
        let card = collection.insert_card(&guid, &draft, nid, modified_secs * 1000)?;
        imported.insert(nid, card);
        summary.cards_added += 1;
    }

    let mut revlog = anki.prepare("SELECT id, cid, ease, time, type FROM revlog ORDER BY id")?;
    let reviews = revlog.query_map([], |r| {
        Ok((
            r.get::<_, i64>(1)?,
            Review {
                reviewed_ms: r.get(0)?,
                rating: r.get(2)?,
                duration_ms: r.get(3)?,
                kind: r.get(4)?,
            },
        ))
    })?;
    for row in reviews {
        let (cid, review) = row?;
        if let Some(card) = card_note.get(&cid).and_then(|nid| imported.get(nid)) {
            collection.insert_review(*card, &review)?;
            summary.reviews_imported += 1;
        }
    }

    tx.commit().map_err(collection::Error::from)?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_package_versions() {
        assert_eq!(package_version(&[0x08, 0x03]), 3);
        assert_eq!(package_version(&[]), 0);
        assert_eq!(read_varint(&[0x96, 0x01]), Some(150));
    }

    fn env(host_xdg_data_home: Option<&str>) -> crate::config::Env {
        crate::config::Env {
            home: PathBuf::from("/home/a"),
            xdg_config_home: None,
            xdg_data_home: Some(PathBuf::from("/home/a/.var/app/x/data")),
            xdg_state_home: None,
            host_xdg_data_home: host_xdg_data_home.map(PathBuf::from),
        }
    }

    #[test]
    fn anki_base_dir_is_outside_the_flatpak_sandbox() {
        assert_eq!(
            anki_base_dir(&env(Some("/home/a/.local/share"))),
            Path::new("/home/a/.local/share/Anki2")
        );
    }

    #[test]
    fn anki_base_dir_uses_xdg_data_home_outside_flatpak() {
        assert_eq!(
            anki_base_dir(&env(None)),
            Path::new("/home/a/.var/app/x/data/Anki2")
        );
    }
}
