//! The HTML pages.

use std::collections::BTreeMap;
use std::time::Duration;

use maud::{DOCTYPE, Html, html};
use temper_core::backup::Snapshot;
use temper_core::markdown::plain_preview;
use temper_core::{Card, CardId, DeckId, DeckSummary};

use crate::render::markdown;
use crate::selection::{PracticeUrl, Selection};

pub fn page(title: &str, body: Html) -> Html {
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover";
                meta name="theme-color" media="(prefers-color-scheme: light)" content="#fafafb";
                meta name="theme-color" media="(prefers-color-scheme: dark)" content="#222226";
                title { (title) " · Temper" }
                link rel="stylesheet" href="/static/style.css";
                link rel="icon" type="image/svg+xml" href="/static/icon.svg";
                link rel="apple-touch-icon" href="/static/icon-180.png";
                link rel="manifest" href="/static/manifest.webmanifest";
                meta name="htmx-config" content=r#"{"includeIndicatorStyles":false,"allowEval":false,"allowScriptTags":false}"#;
                script src="/static/htmx-2.0.11.min.js" defer {}
                script src="/static/app.js" defer {}
            }
            body { (body) }
        }
    }
}

/// An error as a sentence to show the person.
pub fn sentence(e: &impl std::fmt::Display) -> String {
    let text = e.to_string();
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => {
            let stop = if text.ends_with('.') { "" } else { "." };
            format!("{}{}{stop}", first.to_uppercase(), chars.as_str())
        }
        None => text,
    }
}

pub fn cards_label(n: usize) -> String {
    match n {
        1 => "1 Card".to_string(),
        n => format!("{n} Cards"),
    }
}

pub fn tag_list(tags: &[String]) -> Html {
    html! {
        @if !tags.is_empty() {
            ul.tags aria-label="Tags" { @for t in tags { li.tag { (t) } } }
        }
    }
}

/// Every Deck, and a form to add one. `rejected` is a name that couldn't be
/// used, and why.
pub fn decks(
    decks: &[DeckSummary],
    backup: Option<&Snapshot>,
    rejected: Option<(&str, &str)>,
) -> Html {
    // They're daily, so by the second day something is wrong.
    let late = backup.is_none_or(|b| {
        b.taken
            .elapsed()
            .is_ok_and(|age| age > Duration::from_secs(48 * 60 * 60))
    });
    page(
        "Decks",
        html! {
            header.bar {
                h1 { "Decks" }
                @if !decks.is_empty() { a.button href="/cards/new" { "Add Card" } }
            }
            main {
                @if decks.is_empty() {
                    p.empty { "Create a Deck to put your first Cards in." }
                } @else {
                    ul.rows {
                        @for d in decks {
                            li {
                                a href=(format!("/decks/{}", d.id)) {
                                    span.row-title { (d.name) }
                                    span.dim { (cards_label(d.card_count)) }
                                }
                            }
                        }
                    }
                }
                form.inline method="post" action="/decks" {
                    input type="text" name="name" required placeholder="New Deck" aria-label="New Deck’s name"
                        autocomplete="off" value=[rejected.map(|(name, _)| name)];
                    button.button { "Create" }
                }
                @if let Some((_, why)) = rejected { p.problem role="alert" { (why) } }
                p { a href="/import" { "Import from Anki" } }
                @if late {
                    p.problem {
                        "Your Collection isn’t being backed up. "
                        @if let Some(b) = backup { "The last backup was on " (b.day) ". " }
                        "The server’s log says why."
                    }
                } @else if let Some(b) = backup {
                    p.dim { "Last backup: " (b.day) " (UTC)" }
                }
            }
        },
    )
}

/// A Deck's Cards. `all` is every Card in the Deck, and `shown` those that
/// match `selection`.
pub fn deck(
    id: DeckId,
    name: &str,
    all: &[Card],
    shown: &[Card],
    selection: &Selection,
    new_seed: u32,
) -> Html {
    let practice = PracticeUrl {
        deck: id,
        selection: selection.clone(),
        seed: None,
        at: 0,
    };
    // Selected Tags are listed even when no Card has them, so they can be cleared.
    let mut tags: BTreeMap<&str, usize> = BTreeMap::new();
    for t in &selection.tags {
        tags.insert(t, 0);
    }
    for t in all.iter().flat_map(|c| &c.tags) {
        *tags.entry(t).or_default() += 1;
    }
    page(
        name,
        html! {
            header.bar {
                a.back href="/" aria-label="All Decks" { "‹" }
                h1 { (name) }
                a.button href=(format!("/decks/{id}/edit")) { "Edit" }
                a.button href=(format!("/cards/new?deck={id}")) { "Add Card" }
            }
            main {
                @if !shown.is_empty() {
                    div.actions {
                        a.button.primary href=(practice.url()) {
                            "Practice " (cards_label(shown.len()))
                        }
                        a.button href=(practice.restarted(Some(new_seed)).url()) { "Shuffled" }
                    }
                }
                @if !all.is_empty() {
                    form.search method="get" role="search" {
                        input type="search" name="q" value=(selection.text)
                            placeholder="Search Cards" aria-label="Search Cards" enterkeyhint="search";
                        @for t in &selection.tags { input type="hidden" name="tag" value=(t); }
                    }
                }
                @if !tags.is_empty() {
                    nav.tags aria-label="Filter by Tag" {
                        @for (t, n) in &tags {
                            a.tag href=(selection.toggled(t).deck_url(id))
                                aria-current=[selection.tags.iter().any(|s| s == t).then_some("true")] {
                                (t) " " span.dim { (n) }
                            }
                        }
                    }
                }
                @if all.is_empty() {
                    p.empty { "This Deck has no Cards yet." }
                } @else if shown.is_empty() {
                    p.empty {
                        "No Cards match. "
                        a href=(format!("/decks/{id}")) { "Show them all" }
                    }
                } @else {
                    @if !selection.is_empty() {
                        p.dim { (shown.len()) " of " (cards_label(all.len())) }
                    }
                    ul.rows {
                        @for c in shown {
                            li {
                                a href=(format!("/cards/{}", c.id)) {
                                    span.row-title { (plain_preview(&c.front)) }
                                    span.row-sub.dim { (plain_preview(&c.back)) }
                                }
                            }
                        }
                    }
                }
            }
        },
    )
}

pub fn card(card: &Card, deck_name: &str) -> Html {
    page(
        &plain_preview(&card.front),
        html! {
            header.bar {
                a.back href=(format!("/decks/{}", card.deck_id)) aria-label=(format!("Back to {deck_name}")) { "‹" }
                h1 { (deck_name) }
                a.button href=(format!("/cards/{}/edit", card.id)) { "Edit" }
            }
            main {
                article.card {
                    (markdown(&card.front))
                    (tag_list(&card.tags))
                    hr;
                    (markdown(&card.back))
                }
            }
        },
    )
}

/// The editor for a Card, which goes back to `practice` afterwards if it was
/// opened from one.
pub fn edit_url(card: CardId, practice: Option<&PracticeUrl>) -> String {
    with_practice(format!("/cards/{card}/edit"), practice)
}

pub fn with_practice(url: String, practice: Option<&PracticeUrl>) -> String {
    match practice {
        Some(p) => {
            let query = form_urlencoded::Serializer::new(String::new())
                .append_pair("practice", &p.query())
                .finish();
            format!("{url}?{query}")
        }
        None => url,
    }
}

/// One Card of a Practice, with its Back hidden until app.js reveals it.
pub fn practice(p: &PracticeUrl, card: &Card, total: usize, new_seed: u32) -> Html {
    page(
        "Practice",
        html! {
            header.bar {
                a.back href=(p.selection.deck_url(p.deck)) aria-label="Leave Practice" { "‹" }
                h1 { (p.at + 1) " / " (total) }
                a.button href=(edit_url(card.id, Some(p))) { "Edit" }
                @if p.seed.is_some() {
                    a.button href=(p.restarted(None).url()) { "In order" }
                } @else {
                    a.button href=(p.restarted(Some(new_seed)).url()) { "Shuffle" }
                }
            }
            main.practice {
                article.card #practice-card {
                    (markdown(&card.front))
                    (tag_list(&card.tags))
                    div #back hidden {
                        hr;
                        (markdown(&card.back))
                    }
                }
                noscript { p.empty { "Practice needs JavaScript to reveal the Back." } }
            }
            nav.practice-bar aria-label="Practice" {
                @if p.at > 0 {
                    a.button #previous href=(p.at(p.at - 1).url()) { "Previous" }
                } @else {
                    span.button aria-disabled="true" { "Previous" }
                }
                button.button.primary #reveal type="button" { "Show Back" }
                a.button.primary #next href=(p.at(p.at + 1).url()) hidden { "Next" }
            }
        },
    )
}

pub fn practice_done(p: &PracticeUrl, total: usize, new_seed: u32) -> Html {
    page(
        "Practice",
        html! {
            header.bar {
                a.back href=(p.selection.deck_url(p.deck)) aria-label="Leave Practice" { "‹" }
                h1 { "Practice" }
            }
            main.done {
                @if total == 0 {
                    h2 { "No Cards to Practice" }
                } @else {
                    h2 { "All done" }
                    p.dim { "You went through " (cards_label(total)) "." }
                    div.actions {
                        a.button href=(p.restarted(p.seed).url()) { "Go again" }
                        a.button href=(p.restarted(Some(new_seed)).url()) { "Shuffle" }
                    }
                }
                a.button.primary href=(p.selection.deck_url(p.deck)) { "Back to the Deck" }
            }
        },
    )
}

pub fn problem(title: &str, detail: &str) -> Html {
    page(
        title,
        html! {
            header.bar { a.back href="/" aria-label="All Decks" { "‹" } h1 { (title) } }
            main { p.empty { (detail) } }
        },
    )
}
