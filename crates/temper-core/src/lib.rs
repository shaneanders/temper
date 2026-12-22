//! Everything in Temper below the web server: the Collection, its storage and
//! backups, Anki import, Markdown parsing and start-up checks.

pub mod anki;
pub mod backup;
pub mod collection;
mod guid;
pub mod html_to_md;
pub mod markdown;
pub mod practice;
pub mod safety;
pub mod startup;
pub mod tags;

pub use collection::{
    Card, CardDraft, CardFilter, CardId, Collection, DeckId, DeckSummary, TagUsage,
};

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
