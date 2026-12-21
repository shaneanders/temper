//! Adding, changing and deleting Cards and Decks.

use axum::extract::{Path, RawQuery, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Redirect, Response};
use temper_core::collection::Error;
use temper_core::tags::{parse_tags, suggest};
use temper_core::{Card, CardDraft, CardId, DeckId};

use crate::editor::{self, Notice};
use crate::pages;
use crate::routes::{App, Page, Problem, ok};
use crate::selection::PracticeUrl;

/// What the Card editor submits. Everything is kept as typed, so that a
/// rejected save can show it again.
#[derive(Debug, Clone, Default)]
pub struct CardForm {
    /// `None` for a Card that's being added.
    pub id: Option<CardId>,
    pub deck: Option<DeckId>,
    pub front: String,
    pub back: String,
    pub tags: String,
    /// The version of the Card that was opened.
    pub modified_ms: i64,
    /// The Practice to go back to.
    pub practice: Option<PracticeUrl>,
}

impl CardForm {
    fn parse(form: &str) -> Self {
        // Browsers submit line breaks as CRLF.
        let text = |v: &str| v.replace("\r\n", "\n");
        let mut f = Self::default();
        for (key, value) in form_urlencoded::parse(form.as_bytes()) {
            match &*key {
                "id" => f.id = value.parse().ok(),
                "deck" => f.deck = value.parse().ok(),
                "front" => f.front = text(&value),
                "back" => f.back = text(&value),
                "tags" => f.tags = value.into_owned(),
                "modified_ms" => f.modified_ms = value.parse().unwrap_or(0),
                "practice" => f.practice = PracticeUrl::parse(&value),
                _ => {}
            }
        }
        f
    }

    fn of(card: Card, practice: Option<PracticeUrl>) -> Self {
        Self {
            id: Some(card.id),
            deck: Some(card.deck_id),
            front: card.front,
            back: card.back,
            tags: card.tags.join(" "),
            modified_ms: card.modified_ms,
            practice,
        }
    }

    fn draft(&self, deck_id: DeckId) -> CardDraft {
        CardDraft {
            deck_id,
            front: self.front.clone(),
            back: self.back.clone(),
            tags: parse_tags(&self.tags),
        }
    }
}

fn field(form: &str, name: &str) -> String {
    form_urlencoded::parse(form.as_bytes())
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default()
}

fn id(path: &str) -> Result<i64, Problem> {
    path.parse().map_err(|_| Problem::NotFound)
}

fn page(status: StatusCode, page: maud::Html) -> Response {
    (status, Html(page.into_string())).into_response()
}

/// An error as a sentence to show the person.
fn sentence(e: &Error) -> String {
    let text = e.to_string();
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => format!("{}{}.", first.to_uppercase(), chars.as_str()),
        None => text,
    }
}

// ----- Cards -----

pub async fn new_card(
    State(app): State<App>,
    RawQuery(query): RawQuery,
) -> Result<Response, Problem> {
    let query = query.unwrap_or_default();
    let mut form = CardForm {
        tags: field(&query, "tags"),
        ..Default::default()
    };
    let c = app.collection();
    let decks = c.decks()?;
    let Some(first) = decks.first() else {
        return Ok(Redirect::to("/").into_response());
    };
    let wanted = field(&query, "deck").parse().ok();
    form.deck = decks
        .iter()
        .map(|d| d.id)
        .find(|d| Some(*d) == wanted)
        .or(Some(first.id));
    let added = field(&query, "added")
        .parse()
        .ok()
        .and_then(|id| c.card(id).ok());
    let notice = added.as_ref().map(Notice::Added);
    Ok(page(StatusCode::OK, editor::card(&form, &decks, notice)))
}

pub async fn card_form(
    State(app): State<App>,
    Path(card): Path<String>,
    RawQuery(query): RawQuery,
) -> Page {
    let practice = PracticeUrl::parse(&field(&query.unwrap_or_default(), "practice"));
    let c = app.collection();
    let form = CardForm::of(c.card(id(&card)?)?, practice);
    ok(editor::card(&form, &c.decks()?, None))
}

pub async fn add_card(State(app): State<App>, body: String) -> Result<Response, Problem> {
    let form = CardForm {
        id: None,
        ..CardForm::parse(&body)
    };
    save(&app, form)
}

pub async fn update_card(
    State(app): State<App>,
    Path(card): Path<String>,
    body: String,
) -> Result<Response, Problem> {
    let form = CardForm {
        id: Some(id(&card)?),
        ..CardForm::parse(&body)
    };
    save(&app, form)
}

fn save(app: &App, mut form: CardForm) -> Result<Response, Problem> {
    let c = app.collection();
    let decks = c.decks()?;
    let Some(deck) = form.deck.filter(|d| decks.iter().any(|x| x.id == *d)) else {
        let notice = Notice::Problem("That Deck no longer exists. Choose another one.".into());
        let body = editor::card(&form, &decks, Some(notice));
        return Ok(page(StatusCode::UNPROCESSABLE_ENTITY, body));
    };
    let draft = form.draft(deck);
    let result = match form.id {
        Some(id) => c
            .update_card_if_unchanged(id, &draft, form.modified_ms)
            .map(|()| id),
        None => c.add_card(&draft),
    };
    match result {
        Ok(id) if form.id.is_some() => Ok(Redirect::to(&match &form.practice {
            Some(p) => p.url(),
            None => format!("/cards/{id}"),
        })
        .into_response()),
        Ok(id) => {
            // Ready for the next Card: same Deck and Tags, empty sides.
            let query = form_urlencoded::Serializer::new(String::new())
                .append_pair("deck", &deck.to_string())
                .append_pair("tags", &draft.tags.join(" "))
                .append_pair("added", &id.to_string())
                .finish();
            Ok(Redirect::to(&format!("/cards/new?{query}")).into_response())
        }
        Err(e @ Error::EmptyFront) => {
            let notice = Notice::Problem(sentence(&e));
            let body = editor::card(&form, &decks, Some(notice));
            Ok(page(StatusCode::UNPROCESSABLE_ENTITY, body))
        }
        Err(Error::Changed) => {
            let current = c.card(form.id.ok_or(Problem::NotFound)?)?;
            // Now that they'll see this version, saving again replaces it.
            form.modified_ms = current.modified_ms;
            let body = editor::card(&form, &decks, Some(Notice::Changed(&current)));
            Ok(page(StatusCode::CONFLICT, body))
        }
        Err(Error::NotFound) => {
            form.id = None;
            let notice = Notice::Problem(
                "This Card was deleted somewhere else. Save it to add it again.".into(),
            );
            let body = editor::card(&form, &decks, Some(notice));
            Ok(page(StatusCode::CONFLICT, body))
        }
        Err(e) => Err(e.into()),
    }
}

pub async fn confirm_delete_card(
    State(app): State<App>,
    Path(card): Path<String>,
    RawQuery(query): RawQuery,
) -> Page {
    let practice = PracticeUrl::parse(&field(&query.unwrap_or_default(), "practice"));
    let card = app.collection().card(id(&card)?)?;
    ok(editor::delete_card(&card, practice.as_ref()))
}

pub async fn delete_card(
    State(app): State<App>,
    Path(card): Path<String>,
    body: String,
) -> Result<Redirect, Problem> {
    let deleted = app.collection().delete_card(id(&card)?)?;
    Ok(Redirect::to(
        &match PracticeUrl::parse(&field(&body, "practice")) {
            Some(p) => p.url(),
            None => format!("/decks/{}", deleted.card.deck_id),
        },
    ))
}

// ----- parts of the editor that update as you type -----

pub async fn preview(State(app): State<App>, body: String) -> Page {
    let form = CardForm::parse(&body);
    let duplicate = match form.deck {
        Some(deck) if !form.front.trim().is_empty() => {
            app.collection()
                .has_duplicate_front(deck, &form.front, form.id)?
        }
        _ => false,
    };
    ok(editor::preview(
        &form.front,
        &form.back,
        &parse_tags(&form.tags),
        duplicate,
    ))
}

/// Suggests Tags for the last word typed, leaving out those already there.
pub async fn suggest_tags(State(app): State<App>, RawQuery(query): RawQuery) -> Page {
    let typed = field(&query.unwrap_or_default(), "tags");
    let start = typed
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace() || *c == ',')
        .map_or(0, |(i, c)| i + c.len_utf8());
    let (before, word) = typed.split_at(start);
    let mut exclude = parse_tags(before);
    exclude.push(word.to_string());
    let tags = app.collection().tags()?;
    ok(editor::tag_suggestions(&suggest(&tags, word, &exclude, 8)))
}

// ----- Decks -----

pub async fn create_deck(State(app): State<App>, body: String) -> Result<Response, Problem> {
    let name = field(&body, "name");
    let c = app.collection();
    match c.create_deck(&name) {
        Ok(id) => Ok(Redirect::to(&format!("/decks/{id}")).into_response()),
        Err(e @ (Error::DuplicateDeck(_) | Error::EmptyDeckName)) => {
            let body = pages::decks(&c.decks()?, Some((&name, &sentence(&e))));
            Ok(page(StatusCode::UNPROCESSABLE_ENTITY, body))
        }
        Err(e) => Err(e.into()),
    }
}

pub async fn deck_form(State(app): State<App>, Path(deck): Path<String>) -> Page {
    let deck = id(&deck)?;
    let name = app.collection().deck_name(deck)?;
    ok(editor::deck(deck, &name, None))
}

pub async fn rename_deck(
    State(app): State<App>,
    Path(deck): Path<String>,
    body: String,
) -> Result<Response, Problem> {
    let deck = id(&deck)?;
    let name = field(&body, "name");
    match app.collection().rename_deck(deck, &name) {
        Ok(()) => Ok(Redirect::to(&format!("/decks/{deck}")).into_response()),
        Err(e @ (Error::DuplicateDeck(_) | Error::EmptyDeckName)) => {
            let body = editor::deck(deck, &name, Some(&sentence(&e)));
            Ok(page(StatusCode::UNPROCESSABLE_ENTITY, body))
        }
        Err(e) => Err(e.into()),
    }
}

pub async fn confirm_delete_deck(State(app): State<App>, Path(deck): Path<String>) -> Page {
    let deck = id(&deck)?;
    let decks = app.collection().decks()?;
    let deck = decks
        .iter()
        .find(|d| d.id == deck)
        .ok_or(Problem::NotFound)?;
    ok(editor::delete_deck(deck))
}

pub async fn delete_deck(
    State(app): State<App>,
    Path(deck): Path<String>,
) -> Result<Redirect, Problem> {
    app.collection().delete_deck(id(&deck)?)?;
    Ok(Redirect::to("/"))
}
