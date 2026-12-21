//! Routes, and the state they share.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axum::Router;
use axum::extract::{DefaultBodyLimit, Path as UrlPath, RawQuery, Request, State};
use axum::http::{HeaderName, HeaderValue, StatusCode, header};
use axum::middleware::{Next, from_fn, map_response};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use temper_core::backup::{self, Snapshot};
use temper_core::{Card, CardFilter, CardId, Collection, DeckId, collection, practice};

use crate::selection::{PracticeUrl, Selection};
use crate::{edit, guard, import, pages};

/// One person uses Temper, so one connection behind a lock is enough. Handlers
/// hold the lock only for short queries and never across an `await`.
#[derive(Clone)]
pub struct App {
    collection: Arc<Mutex<Collection>>,
    backups: Arc<Path>,
}

impl App {
    pub fn new(collection: Collection, data_dir: &Path) -> Self {
        Self {
            collection: Arc::new(Mutex::new(collection)),
            backups: data_dir.join(backup::DIR).into(),
        }
    }

    /// Takes today's backup snapshot if there isn't one yet.
    pub fn back_up(&self) {
        match backup::daily(&self.collection(), &self.backups) {
            Ok(Some(path)) => eprintln!("backed up to {}", path.display()),
            Ok(None) => {}
            Err(e) => eprintln!("error: couldn't back up: {e}"),
        }
    }

    pub fn last_backup(&self) -> Option<Snapshot> {
        backup::latest(&self.backups).unwrap_or_else(|e| {
            eprintln!("error: couldn't look for backups: {e}");
            None
        })
    }

    pub fn collection(&self) -> MutexGuard<'_, Collection> {
        // Every write is a transaction, so a panic can't leave one half done.
        self.collection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// `hosts` are extra names Temper answers to; see [`guard`].
pub fn router(app: App, hosts: Vec<String>) -> Router {
    let hosts: Arc<[String]> = hosts.into();
    Router::new()
        .route("/", get(decks))
        .route("/decks", post(edit::create_deck))
        .route("/decks/{id}", get(deck))
        .route(
            "/decks/{id}/edit",
            get(edit::deck_form).post(edit::rename_deck),
        )
        .route(
            "/decks/{id}/delete",
            get(edit::confirm_delete_deck).post(edit::delete_deck),
        )
        .route("/cards", post(edit::add_card))
        .route("/cards/new", get(edit::new_card))
        .route("/cards/{id}", get(card))
        .route(
            "/cards/{id}/edit",
            get(edit::card_form).post(edit::update_card),
        )
        .route(
            "/cards/{id}/delete",
            get(edit::confirm_delete_card).post(edit::delete_card),
        )
        .route(
            "/import",
            get(import::form)
                .post(import::upload)
                .layer(DefaultBodyLimit::max(import::MAX_BYTES)),
        )
        .route("/preview", post(edit::preview))
        .route("/tags", get(edit::suggest_tags))
        .route("/practice", get(practice_card))
        .route("/static/{file}", get(static_file))
        .fallback(async || Problem::NotFound)
        .layer(from_fn(move |request: Request, next: Next| {
            let refused = guard::check(request.method(), request.headers(), &hosts);
            async move {
                match refused {
                    Ok(()) => next.run(request).await,
                    Err(why) => Problem::Forbidden(why).into_response(),
                }
            }
        }))
        .layer(map_response(add_headers))
        .with_state(app)
}

pub enum Problem {
    NotFound,
    /// Refused by `guard`, with the reason.
    Forbidden(String),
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
        let (status, title, detail) = match &self {
            Problem::NotFound => (
                StatusCode::NOT_FOUND,
                "Not found",
                "That page, Deck or Card doesn't exist.",
            ),
            Problem::Forbidden(why) => (StatusCode::FORBIDDEN, "Refused", why.as_str()),
            Problem::Internal(e) => {
                eprintln!("error: {e}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Something went wrong",
                    "Temper couldn't use the Collection. The server's log has the details.",
                )
            }
        };
        (status, Html(pages::problem(title, detail).into_string())).into_response()
    }
}

pub type Page = Result<Html<String>, Problem>;

pub fn ok(page: maud::Html) -> Page {
    Ok(Html(page.into_string()))
}

async fn decks(State(app): State<App>) -> Page {
    let decks = app.collection().decks()?;
    ok(pages::decks(&decks, app.last_backup().as_ref(), None))
}

async fn deck(
    State(app): State<App>,
    UrlPath(id): UrlPath<String>,
    RawQuery(query): RawQuery,
) -> Page {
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

async fn card(State(app): State<App>, UrlPath(id): UrlPath<String>) -> Page {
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

async fn static_file(UrlPath(file): UrlPath<String>) -> Response {
    let (content_type, body): (&str, &'static [u8]) = match file.as_str() {
        "style.css" => ("text/css", include_bytes!("../static/style.css")),
        "app.js" => ("text/javascript", include_bytes!("../static/app.js")),
        "htmx-2.0.11.min.js" => (
            "text/javascript",
            include_bytes!("../static/htmx-2.0.11.min.js"),
        ),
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
        (
            router(App::new(c, Path::new("/nonexistent")), vec![]),
            deck_id,
        )
    }

    async fn fetch(app: &Router, url: &str) -> (StatusCode, String) {
        let request = Request::get(url)
            .header("host", "temper")
            .body(Body::empty())
            .unwrap();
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

    /// Submits a form, and returns the status, where it redirects to, and the body.
    async fn submit(
        app: &Router,
        url: &str,
        fields: &[(&str, &str)],
    ) -> (StatusCode, String, String) {
        let body = form_urlencoded::Serializer::new(String::new())
            .extend_pairs(fields)
            .finish();
        let request = Request::post(url)
            .header("host", "temper")
            .header("origin", "http://temper")
            .body(Body::from(body))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let location = response
            .headers()
            .get(header::LOCATION)
            .map(|v| v.to_str().unwrap().to_string())
            .unwrap_or_default();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            location,
            String::from_utf8_lossy(&body).into_owned(),
        )
    }

    /// The value of a hidden field on a page.
    fn field(page: &str, name: &str) -> String {
        let start = format!("name=\"{name}\" value=\"");
        let rest = &page[page.find(&start).expect("field is on the page") + start.len()..];
        rest[..rest.find('"').unwrap()].to_string()
    }

    #[tokio::test]
    async fn adding_a_card_keeps_its_deck_and_tags_for_the_next() {
        let (app, _) = with_cards(0);
        let fields = [
            ("deck", "1"),
            ("front", "a\r\nb"),
            ("back", ""),
            ("tags", "x, y"),
        ];
        let (status, next, _) = submit(&app, "/cards", &fields).await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        let (_, body) = fetch(&app, &next).await;
        assert!(
            body.contains("value=\"x y\"") && body.contains("Added"),
            "{body}"
        );
        // Browsers submit line breaks as CRLF; a Card holds plain newlines.
        let (_, body) = fetch(&app, "/cards/1/edit").await;
        assert!(body.contains("a\nb</textarea>"), "{body}");
    }

    #[tokio::test]
    async fn a_rejected_card_keeps_what_was_typed() {
        let (app, _) = with_cards(0);
        for (deck, front, why) in [
            ("1", " ", "needs a front"),
            ("9", "F", "Deck no longer exists"),
        ] {
            let fields = [("deck", deck), ("front", front), ("back", "my <answer>")];
            let (status, _, body) = submit(&app, "/cards", &fields).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            assert!(
                body.contains(why) && body.contains("my &lt;answer&gt;"),
                "{body}"
            );
        }
    }

    #[tokio::test]
    async fn a_stale_save_is_refused_until_it_has_been_seen() {
        let (app, _) = with_cards(1);
        let (_, page) = fetch(&app, "/cards/1/edit").await;
        let opened = field(&page, "modified_ms");
        let save = async |front: &str, ms: &str| {
            let fields = [("deck", "1"), ("front", front), ("modified_ms", ms)];
            submit(&app, "/cards/1/edit", &fields).await
        };
        assert_eq!(
            save("from the phone", &opened).await.0,
            StatusCode::SEE_OTHER
        );
        let (status, _, body) = save("from the desktop", &opened).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(body.contains("from the phone") && body.contains("from the desktop"));
        assert!(fetch(&app, "/cards/1").await.1.contains("from the phone"));
        // Saving again, having seen the other version, replaces it.
        let (status, ..) = save("from the desktop", &field(&body, "modified_ms")).await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert!(fetch(&app, "/cards/1").await.1.contains("from the desktop"));
    }

    #[tokio::test]
    async fn saving_a_card_deleted_elsewhere_offers_to_add_it() {
        let (app, _) = with_cards(1);
        submit(&app, "/cards/1/delete", &[]).await;
        let fields = [("deck", "1"), ("front", "kept"), ("modified_ms", "1")];
        let (status, _, body) = submit(&app, "/cards/1/edit", &fields).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(body.contains("kept") && body.contains("action=\"/cards\""));
    }

    #[tokio::test]
    async fn editing_and_deleting_from_practice_go_back_to_it() {
        let (app, _) = with_cards(3);
        let practice = "deck=1&tag=odd&seed=9&at=1";
        let (_, page) = fetch(&app, &format!("/practice?{practice}")).await;
        let start = page.find("/edit?practice=").unwrap();
        let start = page[..start].rfind('"').unwrap() + 1;
        let edit = &page[start..start + page[start..].find('"').unwrap()];
        let (_, page) = fetch(&app, edit).await;
        assert_eq!(field(&page, "practice").replace("&amp;", "&"), practice);
        let fields = [
            ("deck", "1"),
            ("front", "F"),
            ("modified_ms", &field(&page, "modified_ms")),
            ("practice", practice),
        ];
        let url = edit.split('?').next().unwrap();
        let (_, to, _) = submit(&app, url, &fields).await;
        assert_eq!(to, format!("/practice?{practice}"));
        let (_, to, _) = submit(&app, "/cards/2/delete", &[("practice", practice)]).await;
        assert_eq!(to, format!("/practice?{practice}"));
        // Only a Practice is accepted, never another address.
        let (_, to, _) = submit(&app, "/cards/3/delete", &[("practice", "//evil.example")]).await;
        assert_eq!(to, "/decks/1");
    }

    #[tokio::test]
    async fn decks_can_be_created_renamed_and_deleted() {
        let (app, _) = with_cards(1);
        let (_, to, _) = submit(&app, "/decks", &[("name", "Go")]).await;
        assert_eq!(to, "/decks/2");
        for url in ["/decks", "/decks/1/edit"] {
            let (status, _, body) = submit(&app, url, &[("name", "go")]).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            assert!(body.contains("already exists") && body.contains("value=\"go\""));
        }
        let (status, ..) = submit(&app, "/decks/2/edit", &[("name", "Zig")]).await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert!(fetch(&app, "/decks/1/delete").await.1.contains("1 Card"));
        submit(&app, "/decks/1/delete", &[]).await;
        let (_, body) = fetch(&app, "/").await;
        assert!(body.contains("Zig") && !body.contains("Rust"));
    }

    #[tokio::test]
    async fn preview_warns_about_a_duplicate_but_not_the_card_itself() {
        let (app, _) = with_cards(1);
        let fields = [("deck", "1"), ("front", "Front 1"), ("back", "**b**")];
        let (_, _, body) = submit(&app, "/preview", &fields).await;
        assert!(body.contains("same Front") && body.contains("<strong>b</strong>"));
        let fields = [("deck", "1"), ("front", "Front 1"), ("id", "1")];
        let (_, _, body) = submit(&app, "/preview", &fields).await;
        assert!(!body.contains("same Front"));
    }

    #[tokio::test]
    async fn suggests_tags_for_the_word_being_typed() {
        let (app, _) = with_cards(1);
        assert!(
            fetch(&app, "/tags?tags=new+OD")
                .await
                .1
                .contains("data-tag=\"odd\"")
        );
        for typed in ["", "od+", "odd+od", "odd"] {
            let (_, body) = fetch(&app, &format!("/tags?tags={typed}")).await;
            assert!(!body.contains("data-tag"), "{typed}: {body}");
        }
    }

    async fn upload(app: &Router, file: &[u8]) -> (StatusCode, String) {
        let mut body =
            b"--B\r\nContent-Disposition: form-data; name=\"package\"; filename=\"a.apkg\"\r\n\r\n"
                .to_vec();
        body.extend_from_slice(file);
        body.extend_from_slice(b"\r\n--B--\r\n");
        let request = Request::post("/import")
            .header("host", "temper")
            .header("content-type", "multipart/form-data; boundary=B")
            .body(Body::from(body))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, String::from_utf8_lossy(&body).into_owned())
    }

    #[tokio::test]
    async fn an_uploaded_anki_package_is_imported_once() {
        let (app, _) = with_cards(0);
        let sample = include_bytes!("../../temper-core/tests/fixtures/sample.apkg");
        let (status, body) = upload(&app, sample).await;
        assert_eq!(status, StatusCode::OK);
        assert!(
            body.contains("Added 5 Cards") && body.contains("1 Cloze notes"),
            "{body}"
        );
        assert!(fetch(&app, "/").await.1.contains("Linux::Shell"));
        let (_, body) = upload(&app, sample).await;
        assert!(body.contains("Added 0 Cards") && body.contains("5 Cards imported before"));
    }

    #[tokio::test]
    async fn a_file_that_is_not_a_package_is_refused() {
        let (app, _) = with_cards(0);
        for (file, why) in [
            (&b"hello"[..], "This isn't an Anki package."),
            (b"", "Choose a file"),
        ] {
            let (status, body) = upload(&app, file).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            assert!(body.contains(why), "{body}");
        }
    }

    #[tokio::test]
    async fn says_whether_the_collection_is_backed_up() {
        let tmp = tempfile::tempdir().unwrap();
        let state = App::new(Collection::in_memory().unwrap(), tmp.path());
        let app = router(state.clone(), vec![]);
        assert!(fetch(&app, "/").await.1.contains("isn’t being backed up"));
        state.back_up();
        assert!(fetch(&app, "/").await.1.contains("Last backup: 2"));
    }

    #[tokio::test]
    async fn other_websites_cannot_change_or_read_anything() {
        let (app, _) = with_cards(1);
        let send = async |request: axum::http::request::Builder| {
            let request = request.body(Body::from("name=x")).unwrap();
            app.clone().oneshot(request).await.unwrap().status()
        };
        let post = || Request::post("/decks/1/delete").header("host", "temper");
        assert_eq!(
            send(post().header("origin", "http://evil.example")).await,
            403
        );
        assert_eq!(
            send(post().header("sec-fetch-site", "cross-site")).await,
            403
        );
        let rebound = Request::get("/").header("host", "evil.example:8080");
        assert_eq!(send(rebound).await, 403);
        assert_eq!(fetch(&app, "/decks/1").await.0, StatusCode::OK);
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
