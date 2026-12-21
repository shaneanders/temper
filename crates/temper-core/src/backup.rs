//! Daily snapshots of the Collection, kept in `backups/` in the Data Directory.
//!
//! Each is a complete Collection database that Temper never keeps open, so
//! it's safe to copy or sync (see docs/adr/0002).

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::collection::{self, Collection};

/// Folder inside the Data Directory that holds the snapshots.
pub const DIR: &str = "backups";

/// How many days' snapshots are kept.
pub const KEEP: usize = 14;

#[derive(Debug, thiserror::Error)]
pub enum BackupError {
    #[error("{}: {source}", .path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error(transparent)]
    Collection(#[from] collection::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// The day it was taken, in UTC, such as "2026-12-22".
    pub day: String,
    pub path: PathBuf,
    pub taken: SystemTime,
}

/// Takes today's snapshot unless there already is one, then deletes all but
/// the newest [`KEEP`]. Returns the snapshot if it took one.
pub fn daily(collection: &Collection, dir: &Path) -> Result<Option<PathBuf>, BackupError> {
    on_day(collection, dir, &collection.today()?)
}

fn on_day(collection: &Collection, dir: &Path, day: &str) -> Result<Option<PathBuf>, BackupError> {
    std::fs::create_dir_all(dir).map_err(at(dir))?;
    let path = dir.join(format!("collection-{day}.db"));
    if path.exists() {
        return Ok(None);
    }
    // Written under another name first, so a snapshot that was cut short is
    // never taken for a whole one.
    let partial = dir.join("snapshot.partial");
    match std::fs::remove_file(&partial) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(at(&partial)(e)),
        _ => {}
    }
    collection.copy_to(&partial)?;
    std::fs::File::open(&partial)
        .and_then(|f| f.sync_all())
        .map_err(at(&partial))?;
    std::fs::rename(&partial, &path).map_err(at(&path))?;

    for old in list(dir)?.iter().rev().skip(KEEP) {
        std::fs::remove_file(&old.path).map_err(at(&old.path))?;
    }
    Ok(Some(path))
}

/// The newest snapshot in `dir`, if there is one.
pub fn latest(dir: &Path) -> Result<Option<Snapshot>, BackupError> {
    if !dir.exists() {
        return Ok(None);
    }
    Ok(list(dir)?.pop())
}

/// Every snapshot in `dir`, oldest first. Any other file there is left out, so
/// it's never deleted either.
fn list(dir: &Path) -> Result<Vec<Snapshot>, BackupError> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(at(dir))? {
        let entry = entry.map_err(at(dir))?;
        let name = entry.file_name();
        let day = name
            .to_str()
            .and_then(|n| n.strip_prefix("collection-")?.strip_suffix(".db"))
            .filter(|d| is_day(d));
        if let Some(day) = day {
            let path = entry.path();
            let taken = entry
                .metadata()
                .and_then(|m| m.modified())
                .map_err(at(&path))?;
            found.push(Snapshot {
                day: day.to_string(),
                path,
                taken,
            });
        }
    }
    found.sort_by(|a, b| a.day.cmp(&b.day));
    Ok(found)
}

fn is_day(s: &str) -> bool {
    s.len() == 10
        && s.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        })
}

fn at(path: &Path) -> impl FnOnce(std::io::Error) -> BackupError + use<> {
    let path = path.to_path_buf();
    |source| BackupError::Io { path, source }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CardDraft, CardFilter};

    #[test]
    fn a_snapshot_opens_as_the_collection_it_was_taken_from() {
        let tmp = tempfile::tempdir().unwrap();
        let c = Collection::create(&tmp.path().join("collection.db")).unwrap();
        let deck_id = c.create_deck("D").unwrap();
        let card = |front: &str| CardDraft {
            deck_id,
            front: front.into(),
            tags: vec!["t".into()],
            ..Default::default()
        };
        c.add_card(&card("before")).unwrap();
        let dir = tmp.path().join(DIR);
        let path = daily(&c, &dir).unwrap().expect("took one");
        c.add_card(&card("after")).unwrap();
        // Once a day is enough.
        assert_eq!(daily(&c, &dir).unwrap(), None);

        let copy = Collection::open(&path).unwrap();
        let cards = copy.cards(deck_id, &CardFilter::default()).unwrap();
        assert_eq!(cards.len(), 1);
        assert_eq!(
            (cards[0].front.as_str(), cards[0].tags.len()),
            ("before", 1)
        );
    }

    #[test]
    fn only_the_newest_are_kept_and_other_files_are_left_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let c = Collection::in_memory().unwrap();
        std::fs::write(tmp.path().join("collection-before-exam.db"), "mine").unwrap();
        // Left behind by a snapshot that was cut short.
        std::fs::write(tmp.path().join("snapshot.partial"), "junk").unwrap();
        for day in 1..=KEEP + 3 {
            on_day(&c, tmp.path(), &format!("2026-01-{day:02}")).unwrap();
        }
        let kept = list(tmp.path()).unwrap();
        assert_eq!(kept.len(), KEEP);
        assert_eq!(kept[0].day, "2026-01-04");
        assert_eq!(latest(tmp.path()).unwrap().unwrap().day, "2026-01-17");
        assert!(tmp.path().join("collection-before-exam.db").exists());
        assert!(!tmp.path().join("snapshot.partial").exists());
    }

    #[test]
    fn there_is_no_latest_before_the_first() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(latest(&tmp.path().join("nope")).unwrap(), None);
        assert_eq!(latest(tmp.path()).unwrap(), None);
    }
}
