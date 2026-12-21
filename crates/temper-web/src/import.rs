//! Importing an uploaded Anki Package.

use std::io::Write;

use axum::extract::State;
use axum::extract::multipart::{Multipart, MultipartError};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use maud::html;
use temper_core::anki::{self, ImportSummary};
use tempfile::NamedTempFile;

use crate::pages::{cards_label, page, sentence};
use crate::routes::{App, Page, Problem, ok};

/// The largest upload accepted. A package carries all of Anki's media, which
/// Temper leaves out, so it can be far bigger than its Cards.
pub const MAX_BYTES: usize = 2 << 30;

pub async fn form() -> Page {
    ok(form_page(None))
}

pub async fn upload(State(app): State<App>, multipart: Multipart) -> Result<Response, Problem> {
    let refused = |status: StatusCode, why: &str| {
        Ok((status, Html(form_page(Some(why)).into_string())).into_response())
    };
    let file = match receive(multipart).await {
        Ok(Some(file)) => file,
        Ok(None) => return refused(StatusCode::UNPROCESSABLE_ENTITY, "Choose a file first."),
        Err(Failed::Upload(e)) if e.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            return refused(
                e.status(),
                "That file is over 2 GB. In Anki, export it again without media.",
            );
        }
        Err(Failed::Upload(e)) => {
            return refused(e.status(), "The upload was cut short. Try it again.");
        }
        Err(Failed::Storage(e)) => {
            eprintln!("error: couldn't store an upload: {e}");
            return refused(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Temper couldn't store the upload. The server's log has the details.",
            );
        }
    };
    // It's all or nothing, so a package that fails part way changes nothing.
    let result =
        tokio::task::spawn_blocking(move || anki::import_package(&app.collection(), file.path()))
            .await;
    match result {
        Ok(Ok(summary)) => Ok(Html(done_page(&summary).into_string()).into_response()),
        Ok(Err(e)) => refused(StatusCode::UNPROCESSABLE_ENTITY, &sentence(&e)),
        Err(panicked) => {
            eprintln!("error: an import stopped: {panicked}");
            refused(
                StatusCode::INTERNAL_SERVER_ERROR,
                "The import stopped unexpectedly, and nothing was added.",
            )
        }
    }
}

enum Failed {
    Upload(MultipartError),
    Storage(std::io::Error),
}

/// Streams the form's file to a temporary one, which is deleted when dropped.
/// `None` if no file was chosen.
async fn receive(mut multipart: Multipart) -> Result<Option<NamedTempFile>, Failed> {
    while let Some(mut field) = multipart.next_field().await.map_err(Failed::Upload)? {
        if field.name() != Some("package") {
            continue;
        }
        let mut file = NamedTempFile::new().map_err(Failed::Storage)?;
        let mut empty = true;
        while let Some(chunk) = field.chunk().await.map_err(Failed::Upload)? {
            empty &= chunk.is_empty();
            file.write_all(&chunk).map_err(Failed::Storage)?;
        }
        return Ok((!empty).then_some(file));
    }
    Ok(None)
}

fn form_page(problem: Option<&str>) -> maud::Html {
    page(
        "Import from Anki",
        html! {
            header.bar {
                a.back href="/" aria-label="All Decks" { "‹" }
                h1 { "Import from Anki" }
            }
            main {
                @if let Some(why) = problem { p.problem role="alert" { (why) } }
                p {
                    "Choose an Anki Package (" code { ".apkg" } " or " code { ".colpkg" } "). "
                    "In Anki, make one with File → Export, and leave “Support older Anki versions” unticked."
                }
                form method="post" enctype="multipart/form-data" data-busy="Importing…" {
                    input type="file" name="package" required accept=".apkg,.colpkg" aria-label="Anki Package";
                    div.actions { button.button.primary { "Import" } }
                }
                p.dim {
                    "Cards you’ve imported before are left as they are. Pictures and sound are replaced by their file names, and Cloze notes are left out."
                }
            }
        },
    )
}

fn done_page(s: &ImportSummary) -> maud::Html {
    page(
        "Import from Anki",
        html! {
            header.bar {
                a.back href="/" aria-label="All Decks" { "‹" }
                h1 { "Import finished" }
            }
            main {
                h2 { "Added " (cards_label(s.cards_added)) }
                ul {
                    @if !s.decks_created.is_empty() {
                        li { "New Decks: " (s.decks_created.join(", ")) }
                    }
                    @if s.already_imported > 0 {
                        li { (cards_label(s.already_imported)) " imported before, left as they are" }
                    }
                    @if s.reviews_imported > 0 {
                        li { "Past Reviews kept: " (s.reviews_imported) }
                    }
                    @if s.media_replaced > 0 {
                        li { "Pictures and sounds replaced by their file names: " (s.media_replaced) }
                    }
                    @for (why, n) in &s.skipped {
                        li { "Left out: " (n) " " (why) }
                    }
                }
                div.actions { a.button.primary href="/" { "See your Decks" } }
            }
        },
    )
}
