//! Routes, and the state they share.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axum::Router;
use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderName, HeaderValue, StatusCode, header};
use axum::middleware::map_response;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use temper_core::{Card, CardFilter, CardId, Collection, DeckId, collection, practice};

use crate::pages;
use crate::selection::{PracticeUrl, Selection};

/// One person uses Temper, so one connection behind a lock is enough. Handlers
/// hold the lock only for short queries and never across an `await`.
#[derive(Clone)]
struct App(Arc<Mutex<Collection>>);

impl App {
    fn collection(&self) -> MutexGuard<'_, Collection> {
        // Every write is a transaction, so a panic can't leave one half done.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub fn app(collection: Collection) -> Router {
    Router::new()
        .route("/", get(decks))
        .route("/decks/{id}", get(deck))
        .route("/cards/{id}", get(card))
        .route("/practice", get(practice_card))
        .route("/static/{file}", get(static_file))
        .fallback(async || Problem::NotFound)
        .layer(map_response(add_headers))
        .with_state(App(Arc::new(Mutex::new(collection))))
}

enum Problem {
    NotFound,
    Internal(collection::Error),
}

impl From<collection::Error> for Problem {
    fn from(e: collection::Error) -> Self {
        match e {
            collection::Error::NotFound => Problem::NotFound,
            e => Problem::Internal(e),
        }
    }
}

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        let (status, title, detail) = match self {
            Problem::NotFound => (
                StatusCode::NOT_FOUND,
                "Not found",
                "That page, Deck or Card doesn't exist.",
            ),
            Problem::Internal(e) => {
                eprintln!("error: {e}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Something went wrong",
                    "Temper couldn't read the Collection. The server's log has the details.",
                )
            }
        };
        (status, Html(pages::problem(title, detail).into_string())).into_response()
    }
}

type Page = Result<Html<String>, Problem>;

fn ok(page: maud::Html) -> Page {
    Ok(Html(page.into_string()))
}

async fn decks(State(app): State<App>) -> Page {
    let decks = app.collection().decks()?;
    ok(pages::decks(&decks))
}

async fn deck(State(app): State<App>, Path(id): Path<String>, RawQuery(query): RawQuery) -> Page {
    let id: DeckId = id.parse().map_err(|_| Problem::NotFound)?;
    let selection = Selection::parse(&query.unwrap_or_default());
    let (name, all, shown) = {
        let c = app.collection();
        let name = c.deck_name(id)?;
        let all = c.cards(id, &CardFilter::default())?;
        (name, all, c.cards(id, &selection.filter())?)
    };
    ok(pages::deck(
        id,
        &name,
        &all,
        &shown,
        &selection,
        fastrand::u32(..),
    ))
}

async fn card(State(app): State<App>, Path(id): Path<String>) -> Page {
    let id: CardId = id.parse().map_err(|_| Problem::NotFound)?;
    let (card, deck_name) = {
        let c = app.collection();
        let card = c.card(id)?;
        let deck_name = c.deck_name(card.deck_id)?;
        (card, deck_name)
    };
    ok(pages::card(&card, &deck_name))
}

async fn practice_card(State(app): State<App>, RawQuery(query): RawQuery) -> Page {
    let p = PracticeUrl::parse(&query.unwrap_or_default()).ok_or(Problem::NotFound)?;
    let cards: Vec<Card> = {
        let c = app.collection();
        c.deck_name(p.deck)?;
        c.cards(p.deck, &p.selection.filter())?
    };
    let ids: Vec<CardId> = cards.iter().map(|c| c.id).collect();
    let current = practice::order(&ids, p.seed).get(p.at).copied();
    let new_seed = fastrand::u32(..);
    ok(match cards.iter().find(|c| Some(c.id) == current) {
        Some(card) => pages::practice(&p, card, cards.len(), new_seed),
        None => pages::practice_done(&p, cards.len(), new_seed),
    })
}

async fn static_file(Path(file): Path<String>) -> Response {
    let (content_type, body): (&str, &'static [u8]) = match file.as_str() {
        "style.css" => ("text/css", include_bytes!("../static/style.css")),
        "app.js" => ("text/javascript", include_bytes!("../static/app.js")),
        "icon.svg" => ("image/svg+xml", include_bytes!("../static/icon.svg")),
        "icon-180.png" => ("image/png", include_bytes!("../static/icon-180.png")),
        "icon-512.png" => ("image/png", include_bytes!("../static/icon-512.png")),
        "manifest.webmanifest" => (
            "application/manifest+json",
            include_bytes!("../static/manifest.webmanifest"),
        ),
        _ => return Problem::NotFound.into_response(),
    };
    ([(header::CONTENT_TYPE, content_type)], body).into_response()
}

/// Cards can come from someone else's Anki Package, so pages may load only
/// Temper's own files. `no-cache` keeps an old page or stylesheet from
/// outliving an edit or an upgrade.
async fn add_headers(mut response: Response) -> Response {
    const HEADERS: [(HeaderName, &str); 4] = [
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'",
        ),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "same-origin"),
        (header::CACHE_CONTROL, "no-cache"),
    ];
    for (name, value) in HEADERS {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use temper_core::CardDraft;
    use tower::ServiceExt;

    use super::*;

    /// A Collection with one Deck of `n` Cards, "Front 1" to "Front n". Odd
    /// ones carry the Tag "odd".
    fn with_cards(n: usize) -> (Router, DeckId) {
        let c = Collection::in_memory().unwrap();
        let deck_id = c.create_deck("Rust <3").unwrap();
        for i in 1..=n {
            c.add_card(&CardDraft {
                deck_id,
                front: format!("Front {i}"),
                back: format!("Back {i}"),
                tags: if i % 2 == 1 {
                    vec!["odd".into()]
                } else {
                    vec![]
                },
            })
            .unwrap();
        }
        (app(c), deck_id)
    }

    async fn fetch(app: &Router, url: &str) -> (StatusCode, String) {
        let request = Request::get(url).body(Body::empty()).unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert!(
            response
                .headers()
                .contains_key(header::CONTENT_SECURITY_POLICY)
        );
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, String::from_utf8_lossy(&body).into_owned())
    }

    #[tokio::test]
    async fn lists_decks_with_escaped_names() {
        let (app, _) = with_cards(1);
        let (status, body) = fetch(&app, "/").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("Rust &lt;3") && body.contains("1 Card<"));
    }

    #[tokio::test]
    async fn a_deck_can_be_narrowed_by_text_and_tag() {
        let (app, deck) = with_cards(4);
        let (_, body) = fetch(&app, &format!("/decks/{deck}?tag=odd")).await;
        assert!(body.contains("Front 1") && body.contains("Front 3"));
        assert!(!body.contains("Front 2"));
        assert!(body.contains("2 of 4 Cards"));
        let (_, body) = fetch(&app, &format!("/decks/{deck}?q=front+2")).await;
        assert!(body.contains("Front 2") && !body.contains("Front 1"));
    }

    #[tokio::test]
    async fn practice_walks_every_selected_card_once() {
        let (app, deck) = with_cards(5);
        let mut seen = Vec::new();
        for at in 0..3 {
            let url = format!("/practice?deck={deck}&tag=odd&seed=9&at={at}");
            let (_, body) = fetch(&app, &url).await;
            assert!(body.contains(&format!("<h1>{} / 3</h1>", at + 1)));
            seen.extend((1..=5).filter(|i| body.contains(&format!("Front {i}"))));
        }
        seen.sort();
        assert_eq!(seen, [1, 3, 5]);
        let (_, body) = fetch(&app, &format!("/practice?deck={deck}&tag=odd&seed=9&at=3")).await;
        assert!(body.contains("You went through 3 Cards"));
    }

    #[tokio::test]
    async fn missing_things_are_not_found() {
        let (app, _) = with_cards(1);
        for url in [
            "/decks/99",
            "/decks/x",
            "/cards/99",
            "/practice",
            "/practice?deck=99",
            "/static/nope",
            "/nope",
        ] {
            assert_eq!(fetch(&app, url).await.0, StatusCode::NOT_FOUND, "{url}");
        }
    }

    #[tokio::test]
    async fn a_card_shows_both_sides_and_its_tags() {
        let (app, _) = with_cards(1);
        let (_, body) = fetch(&app, "/cards/1").await;
        assert!(body.contains("Front 1") && body.contains("Back 1") && body.contains("odd"));
    }
}
