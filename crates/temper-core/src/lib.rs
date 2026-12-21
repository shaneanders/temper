//! Everything in Temper that doesn't need GTK: the Collection and its storage,
//! Anki import, Markdown parsing, configuration, window state and start-up checks.

pub mod anki;
pub mod backup;
pub mod collection;
pub mod config;
mod guid;
pub mod html_to_md;
pub mod markdown;
pub mod practice;
pub mod safety;
pub mod startup;
pub mod state;
pub mod tags;

pub use collection::{
    Card, CardDraft, CardFilter, CardId, Collection, DeckId, DeckSummary, DeletedCard, TagUsage,
};

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
