//! The pages for changing Cards and Decks.

use maud::{Html, html};
use temper_core::markdown::plain_preview;
use temper_core::{Card, DeckId, DeckSummary, TagUsage};

use crate::edit::CardForm;
use crate::pages::{cards_label, page, tag_list, with_practice};
use crate::render::markdown;
use crate::selection::PracticeUrl;

/// Something to tell the person above the Card editor.
pub enum Notice<'a> {
    Added(&'a Card),
    Problem(String),
    /// Someone saved this version after theirs was opened.
    Changed(&'a Card),
}

fn notice(notice: &Notice) -> Html {
    match notice {
        Notice::Added(card) => html! {
            p.notice role="status" {
                "Added " a href=(format!("/cards/{}", card.id)) { (plain_preview(&card.front)) }
            }
        },
        Notice::Problem(why) => html! { p.problem role="alert" { (why) } },
        Notice::Changed(card) => html! {
            div.problem role="alert" {
                p {
                    "This Card was changed somewhere else after you opened it, so yours isn’t saved yet. "
                    "Saving again replaces the version below."
                }
                pre { (card.front) "\n\n———\n\n" (card.back) }
                @if !card.tags.is_empty() { p { "Tags: " (card.tags.join(" ")) } }
            }
        },
    }
}

pub fn card(form: &CardForm, decks: &[DeckSummary], told: Option<Notice>) -> Html {
    let (title, action) = match form.id {
        Some(id) => ("Edit Card", format!("/cards/{id}/edit")),
        None => ("Add Card", "/cards".to_string()),
    };
    let practice = form.practice.as_ref();
    let leave = match (practice, form.id, form.deck) {
        (Some(p), ..) => p.url(),
        (None, Some(id), _) => format!("/cards/{id}"),
        (None, None, Some(deck)) => format!("/decks/{deck}"),
        (None, None, None) => "/".to_string(),
    };
    // What was typed isn't saved, so leaving should ask first.
    let unsaved = matches!(told, Some(Notice::Problem(_) | Notice::Changed(_)));
    page(
        title,
        html! {
            header.bar {
                a.back href=(leave) aria-label="Leave the editor" { "‹" }
                h1 { (title) }
                @if let Some(id) = form.id {
                    a.button href=(with_practice(format!("/cards/{id}/delete"), practice)) { "Delete" }
                }
                button.button.primary form="editor" { @if form.id.is_some() { "Save" } @else { "Add" } }
            }
            main.editor {
                form #editor method="post" action=(action) data-unsaved[unsaved] {
                    @if let Some(told) = &told { (notice(told)) }
                    @if let Some(id) = form.id { input type="hidden" name="id" value=(id); }
                    input type="hidden" name="modified_ms" value=(form.modified_ms);
                    @if let Some(p) = practice { input type="hidden" name="practice" value=(p.query()); }
                    label {
                        "Deck"
                        select name="deck" {
                            @for d in decks {
                                option value=(d.id) selected[Some(d.id) == form.deck] { (d.name) }
                            }
                        }
                    }
                    // HTML drops a newline straight after <textarea>, so one is
                    // added for it to drop instead of the Card's own.
                    label {
                        "Front"
                        textarea name="front" rows="4" required autofocus[form.id.is_none()] { "\n" (form.front) }
                    }
                    label {
                        "Back"
                        textarea name="back" rows="8" { "\n" (form.back) }
                    }
                    label {
                        "Tags"
                        input #tags type="text" name="tags" value=(form.tags) placeholder="Separated by spaces"
                            autocomplete="off" autocapitalize="off" spellcheck="false"
                            hx-get="/tags" hx-trigger="input changed delay:150ms" hx-target="#suggestions"
                            hx-sync="this:replace";
                    }
                    div.tags #suggestions aria-live="polite" {}
                }
                section aria-label="Preview" hx-post="/preview" hx-include="#editor"
                    hx-trigger="load, input delay:250ms from:#editor" hx-sync="this:replace" {}
            }
        },
    )
}

pub fn preview(front: &str, back: &str, tags: &[String], duplicate: bool) -> Html {
    html! {
        @if duplicate { p.problem { "Another Card in this Deck has the same Front." } }
        article.card {
            (markdown(front))
            (tag_list(tags))
            hr;
            (markdown(back))
        }
    }
}

pub fn tag_suggestions(tags: &[&TagUsage]) -> Html {
    html! {
        @for t in tags {
            button.tag type="button" data-tag=(t.name) { (t.name) " " span.dim { (t.count) } }
        }
    }
}

pub fn delete_card(card: &Card, practice: Option<&PracticeUrl>) -> Html {
    let leave = with_practice(format!("/cards/{}/edit", card.id), practice);
    page(
        "Delete Card",
        html! {
            header.bar {
                a.back href=(leave) aria-label="Keep the Card" { "‹" }
                h1 { "Delete this Card?" }
            }
            main {
                p { "This can’t be undone." }
                form.actions method="post" action=(format!("/cards/{}/delete", card.id)) {
                    @if let Some(p) = practice { input type="hidden" name="practice" value=(p.query()); }
                    button.button.danger { "Delete Card" }
                    a.button href=(leave) { "Keep it" }
                }
                (preview(&card.front, &card.back, &card.tags, false))
            }
        },
    )
}

/// Renames a Deck. `name` is what's in the box, and `problem` why it was refused.
pub fn deck(id: DeckId, name: &str, problem: Option<&str>) -> Html {
    page(
        "Edit Deck",
        html! {
            header.bar {
                a.back href=(format!("/decks/{id}")) aria-label="Back to the Deck" { "‹" }
                h1 { "Edit Deck" }
                a.button href=(format!("/decks/{id}/delete")) { "Delete" }
            }
            main {
                form.inline method="post" {
                    input type="text" name="name" required aria-label="Deck’s name" autocomplete="off" value=(name);
                    button.button.primary { "Rename" }
                }
                @if let Some(why) = problem { p.problem role="alert" { (why) } }
            }
        },
    )
}

pub fn delete_deck(deck: &DeckSummary) -> Html {
    let leave = format!("/decks/{}", deck.id);
    page(
        "Delete Deck",
        html! {
            header.bar {
                a.back href=(leave) aria-label="Keep the Deck" { "‹" }
                h1 { "Delete “" (deck.name) "”?" }
            }
            main {
                p {
                    @if deck.card_count > 0 { "This also deletes its " strong { (cards_label(deck.card_count)) } ". " }
                    "It can’t be undone."
                }
                form.actions method="post" {
                    button.button.danger { "Delete Deck" }
                    a.button href=(leave) { "Keep it" }
                }
            }
        },
    )
}
