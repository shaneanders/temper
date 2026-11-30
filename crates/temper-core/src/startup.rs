//! Opening the Data Directory on start-up.

use std::path::{Path, PathBuf};

use crate::collection::{self, Collection, DB_FILE};

#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("{} isn't a folder", .0.display())]
    NotADirectory(PathBuf),
    #[error(
        "{} already contains files that aren't a Temper collection ({}). Choose an empty folder for data_dir, or move those files.",
        .dir.display(), .entries.join(", ")
    )]
    NotACollection { dir: PathBuf, entries: Vec<String> },
    #[error("couldn't create {}: {source}", .dir.display())]
    Create {
        dir: PathBuf,
        source: std::io::Error,
    },
    #[error("couldn't open the collection in {}: {source}", .dir.display())]
    Collection {
        dir: PathBuf,
        source: collection::Error,
    },
}

pub struct Opened {
    pub collection: Collection,
    /// True when this start created a brand new Collection.
    pub created: bool,
}

const PROFILE_OFFER_KEY: &str = "anki_profile_offer";

/// Opens the Collection in `dir`, creating it if `dir` is missing or empty.
/// A non-empty folder without a Collection is left alone.
pub fn open_or_create(dir: &Path) -> Result<Opened, OpenError> {
    let collection_err = |source| OpenError::Collection {
        dir: dir.to_path_buf(),
        source,
    };
    let db = dir.join(DB_FILE);
    if db.exists() {
        return Ok(Opened {
            collection: Collection::open(&db).map_err(collection_err)?,
            created: false,
        });
    }
    if dir.exists() {
        if !dir.is_dir() {
            return Err(OpenError::NotADirectory(dir.to_path_buf()));
        }
        let mut entries: Vec<String> = std::fs::read_dir(dir)
            .map_err(|source| OpenError::Create {
                dir: dir.to_path_buf(),
                source,
            })?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        if !entries.is_empty() {
            entries.sort();
            entries.truncate(5);
            return Err(OpenError::NotACollection {
                dir: dir.to_path_buf(),
                entries,
            });
        }
    }
    std::fs::create_dir_all(dir).map_err(|source| OpenError::Create {
        dir: dir.to_path_buf(),
        source,
    })?;
    let collection = Collection::create(&db).map_err(collection_err)?;
    collection
        .set_meta(PROFILE_OFFER_KEY, "pending")
        .map_err(collection_err)?;
    Ok(Opened {
        collection,
        created: true,
    })
}

/// Whether the one-time "import your Anki profile" offer is still open.
pub fn profile_offer_pending(collection: &Collection) -> bool {
    matches!(collection.meta(PROFILE_OFFER_KEY), Ok(Some(v)) if v == "pending")
}

pub fn close_profile_offer(collection: &Collection) {
    let _ = collection.set_meta(PROFILE_OFFER_KEY, "done");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_then_reopens() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("temper");
        let first = open_or_create(&dir).unwrap();
        assert!(first.created);
        assert!(profile_offer_pending(&first.collection));
        close_profile_offer(&first.collection);
        drop(first);
        let again = open_or_create(&dir).unwrap();
        assert!(!again.created);
        assert!(!profile_offer_pending(&again.collection));
    }

    #[test]
    fn an_empty_existing_folder_is_used() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(open_or_create(tmp.path()).unwrap().created);
    }

    #[test]
    fn a_folder_with_other_files_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("notes.txt"), "hi").unwrap();
        let err = open_or_create(tmp.path()).err().unwrap();
        assert!(
            matches!(err, OpenError::NotACollection { ref entries, .. } if entries == &["notes.txt"])
        );
    }
}
