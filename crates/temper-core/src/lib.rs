//! Everything in Temper that doesn't need GTK, starting with the Collection
//! and its storage.

pub mod collection;
mod guid;
pub mod markdown;
pub mod tags;

pub use collection::{Card, CardDraft, CardFilter, CardId, Collection, DeckId, DeckSummary, DeletedCard, TagUsage};

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
