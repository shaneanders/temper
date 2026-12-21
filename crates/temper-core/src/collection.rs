//! The Collection: all of a person's Decks, Cards and Tags, stored in one
//! SQLite file (see docs/adr/0002).

use std::collections::HashMap;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};

use crate::guid::new_guid;
use crate::now_ms;
use crate::tags::tag_key;

pub type DeckId = i64;
pub type CardId = i64;

/// File name of the Collection database inside the Data Directory.
pub const DB_FILE: &str = "collection.db";

const SCHEMA_VERSION: i64 = 1;

const SCHEMA: &str = "
CREATE TABLE meta (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
CREATE TABLE decks (
  id          INTEGER PRIMARY KEY,
  guid        TEXT NOT NULL UNIQUE,
  name        TEXT NOT NULL,
  name_key    TEXT NOT NULL UNIQUE,
  created_ms  INTEGER NOT NULL,
  modified_ms INTEGER NOT NULL
);
CREATE TABLE cards (
  id          INTEGER PRIMARY KEY,
  guid        TEXT NOT NULL UNIQUE,
  deck_id     INTEGER NOT NULL REFERENCES decks(id) ON DELETE CASCADE,
  front       TEXT NOT NULL,
  back        TEXT NOT NULL,
  created_ms  INTEGER NOT NULL,
  modified_ms INTEGER NOT NULL
);
CREATE INDEX cards_by_deck ON cards(deck_id, created_ms);
CREATE TABLE tags (
  id       INTEGER PRIMARY KEY,
  name     TEXT NOT NULL,
  name_key TEXT NOT NULL UNIQUE
);
CREATE TABLE card_tags (
  card_id INTEGER NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
  tag_id  INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
  PRIMARY KEY (card_id, tag_id)
);
CREATE TABLE reviews (
  id          INTEGER PRIMARY KEY,
  card_id     INTEGER NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
  reviewed_ms INTEGER NOT NULL,
  rating      INTEGER NOT NULL,
  duration_ms INTEGER NOT NULL,
  kind        INTEGER NOT NULL
);
CREATE INDEX reviews_by_card ON reviews(card_id, reviewed_ms);
";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Db(#[from] rusqlite::Error),
    #[error("a deck named “{0}” already exists")]
    DuplicateDeck(String),
    #[error("a deck needs a name")]
    EmptyDeckName,
    #[error("a card needs a front")]
    EmptyFront,
    #[error("that deck or card no longer exists")]
    NotFound,
    #[error("that card has changed since it was opened")]
    Changed,
    #[error("this collection was made by a newer version of Temper (schema {0})")]
    NewerSchema(i64),
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeckSummary {
    pub id: DeckId,
    pub name: String,
    pub card_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub id: CardId,
    pub guid: String,
    pub deck_id: DeckId,
    pub front: String,
    pub back: String,
    pub tags: Vec<String>,
    pub created_ms: i64,
    pub modified_ms: i64,
}

/// What a person writes when adding or editing a Card.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardDraft {
    pub deck_id: DeckId,
    pub front: String,
    pub back: String,
    pub tags: Vec<String>,
}

/// Narrows a Deck's Cards: text matches the Front or Back ignoring case, and a
/// Card must carry every listed Tag.
#[derive(Debug, Clone, Default)]
pub struct CardFilter {
    pub text: String,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagUsage {
    pub name: String,
    pub count: usize,
}

/// One graded answer to a Card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    pub reviewed_ms: i64,
    /// Anki's button: 1 = Again … 4 = Easy (0 = manual reschedule).
    pub rating: i64,
    pub duration_ms: i64,
    /// Anki's review kind: 0 learn, 1 review, 2 relearn, 3 filtered, 4 manual, 5 rescheduled.
    pub kind: i64,
}

/// Everything needed to put a deleted Card back exactly as it was.
#[derive(Debug, Clone)]
pub struct DeletedCard {
    pub card: Card,
    reviews: Vec<Review>,
}

pub struct Collection {
    conn: Connection,
}

impl Collection {
    /// Creates a new, empty Collection database at `path`.
    pub fn create(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        Self::configure(&conn)?;
        conn.execute_batch(SCHEMA)?;
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        Ok(Self { conn })
    }

    /// Opens an existing Collection database.
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        Self::configure(&conn)?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(Error::NewerSchema(version));
        }
        // Fails cleanly if this isn't one of our databases.
        conn.query_row("SELECT count(*) FROM decks", [], |_| Ok(()))?;
        Ok(Self { conn })
    }

    /// An empty Collection that lives only in memory, for tests.
    pub fn in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::configure(&conn)?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    fn configure(conn: &Connection) -> Result<()> {
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.pragma_update_and_check(None, "journal_mode", "WAL", |_| Ok(()))?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Ok(())
    }

    // ----- meta -----

    pub fn meta(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// Writes a complete copy of the Collection to a new file at `path`.
    pub(crate) fn copy_to(&self, path: &Path) -> Result<()> {
        let path = path
            .to_str()
            .ok_or_else(|| rusqlite::Error::InvalidPath(path.to_path_buf()))?;
        self.conn.execute("VACUUM INTO ?1", [path])?;
        Ok(())
    }

    /// Today's date in UTC, such as "2026-12-22".
    pub(crate) fn today(&self) -> Result<String> {
        Ok(self
            .conn
            .query_row("SELECT date('now')", [], |r| r.get(0))?)
    }

    // ----- decks -----

    /// All Decks, sorted by name ignoring case.
    pub fn decks(&self) -> Result<Vec<DeckSummary>> {
        let mut stmt = self.conn.prepare(
            "SELECT d.id, d.name, (SELECT count(*) FROM cards c WHERE c.deck_id = d.id)
             FROM decks d ORDER BY d.name_key",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(DeckSummary {
                id: r.get(0)?,
                name: r.get(1)?,
                card_count: r.get::<_, i64>(2)? as usize,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn deck_name(&self, id: DeckId) -> Result<String> {
        self.conn
            .query_row("SELECT name FROM decks WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .ok_or(Error::NotFound)
    }

    pub fn find_deck(&self, name: &str) -> Result<Option<DeckId>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM decks WHERE name_key = ?1",
                [tag_key(name.trim())],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn create_deck(&self, name: &str) -> Result<DeckId> {
        let name = clean_deck_name(name)?;
        if self.find_deck(&name)?.is_some() {
            return Err(Error::DuplicateDeck(name));
        }
        let now = now_ms();
        self.conn.execute(
            "INSERT INTO decks (guid, name, name_key, created_ms, modified_ms) VALUES (?1, ?2, ?3, ?4, ?4)",
            params![new_guid(), name, tag_key(&name), now],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn rename_deck(&self, id: DeckId, name: &str) -> Result<()> {
        let name = clean_deck_name(name)?;
        if let Some(existing) = self.find_deck(&name)?
            && existing != id
        {
            return Err(Error::DuplicateDeck(name));
        }
        let n = self.conn.execute(
            "UPDATE decks SET name = ?2, name_key = ?3, modified_ms = ?4 WHERE id = ?1",
            params![id, name, tag_key(&name), now_ms()],
        )?;
        if n == 0 { Err(Error::NotFound) } else { Ok(()) }
    }

    /// Deletes a Deck together with all its Cards.
    pub fn delete_deck(&self, id: DeckId) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM decks WHERE id = ?1", [id])?;
        delete_unused_tags(&tx)?;
        tx.commit()?;
        Ok(())
    }

    // ----- cards -----

    /// A Deck's Cards that match `filter`, oldest first.
    pub fn cards(&self, deck: DeckId, filter: &CardFilter) -> Result<Vec<Card>> {
        let mut tags = self.tags_by_card(Some(deck))?;
        let mut stmt = self.conn.prepare(
            "SELECT id, guid, deck_id, front, back, created_ms, modified_ms FROM cards
             WHERE deck_id = ?1 ORDER BY created_ms, id",
        )?;
        let text = filter.text.trim().to_lowercase();
        let wanted: Vec<String> = filter.tags.iter().map(|t| tag_key(t)).collect();
        let mut out = Vec::new();
        for card in stmt.query_map([deck], card_from_row)? {
            let mut card = card?;
            card.tags = tags.remove(&card.id).unwrap_or_default();
            let text_ok = text.is_empty()
                || card.front.to_lowercase().contains(&text)
                || card.back.to_lowercase().contains(&text);
            let tags_ok = wanted
                .iter()
                .all(|w| card.tags.iter().any(|t| &tag_key(t) == w));
            if text_ok && tags_ok {
                out.push(card);
            }
        }
        Ok(out)
    }

    pub fn card(&self, id: CardId) -> Result<Card> {
        let mut card = self
            .conn
            .query_row(
                "SELECT id, guid, deck_id, front, back, created_ms, modified_ms FROM cards WHERE id = ?1",
                [id],
                card_from_row,
            )
            .optional()?
            .ok_or(Error::NotFound)?;
        card.tags = self.card_tags(id)?;
        Ok(card)
    }

    pub fn add_card(&self, draft: &CardDraft) -> Result<CardId> {
        let now = now_ms();
        let tx = self.conn.unchecked_transaction()?;
        let id = insert_card(&tx, &new_guid(), draft, now, now)?;
        tx.commit()?;
        Ok(id)
    }

    pub fn update_card(&self, id: CardId, draft: &CardDraft) -> Result<()> {
        self.write_card(id, draft, None)
    }

    /// Updates a Card only if its `modified_ms` is still the one the person
    /// started from. Otherwise fails with `Changed` and leaves it alone.
    pub fn update_card_if_unchanged(
        &self,
        id: CardId,
        draft: &CardDraft,
        modified_ms: i64,
    ) -> Result<()> {
        self.write_card(id, draft, Some(modified_ms))
    }

    fn write_card(&self, id: CardId, draft: &CardDraft, expected_ms: Option<i64>) -> Result<()> {
        check_draft(draft)?;
        let tx = self.conn.unchecked_transaction()?;
        let n = tx.execute(
            // Always moves modified_ms on, even if the clock hasn't, since it
            // tells one version of a Card from the next.
            "UPDATE cards SET deck_id = ?2, front = ?3, back = ?4,
                 modified_ms = max(?5, modified_ms + 1)
             WHERE id = ?1 AND (?6 IS NULL OR modified_ms = ?6)",
            params![
                id,
                draft.deck_id,
                draft.front,
                draft.back,
                now_ms(),
                expected_ms
            ],
        )?;
        if n == 0 {
            let exists = tx
                .query_row("SELECT 1 FROM cards WHERE id = ?1", [id], |_| Ok(()))
                .optional()?
                .is_some();
            return Err(if exists {
                Error::Changed
            } else {
                Error::NotFound
            });
        }
        set_card_tags(&tx, id, &draft.tags)?;
        delete_unused_tags(&tx)?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_card(&self, id: CardId) -> Result<DeletedCard> {
        let card = self.card(id)?;
        let reviews = self.reviews(id)?;
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM cards WHERE id = ?1", [id])?;
        delete_unused_tags(&tx)?;
        tx.commit()?;
        Ok(DeletedCard { card, reviews })
    }

    /// Puts back a Card removed by [`Collection::delete_card`], with its id,
    /// Tags and Reviews. Fails with `NotFound` if its Deck is gone too.
    pub fn restore_card(&self, deleted: &DeletedCard) -> Result<()> {
        let c = &deleted.card;
        let tx = self.conn.unchecked_transaction()?;
        let deck_exists: bool = tx.query_row(
            "SELECT count(*) FROM decks WHERE id = ?1",
            [c.deck_id],
            |r| r.get::<_, i64>(0),
        )? > 0;
        if !deck_exists {
            return Err(Error::NotFound);
        }
        tx.execute(
            "INSERT INTO cards (id, guid, deck_id, front, back, created_ms, modified_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                c.id,
                c.guid,
                c.deck_id,
                c.front,
                c.back,
                c.created_ms,
                c.modified_ms
            ],
        )?;
        set_card_tags(&tx, c.id, &c.tags)?;
        for r in &deleted.reviews {
            insert_review(&tx, c.id, r)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Whether another Card in the Deck has exactly this Front.
    pub fn has_duplicate_front(
        &self,
        deck: DeckId,
        front: &str,
        except: Option<CardId>,
    ) -> Result<bool> {
        let n: i64 = self.conn.query_row(
            "SELECT count(*) FROM cards WHERE deck_id = ?1 AND trim(front) = ?2 AND id != ?3",
            params![deck, front.trim(), except.unwrap_or(-1)],
            |r| r.get(0),
        )?;
        Ok(n > 0)
    }

    // ----- tags & reviews -----

    /// Every Tag in use, most used first.
    pub fn tags(&self) -> Result<Vec<TagUsage>> {
        let mut stmt = self.conn.prepare(
            "SELECT t.name, count(*) FROM tags t JOIN card_tags ct ON ct.tag_id = t.id
             GROUP BY t.id ORDER BY count(*) DESC, t.name_key",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(TagUsage {
                name: r.get(0)?,
                count: r.get::<_, i64>(1)? as usize,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn reviews(&self, card: CardId) -> Result<Vec<Review>> {
        let mut stmt = self.conn.prepare(
            "SELECT reviewed_ms, rating, duration_ms, kind FROM reviews WHERE card_id = ?1 ORDER BY reviewed_ms, id",
        )?;
        let rows = stmt.query_map([card], |r| {
            Ok(Review {
                reviewed_ms: r.get(0)?,
                rating: r.get(1)?,
                duration_ms: r.get(2)?,
                kind: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    // ----- used by import -----

    pub(crate) fn transaction(&self) -> Result<rusqlite::Transaction<'_>> {
        Ok(self.conn.unchecked_transaction()?)
    }

    pub(crate) fn card_guid_exists(&self, guid: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row("SELECT count(*) FROM cards WHERE guid = ?1", [guid], |r| {
                r.get::<_, i64>(0)
            })?
            > 0)
    }

    /// Inserts a Card with a given GUID; the caller owns the transaction.
    pub(crate) fn insert_card(
        &self,
        guid: &str,
        draft: &CardDraft,
        created_ms: i64,
        modified_ms: i64,
    ) -> Result<CardId> {
        insert_card(&self.conn, guid, draft, created_ms, modified_ms)
    }

    pub(crate) fn insert_review(&self, card: CardId, review: &Review) -> Result<()> {
        insert_review(&self.conn, card, review)
    }

    fn card_tags(&self, card: CardId) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT t.name FROM card_tags ct JOIN tags t ON t.id = ct.tag_id WHERE ct.card_id = ?1 ORDER BY ct.rowid",
        )?;
        let rows = stmt.query_map([card], |r| r.get(0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    fn tags_by_card(&self, deck: Option<DeckId>) -> Result<HashMap<CardId, Vec<String>>> {
        let mut stmt = self.conn.prepare(
            "SELECT ct.card_id, t.name FROM card_tags ct
             JOIN tags t ON t.id = ct.tag_id JOIN cards c ON c.id = ct.card_id
             WHERE ?1 IS NULL OR c.deck_id = ?1 ORDER BY ct.rowid",
        )?;
        let mut map: HashMap<CardId, Vec<String>> = HashMap::new();
        for row in stmt.query_map([deck], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })? {
            let (card, tag) = row?;
            map.entry(card).or_default().push(tag);
        }
        Ok(map)
    }
}

fn card_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Card> {
    Ok(Card {
        id: r.get(0)?,
        guid: r.get(1)?,
        deck_id: r.get(2)?,
        front: r.get(3)?,
        back: r.get(4)?,
        tags: Vec::new(),
        created_ms: r.get(5)?,
        modified_ms: r.get(6)?,
    })
}

fn insert_card(
    conn: &Connection,
    guid: &str,
    draft: &CardDraft,
    created_ms: i64,
    modified_ms: i64,
) -> Result<CardId> {
    check_draft(draft)?;
    conn.execute(
        "INSERT INTO cards (guid, deck_id, front, back, created_ms, modified_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![guid, draft.deck_id, draft.front, draft.back, created_ms, modified_ms],
    )?;
    let id = conn.last_insert_rowid();
    set_card_tags(conn, id, &draft.tags)?;
    Ok(id)
}

fn clean_deck_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        Err(Error::EmptyDeckName)
    } else {
        Ok(name.to_string())
    }
}

fn check_draft(draft: &CardDraft) -> Result<()> {
    if draft.front.trim().is_empty() {
        Err(Error::EmptyFront)
    } else {
        Ok(())
    }
}

/// Replaces a Card's Tags. A Tag that already exists keeps its first spelling.
fn set_card_tags(conn: &Connection, card: CardId, tags: &[String]) -> Result<()> {
    conn.execute("DELETE FROM card_tags WHERE card_id = ?1", [card])?;
    for tag in tags {
        let tag = tag.trim();
        if tag.is_empty() || tag.chars().any(char::is_whitespace) {
            continue;
        }
        let key = tag_key(tag);
        conn.execute(
            "INSERT INTO tags (name, name_key) VALUES (?1, ?2) ON CONFLICT(name_key) DO NOTHING",
            params![tag, key],
        )?;
        conn.execute(
            "INSERT OR IGNORE INTO card_tags (card_id, tag_id) SELECT ?1, id FROM tags WHERE name_key = ?2",
            params![card, key],
        )?;
    }
    Ok(())
}

fn delete_unused_tags(conn: &Connection) -> Result<()> {
    conn.execute(
        "DELETE FROM tags WHERE id NOT IN (SELECT tag_id FROM card_tags)",
        [],
    )?;
    Ok(())
}

fn insert_review(conn: &Connection, card: CardId, r: &Review) -> Result<()> {
    conn.execute(
        "INSERT INTO reviews (card_id, reviewed_ms, rating, duration_ms, kind) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![card, r.reviewed_ms, r.rating, r.duration_ms, r.kind],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(deck: DeckId, front: &str, tags: &[&str]) -> CardDraft {
        CardDraft {
            deck_id: deck,
            front: front.into(),
            back: "back".into(),
            tags: tags.iter().map(|t| t.to_string()).collect(),
        }
    }

    #[test]
    fn deck_names_are_unique_ignoring_case() {
        let c = Collection::in_memory().unwrap();
        let a = c.create_deck("Docker").unwrap();
        assert!(matches!(
            c.create_deck(" docker "),
            Err(Error::DuplicateDeck(_))
        ));
        assert!(matches!(c.create_deck("  "), Err(Error::EmptyDeckName)));
        let b = c.create_deck("Linux").unwrap();
        assert!(matches!(
            c.rename_deck(b, "DOCKER"),
            Err(Error::DuplicateDeck(_))
        ));
        c.rename_deck(a, "docker").unwrap();
        assert_eq!(c.deck_name(a).unwrap(), "docker");
    }

    #[test]
    fn tags_keep_their_first_spelling_and_vanish_when_unused() {
        let c = Collection::in_memory().unwrap();
        let d = c.create_deck("D").unwrap();
        let one = c.add_card(&draft(d, "one", &["Linux"])).unwrap();
        let two = c.add_card(&draft(d, "two", &["linux", "shell"])).unwrap();
        assert_eq!(c.card(two).unwrap().tags, vec!["Linux", "shell"]);
        assert_eq!(
            c.tags().unwrap(),
            vec![
                TagUsage {
                    name: "Linux".into(),
                    count: 2
                },
                TagUsage {
                    name: "shell".into(),
                    count: 1
                }
            ]
        );
        c.delete_card(two).unwrap();
        c.update_card(one, &draft(d, "one", &[])).unwrap();
        assert!(c.tags().unwrap().is_empty());
    }

    #[test]
    fn filtering_matches_text_ignoring_case_and_requires_all_tags() {
        let c = Collection::in_memory().unwrap();
        let d = c.create_deck("D").unwrap();
        c.add_card(&draft(d, "What is systemd?", &["linux", "systemd"]))
            .unwrap();
        c.add_card(&draft(d, "What is ARG?", &["docker", "linux"]))
            .unwrap();
        let fronts = |f: CardFilter| {
            c.cards(d, &f)
                .unwrap()
                .into_iter()
                .map(|c| c.front)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            fronts(CardFilter {
                text: "SYSTEMD".into(),
                tags: vec![]
            }),
            vec!["What is systemd?"]
        );
        assert_eq!(
            fronts(CardFilter {
                text: "".into(),
                tags: vec!["Linux".into()]
            })
            .len(),
            2
        );
        assert_eq!(
            fronts(CardFilter {
                text: "".into(),
                tags: vec!["linux".into(), "docker".into()]
            }),
            vec!["What is ARG?"]
        );
    }

    #[test]
    fn a_stale_update_is_refused_and_changes_nothing() {
        let c = Collection::in_memory().unwrap();
        let deck = c.create_deck("D").unwrap();
        let id = c.add_card(&draft(deck, "one", &["a"])).unwrap();
        let opened = c.card(id).unwrap().modified_ms;
        // Two saves within a millisecond still count as different versions.
        c.update_card_if_unchanged(id, &draft(deck, "two", &["b"]), opened)
            .unwrap();
        assert!(matches!(
            c.update_card_if_unchanged(id, &draft(deck, "three", &["c"]), opened),
            Err(Error::Changed)
        ));
        let card = c.card(id).unwrap();
        assert_eq!((card.front.as_str(), card.tags), ("two", vec!["b".into()]));
        assert!(matches!(
            c.update_card_if_unchanged(99, &draft(deck, "x", &[]), opened),
            Err(Error::NotFound)
        ));
    }

    #[test]
    fn deleted_cards_come_back_with_tags_and_reviews() {
        let c = Collection::in_memory().unwrap();
        let d = c.create_deck("D").unwrap();
        let id = c.add_card(&draft(d, "front", &["a"])).unwrap();
        let review = Review {
            reviewed_ms: 5,
            rating: 3,
            duration_ms: 1200,
            kind: 1,
        };
        c.insert_review(id, &review).unwrap();
        let before = c.card(id).unwrap();
        let deleted = c.delete_card(id).unwrap();
        assert!(matches!(c.card(id), Err(Error::NotFound)));
        c.restore_card(&deleted).unwrap();
        assert_eq!(c.card(id).unwrap(), before);
        assert_eq!(c.reviews(id).unwrap(), vec![review]);
    }

    #[test]
    fn deleting_a_deck_deletes_its_cards() {
        let c = Collection::in_memory().unwrap();
        let d = c.create_deck("D").unwrap();
        let id = c.add_card(&draft(d, "front", &["a"])).unwrap();
        c.delete_deck(d).unwrap();
        assert!(matches!(c.card(id), Err(Error::NotFound)));
        assert!(c.tags().unwrap().is_empty());
    }

    #[test]
    fn front_is_required_and_duplicates_are_detectable() {
        let c = Collection::in_memory().unwrap();
        let d = c.create_deck("D").unwrap();
        assert!(matches!(
            c.add_card(&draft(d, "  ", &[])),
            Err(Error::EmptyFront)
        ));
        let id = c.add_card(&draft(d, "Same", &[])).unwrap();
        assert!(c.has_duplicate_front(d, " Same ", None).unwrap());
        assert!(!c.has_duplicate_front(d, "Same", Some(id)).unwrap());
    }
}
