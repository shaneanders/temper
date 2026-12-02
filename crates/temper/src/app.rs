//! The Temper window: state and message handling.

use std::path::PathBuf;

use relm4::adw::{self, prelude::*};
use relm4::gtk::{self, gio, glib};
use relm4::{Component, ComponentParts, ComponentSender};
use temper_core::anki::{self, ImportSummary};
use temper_core::collection::{DB_FILE, Error as CollectionError};
use temper_core::config::{self, Env};
use temper_core::state::{self, SidebarWidth, State};
use temper_core::{
    Card, CardDraft, CardFilter, CardId, Collection, DeckId, DeckSummary, DeletedCard, safety,
    startup,
};

use crate::practice::Practice;
use crate::render::render;
use crate::ui::{self, Ui};

#[derive(Debug, Clone)]
pub enum Msg {
    Start,
    SelectDeck(DeckId),
    SelectCard(CardId),
    NewDeck,
    RenameDeck,
    DeleteDeck,
    CreateDeck(String),
    DoRenameDeck(DeckId, String),
    DoDeleteDeck(DeckId),
    Search(String),
    FilterTags(Vec<String>),
    NewCard,
    EditCard,
    DeleteCard,
    UndoDelete,
    EditorChanged,
    Save,
    Cancel,
    TogglePreview(bool),
    /// "Discard changes" was confirmed; carry on with the message.
    Discard(Box<Msg>),
    KeepEditing,
    StartPractice,
    PracticeAdvance,
    PracticeNext,
    PracticePrevious,
    PracticeShuffle(bool),
    PracticeRestart,
    ExitPractice,
    ChooseImport,
    Import(PathBuf),
    ImportProfile(PathBuf),
    FocusSearch,
    ShowShortcuts,
    Escape,
    /// The card list was dragged to a new width.
    CardListResized(SidebarWidth),
}

#[derive(Debug)]
pub enum Cmd {
    Imported(Result<ImportSummary, String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditMode {
    Add,
    Edit(CardId),
}

struct Editor {
    mode: EditMode,
    /// What the editor held when opened or last saved, to tell if it has changes.
    original: CardDraft,
}

pub struct App {
    ui: Ui,
    env: Env,
    /// How the window was left, saved again whenever it changes.
    state: State,
    coll: Option<Collection>,
    db_path: PathBuf,
    decks: Vec<DeckSummary>,
    deck: Option<DeckId>,
    deck_total: usize,
    cards: Vec<Card>,
    card: Option<CardId>,
    filter: CardFilter,
    editor: Option<Editor>,
    practice: Option<Practice>,
    deleted: Option<DeletedCard>,
    importing: bool,
}

impl Component for App {
    type Init = ();
    type Input = Msg;
    type Output = ();
    type CommandOutput = Cmd;
    type Root = adw::ApplicationWindow;
    type Widgets = ();

    fn init_root() -> Self::Root {
        adw::ApplicationWindow::builder()
            .title("Temper")
            .default_width(1200)
            .default_height(780)
            .build()
    }

    fn init(_: (), window: Self::Root, sender: ComponentSender<Self>) -> ComponentParts<Self> {
        relm4::set_global_css(ui::CSS);
        let ui = ui::build(&window, &sender);
        let env = Env::from_process();
        let state = state::load(&env);
        if let Some(width) = state.card_list {
            ui.inner.set_max_sidebar_width(width.max);
            ui.inner.set_sidebar_width_fraction(width.fraction);
        }
        let mut app = App {
            ui,
            env: env.clone(),
            state,
            coll: None,
            db_path: PathBuf::new(),
            decks: Vec::new(),
            deck: None,
            deck_total: 0,
            cards: Vec::new(),
            card: None,
            filter: CardFilter::default(),
            editor: None,
            practice: None,
            deleted: None,
            importing: false,
        };

        let opened = config::load(&env)
            .map_err(|e| e.to_string())
            .and_then(|config| {
                startup::open_or_create(&config.data_dir)
                    .map(|o| (o, config.data_dir))
                    .map_err(|e| e.to_string())
            });
        match opened {
            Ok((opened, data_dir)) => {
                if let Some(risk) = safety::check(&data_dir).first() {
                    app.ui.banner.set_title(&risk.describe());
                    app.ui.banner.set_revealed(true);
                }
                app.db_path = data_dir.join(DB_FILE);
                app.coll = Some(opened.collection);
                app.refresh_decks();
                app.sync_state();
                let s = sender.clone();
                glib::idle_add_local_once(move || s.input(Msg::Start));
            }
            Err(message) => {
                app.ui.error_page.set_description(Some(&format!(
                    "{}\n\nFix this and start Temper again. Settings live in {}.",
                    glib::markup_escape_text(&message),
                    env.config_file().display()
                )));
                app.ui.root_stack.set_visible_child_name("error");
                for action in app.ui.actions.values() {
                    action.set_enabled(false);
                }
            }
        }
        ComponentParts {
            model: app,
            widgets: (),
        }
    }

    fn update(&mut self, msg: Msg, sender: ComponentSender<Self>, _root: &Self::Root) {
        if self.coll.is_none() {
            return;
        }
        match msg {
            Msg::Start => self.offer_profiles(&sender),
            Msg::SelectDeck(id) => {
                if self.deck == Some(id) && self.practice.is_none() {
                    return;
                }
                if !self.leave_editor(Msg::SelectDeck(id), &sender) {
                    return;
                }
                self.practice = None;
                self.select_deck(Some(id));
                self.ui.outer.set_show_content(true);
            }
            Msg::SelectCard(id) => {
                if self.card == Some(id) && self.editor.is_none() {
                    return;
                }
                if !self.leave_editor(Msg::SelectCard(id), &sender) {
                    return;
                }
                self.card = Some(id);
                self.select_rows();
                self.show_detail();
                self.ui.inner.set_show_content(true);
            }
            Msg::NewDeck => self.deck_name_dialog(None, &sender),
            Msg::RenameDeck => {
                if let Some(id) = self.deck {
                    self.deck_name_dialog(Some(id), &sender);
                }
            }
            Msg::DeleteDeck => self.confirm_delete_deck(&sender),
            Msg::CreateDeck(name) => match self.coll().create_deck(&name) {
                Ok(id) => {
                    self.refresh_decks();
                    sender.input(Msg::SelectDeck(id));
                }
                Err(e) => self.toast(&e.to_string()),
            },
            Msg::DoRenameDeck(id, name) => match self.coll().rename_deck(id, &name) {
                Ok(()) => {
                    self.refresh_decks();
                    self.refresh_cards();
                }
                Err(e) => self.toast(&e.to_string()),
            },
            Msg::DoDeleteDeck(id) => {
                if let Err(e) = self.coll().delete_deck(id) {
                    return self.toast(&e.to_string());
                }
                if self.deck == Some(id) {
                    self.deck = None;
                    self.card = None;
                    self.editor = None;
                    self.practice = None;
                }
                self.refresh_decks();
                self.refresh_cards();
            }
            Msg::Search(text) => {
                if self.filter.text != text {
                    self.filter.text = text;
                    self.refresh_cards();
                }
            }
            Msg::FilterTags(tags) => {
                self.filter.tags = tags;
                self.refresh_cards();
            }
            Msg::NewCard => {
                if self.practice.is_some() || !self.leave_editor(Msg::NewCard, &sender) {
                    return;
                }
                let Some(deck) = self.deck.or(self.decks.first().map(|d| d.id)) else {
                    self.toast("Create a deck first");
                    return self.deck_name_dialog(None, &sender);
                };
                self.open_editor(
                    EditMode::Add,
                    CardDraft {
                        deck_id: deck,
                        ..Default::default()
                    },
                );
            }
            Msg::EditCard => {
                if self.editor.is_some() || self.practice.is_some() {
                    return;
                }
                if let Some(card) = self
                    .card
                    .and_then(|id| self.cards.iter().find(|c| c.id == id))
                {
                    let draft = CardDraft {
                        deck_id: card.deck_id,
                        front: card.front.clone(),
                        back: card.back.clone(),
                        tags: card.tags.clone(),
                    };
                    self.open_editor(EditMode::Edit(card.id), draft);
                }
            }
            Msg::DeleteCard => self.delete_card(&sender),
            Msg::UndoDelete => {
                if let Some(deleted) = self.deleted.take() {
                    match self.coll().restore_card(&deleted) {
                        Ok(()) => {
                            if self.editor.is_none() && Some(deleted.card.deck_id) == self.deck {
                                self.card = Some(deleted.card.id);
                            }
                            self.refresh_decks();
                            self.refresh_cards();
                        }
                        Err(CollectionError::NotFound) => {
                            self.toast("Its deck is gone, so the card can’t come back")
                        }
                        Err(e) => self.toast(&e.to_string()),
                    }
                }
            }
            Msg::EditorChanged => self.update_duplicate_warning(),
            Msg::Save => self.save(),
            Msg::Cancel => {
                if self.editor.is_some() && self.leave_editor(Msg::Cancel, &sender) {
                    self.show_detail();
                }
            }
            Msg::TogglePreview(on) => {
                if on {
                    clear(&self.ui.preview_box);
                    let draft = self.editor_draft();
                    self.ui.preview_box.append(&face(&draft.front));
                    self.ui
                        .preview_box
                        .append(&gtk::Separator::new(gtk::Orientation::Horizontal));
                    self.ui.preview_box.append(&face(&draft.back));
                    if let Some(tags) = tag_pills(&draft.tags) {
                        self.ui.preview_box.append(&tags);
                    }
                }
                self.ui
                    .editor_stack
                    .set_visible_child_name(if on { "preview" } else { "source" });
            }
            Msg::Discard(then) => {
                if self.editor.is_some() {
                    let draft = self.editor_draft();
                    if let Some(editor) = &mut self.editor {
                        editor.original = draft;
                    }
                }
                sender.input(*then);
            }
            Msg::KeepEditing => self.select_rows(),
            Msg::StartPractice => {
                if self.cards.is_empty() || !self.leave_editor(Msg::StartPractice, &sender) {
                    return;
                }
                self.editor = None;
                let ids = self.cards.iter().map(|c| c.id).collect();
                self.practice = Some(Practice::new(ids, self.ui.practice_shuffle.is_active()));
                self.sync_state();
                self.show_practice();
                self.ui.outer.set_show_content(true);
                self.ui.practice_next.grab_focus();
            }
            Msg::PracticeAdvance => self.practice_step(Practice::advance),
            Msg::PracticeNext => self.practice_step(Practice::next),
            Msg::PracticePrevious => self.practice_step(Practice::previous),
            Msg::PracticeRestart => self.practice_step(Practice::restart),
            Msg::PracticeShuffle(on) => {
                if self.practice.as_ref().is_some_and(|p| p.shuffled() != on) {
                    self.practice_step(|p| p.set_shuffled(on));
                }
            }
            Msg::ExitPractice => {
                self.practice = None;
                self.sync_state();
                self.show_detail();
            }
            Msg::ChooseImport => self.choose_import(&sender),
            Msg::Import(path) => self.start_import(&sender, Source::Package(path)),
            Msg::ImportProfile(dir) => self.start_import(&sender, Source::Profile(dir)),
            Msg::FocusSearch => {
                if self.practice.is_none() && self.deck.is_some() {
                    self.ui.inner.set_show_content(false);
                    self.ui.search.grab_focus();
                }
            }
            Msg::ShowShortcuts => ui::shortcuts_dialog().present(Some(&self.ui.window)),
            Msg::CardListResized(width) => {
                self.state.card_list = Some(width);
                // Losing the width isn't worth interrupting the person over.
                let _ = state::save(&self.env, &self.state);
            }
            Msg::Escape => {
                if self.practice.is_some() {
                    sender.input(Msg::ExitPractice);
                } else if self.editor.is_some() {
                    sender.input(Msg::Cancel);
                } else if self.ui.inner.is_collapsed() && self.ui.inner.shows_content() {
                    self.ui.inner.set_show_content(false);
                } else if self.ui.outer.is_collapsed() && self.ui.outer.shows_content() {
                    self.ui.outer.set_show_content(false);
                }
            }
        }
    }

    fn update_cmd(&mut self, cmd: Cmd, _sender: ComponentSender<Self>, _root: &Self::Root) {
        let Cmd::Imported(result) = cmd;
        self.importing = false;
        match result {
            Ok(summary) => {
                self.refresh_decks();
                if let Some(first) = summary.decks_created.first()
                    && self.editor.is_none()
                    && self.practice.is_none()
                    && let Ok(Some(id)) = self.coll().find_deck(first)
                {
                    self.select_deck(Some(id));
                } else {
                    self.refresh_cards();
                }
                self.alert("Import Finished", &describe_import(&summary));
            }
            Err(message) => self.alert("Couldn’t Import", &message),
        }
    }
}

enum Source {
    Package(PathBuf),
    Profile(PathBuf),
}

/// A rendered Card side.
fn face(md: &str) -> gtk::Box {
    let b = render(md);
    b.add_css_class("card-face");
    b
}

/// A Card's Tags as a row of pills, or `None` if it has none.
fn tag_pills(tags: &[String]) -> Option<gtk::FlowBox> {
    if tags.is_empty() {
        return None;
    }
    let row = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .column_spacing(6)
        .row_spacing(6)
        .max_children_per_line(32)
        .build();
    for t in tags {
        let pill = gtk::Label::new(Some(t));
        pill.add_css_class("tag-pill");
        row.append(&pill);
    }
    Some(row)
}

fn clear(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn describe_import(s: &ImportSummary) -> String {
    let plural =
        |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let mut lines = vec![format!("Added {}.", plural(s.cards_added, "card", "cards"))];
    if !s.decks_created.is_empty() {
        let names: Vec<String> = s.decks_created.iter().map(|d| format!("“{d}”")).collect();
        lines.push(format!(
            "Created {} {}.",
            if names.len() == 1 { "deck" } else { "decks" },
            names.join(", ")
        ));
    }
    if s.already_imported > 0 {
        lines.push(format!(
            "Skipped {} already imported.",
            plural(s.already_imported, "card", "cards")
        ));
    }
    for (why, n) in &s.skipped {
        lines.push(format!("Skipped {n} {why} (not supported yet)."));
    }
    if s.reviews_imported > 0 {
        lines.push(format!(
            "Kept {} for future scheduling.",
            plural(s.reviews_imported, "past review", "past reviews")
        ));
    }
    if s.media_replaced > 0 {
        lines.push(format!(
            "Replaced {} with placeholders.",
            plural(s.media_replaced, "image or sound", "images or sounds")
        ));
    }
    lines.join("\n")
}

impl App {
    fn coll(&self) -> &Collection {
        self.coll
            .as_ref()
            .expect("only used once the collection is open")
    }

    fn toast(&self, text: &str) {
        self.ui.toasts.add_toast(adw::Toast::new(text));
    }

    fn alert(&self, heading: &str, body: &str) {
        let dialog = adw::AlertDialog::new(Some(heading), Some(body));
        dialog.add_response("ok", "OK");
        dialog.set_default_response(Some("ok"));
        dialog.present(Some(&self.ui.window));
    }

    // ----- refreshing -----

    fn refresh_decks(&mut self) {
        self.decks = self.coll().decks().unwrap_or_default();
        if !self.decks.iter().any(|d| Some(d.id) == self.deck) {
            self.deck = None;
        }
        let ui = &self.ui;
        ui.updating.set(true);
        ui.deck_list.remove_all();
        for deck in &self.decks {
            let row = gtk::Box::builder().spacing(8).build();
            let name = gtk::Label::builder()
                .label(&deck.name)
                .xalign(0.0)
                .hexpand(true)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            let count = gtk::Label::new(Some(&deck.card_count.to_string()));
            count.add_css_class("dim-label");
            count.add_css_class("numeric");
            row.append(&name);
            row.append(&count);
            ui.deck_list.append(&row);
        }
        *ui.deck_ids.borrow_mut() = self.decks.iter().map(|d| d.id).collect();
        let names: Vec<&str> = self.decks.iter().map(|d| d.name.as_str()).collect();
        ui.deck_names.splice(0, ui.deck_names.n_items(), &names);
        ui.updating.set(false);
        if self.deck.is_none()
            && let Some(first) = self.decks.first().map(|d| d.id)
        {
            self.select_deck(Some(first));
        }
        self.select_rows();
        self.sync_state();
    }

    fn select_deck(&mut self, id: Option<DeckId>) {
        self.deck = id;
        self.card = None;
        self.editor = None;
        self.filter = CardFilter::default();
        self.ui.search.set_text("");
        self.ui.filter.set_tags(&[]);
        self.refresh_cards();
        self.sync_state();
    }

    fn refresh_cards(&mut self) {
        let tags = self.coll().tags().unwrap_or_default();
        self.ui.filter.set_vocabulary(tags);
        self.cards = match self.deck {
            Some(deck) => self.coll().cards(deck, &self.filter).unwrap_or_default(),
            None => Vec::new(),
        };
        self.deck_total = self
            .decks
            .iter()
            .find(|d| Some(d.id) == self.deck)
            .map_or(0, |d| d.card_count);
        if self.editor.is_none() && !self.cards.iter().any(|c| Some(c.id) == self.card) {
            self.card = None;
        }
        let ui = &self.ui;
        ui.updating.set(true);
        ui.card_list.remove_all();
        for card in &self.cards {
            let row = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(2)
                .margin_top(4)
                .margin_bottom(4)
                .build();
            let preview = temper_core::markdown::plain_preview(&card.front);
            let front = gtk::Label::builder()
                .label(if preview.is_empty() {
                    "(empty)"
                } else {
                    &preview
                })
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            row.append(&front);
            if !card.tags.is_empty() {
                let tags = gtk::Label::builder()
                    .label(card.tags.join("  "))
                    .xalign(0.0)
                    .ellipsize(gtk::pango::EllipsizeMode::End)
                    .build();
                tags.add_css_class("dim-label");
                tags.add_css_class("caption");
                row.append(&tags);
            }
            ui.card_list.append(&row);
        }
        *ui.card_ids.borrow_mut() = self.cards.iter().map(|c| c.id).collect();
        ui.updating.set(false);

        let filtered = !self.filter.text.trim().is_empty() || !self.filter.tags.is_empty();
        if self.cards.is_empty() {
            if filtered {
                ui.cards_empty.set_title("No Matches");
                ui.cards_empty
                    .set_description(Some("No card in this deck matches the search and tags."));
            } else {
                ui.cards_empty.set_title("No Cards Yet");
                ui.cards_empty
                    .set_description(Some("Press Ctrl+N to write the first one."));
            }
            ui.cards_stack.set_visible_child_name("empty");
        } else {
            ui.cards_stack.set_visible_child_name("list");
        }
        let deck_name = self
            .decks
            .iter()
            .find(|d| Some(d.id) == self.deck)
            .map(|d| d.name.clone())
            .unwrap_or_default();
        ui.deck_title.set_title(&deck_name);
        let count = if filtered {
            format!("{} of {} cards", self.cards.len(), self.deck_total)
        } else {
            format!(
                "{} {}",
                self.deck_total,
                if self.deck_total == 1 {
                    "card"
                } else {
                    "cards"
                }
            )
        };
        ui.deck_title.set_subtitle(&count);
        ui.content_page.set_title(&deck_name);
        self.select_rows();
        self.show_detail();
    }

    /// Makes the list selections match `deck` and `card`, without feedback.
    fn select_rows(&self) {
        let ui = &self.ui;
        ui.updating.set(true);
        let deck_row = self
            .deck
            .and_then(|d| ui.deck_ids.borrow().iter().position(|x| *x == d))
            .and_then(|i| ui.deck_list.row_at_index(i as i32));
        ui.deck_list.select_row(deck_row.as_ref());
        let card_row = self
            .card
            .and_then(|c| ui.card_ids.borrow().iter().position(|x| *x == c))
            .and_then(|i| ui.card_list.row_at_index(i as i32));
        ui.card_list.select_row(card_row.as_ref());
        if let Some(row) = card_row {
            // Bring it into view once the list has its new size.
            glib::idle_add_local_once(move || {
                row.grab_focus();
            });
        }
        ui.updating.set(false);
    }

    /// Which pages are showing and which actions make sense right now.
    fn sync_state(&self) {
        let ui = &self.ui;
        let editing = self.editor.is_some();
        let practising = self.practice.is_some();
        ui.content_stack
            .set_visible_child_name(if self.decks.is_empty() {
                "nodecks"
            } else if practising {
                "practice"
            } else {
                "browse"
            });
        ui.enable("new-card", !practising);
        ui.enable("rename-deck", self.deck.is_some());
        ui.enable("delete-deck", self.deck.is_some());
        ui.enable("edit-card", self.card.is_some() && !editing && !practising);
        ui.enable("save", editing);
        ui.enable("toggle-preview", editing);
        ui.enable("practice", !self.cards.is_empty() && !practising);
        ui.enable("search", !practising);
        ui.deck_menu.set_sensitive(self.deck.is_some());
        ui.edit_button.set_visible(!editing && self.card.is_some());
        ui.delete_button
            .set_visible(!editing && self.card.is_some());
        ui.cancel_button.set_visible(editing);
        ui.save_button.set_visible(editing);
        ui.preview_toggle.set_visible(editing);
        let adding = matches!(
            self.editor,
            Some(Editor {
                mode: EditMode::Add,
                ..
            })
        );
        ui.save_button
            .set_label(if adding { "Add" } else { "Save" });
        ui.save_button.set_tooltip_text(Some(if adding {
            "Add card (Ctrl+Enter)"
        } else {
            "Save card (Ctrl+Enter)"
        }));
        ui.detail_page.set_title(match self.editor {
            Some(Editor {
                mode: EditMode::Add,
                ..
            }) => "New Card",
            Some(_) => "Edit Card",
            None => "Card",
        });
    }

    fn show_detail(&self) {
        let ui = &self.ui;
        if self.editor.is_some() {
            ui.detail_stack.set_visible_child_name("edit");
        } else if let Some(card) = self
            .card
            .and_then(|id| self.cards.iter().find(|c| c.id == id))
        {
            clear(&ui.detail_view);
            ui.detail_view.append(&face(&card.front));
            ui.detail_view
                .append(&gtk::Separator::new(gtk::Orientation::Horizontal));
            ui.detail_view.append(&face(&card.back));
            if let Some(tags) = tag_pills(&card.tags) {
                ui.detail_view.append(&tags);
            }
            ui.detail_stack.set_visible_child_name("view");
        } else {
            ui.detail_stack.set_visible_child_name("none");
        }
        self.sync_state();
    }

    // ----- editor -----

    fn open_editor(&mut self, mode: EditMode, draft: CardDraft) {
        self.practice = None;
        let ui = &self.ui;
        ui.front_buffer.set_text(&draft.front);
        ui.back_buffer.set_text(&draft.back);
        ui.front_buffer.place_cursor(&ui.front_buffer.end_iter());
        ui.editor_tags
            .set_vocabulary(self.coll().tags().unwrap_or_default());
        ui.editor_tags.set_tags(&draft.tags);
        if let Some(i) = self.decks.iter().position(|d| d.id == draft.deck_id) {
            ui.deck_dropdown.set_selected(i as u32);
        }
        ui.preview_toggle.set_active(false);
        ui.editor_stack.set_visible_child_name("source");
        self.editor = Some(Editor {
            mode,
            original: draft,
        });
        self.update_duplicate_warning();
        self.show_detail();
        self.ui.inner.set_show_content(true);
        self.ui.front_view.grab_focus();
    }

    fn editor_draft(&self) -> CardDraft {
        let ui = &self.ui;
        let text =
            |b: &sourceview5::Buffer| b.text(&b.start_iter(), &b.end_iter(), false).to_string();
        let deck_id = self
            .decks
            .get(ui.deck_dropdown.selected() as usize)
            .map(|d| d.id)
            .or(self.editor.as_ref().map(|e| e.original.deck_id))
            .unwrap_or_default();
        CardDraft {
            deck_id,
            front: text(&ui.front_buffer),
            back: text(&ui.back_buffer),
            tags: ui.editor_tags.tags(),
        }
    }

    fn is_dirty(&self) -> bool {
        self.editor
            .as_ref()
            .is_some_and(|e| e.original != self.editor_draft())
    }

    /// Closes the editor unless it has unsaved changes; then it asks, and
    /// `then` runs again if they're discarded. Returns whether to go ahead now.
    fn leave_editor(&mut self, then: Msg, sender: &ComponentSender<Self>) -> bool {
        if self.editor.is_none() {
            return true;
        }
        if !self.is_dirty() {
            self.editor = None;
            self.sync_state();
            return true;
        }
        let dialog = adw::AlertDialog::new(
            Some("Discard Changes?"),
            Some("This card has changes that haven’t been saved."),
        );
        dialog.add_response("keep", "Keep Editing");
        dialog.add_response("discard", "Discard");
        dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("keep"));
        dialog.set_close_response("keep");
        let s = sender.clone();
        dialog.connect_response(None, move |_, response| {
            s.input(if response == "discard" {
                Msg::Discard(Box::new(then.clone()))
            } else {
                Msg::KeepEditing
            });
        });
        dialog.present(Some(&self.ui.window));
        false
    }

    fn update_duplicate_warning(&self) {
        let duplicate = self.editor.as_ref().is_some_and(|editor| {
            let draft = self.editor_draft();
            let except = match editor.mode {
                EditMode::Edit(id) => Some(id),
                EditMode::Add => None,
            };
            !draft.front.trim().is_empty()
                && self
                    .coll()
                    .has_duplicate_front(draft.deck_id, &draft.front, except)
                    .unwrap_or(false)
        });
        self.ui.duplicate_label.set_visible(duplicate);
    }

    fn save(&mut self) {
        let Some(mode) = self.editor.as_ref().map(|e| e.mode) else {
            return;
        };
        let draft = self.editor_draft();
        let result = match mode {
            EditMode::Add => self.coll().add_card(&draft),
            EditMode::Edit(id) => self.coll().update_card(id, &draft).map(|()| id),
        };
        let id = match result {
            Ok(id) => id,
            Err(CollectionError::EmptyFront) => {
                self.toast("A card needs a front");
                self.ui.front_view.grab_focus();
                return;
            }
            Err(e) => return self.toast(&e.to_string()),
        };
        let deck_name = self
            .decks
            .iter()
            .find(|d| d.id == draft.deck_id)
            .map(|d| d.name.clone())
            .unwrap_or_default();
        let elsewhere = Some(draft.deck_id) != self.deck;
        match mode {
            EditMode::Add => {
                // Ready for the next Card: same Deck and Tags, empty sides.
                self.ui.front_buffer.set_text("");
                self.ui.back_buffer.set_text("");
                self.ui.editor_tags.set_tags(&draft.tags);
                self.ui.preview_toggle.set_active(false);
                if let Some(editor) = &mut self.editor {
                    editor.original = CardDraft {
                        front: String::new(),
                        back: String::new(),
                        ..draft
                    };
                }
                if elsewhere {
                    self.toast(&format!("Added to “{deck_name}”"));
                } else {
                    self.card = Some(id);
                }
                self.ui.front_view.grab_focus();
            }
            EditMode::Edit(_) => {
                self.editor = None;
                if elsewhere {
                    self.toast(&format!("Moved to “{deck_name}”"));
                }
            }
        }
        self.refresh_decks();
        self.refresh_cards();
        self.update_duplicate_warning();
        if matches!(mode, EditMode::Add) {
            self.ui.front_view.grab_focus();
        }
    }

    fn delete_card(&mut self, sender: &ComponentSender<Self>) {
        if self.editor.is_some() || self.practice.is_some() {
            return;
        }
        let Some(id) = self.card else { return };
        let position = self.cards.iter().position(|c| c.id == id).unwrap_or(0);
        match self.coll().delete_card(id) {
            Ok(deleted) => {
                self.deleted = Some(deleted);
                // Select the Card that took its place.
                self.card = self
                    .cards
                    .get(position + 1)
                    .or_else(|| position.checked_sub(1).and_then(|p| self.cards.get(p)))
                    .map(|c| c.id);
                self.refresh_decks();
                self.refresh_cards();
                let toast = adw::Toast::builder()
                    .title("Card deleted")
                    .button_label("Undo")
                    .build();
                let s = sender.clone();
                toast.connect_button_clicked(move |_| s.input(Msg::UndoDelete));
                self.ui.toasts.add_toast(toast);
            }
            Err(e) => self.toast(&e.to_string()),
        }
    }

    // ----- decks -----

    fn deck_name_dialog(&self, rename: Option<DeckId>, sender: &ComponentSender<Self>) {
        let current = rename
            .and_then(|id| self.decks.iter().find(|d| d.id == id))
            .map(|d| d.name.clone());
        let (heading, ok) = if rename.is_some() {
            ("Rename Deck", "Rename")
        } else {
            ("New Deck", "Create")
        };
        let dialog = adw::AlertDialog::new(Some(heading), None);
        let entry = gtk::Entry::builder()
            .placeholder_text("Deck name")
            .activates_default(true)
            .text(current.clone().unwrap_or_default())
            .build();
        dialog.set_extra_child(Some(&entry));
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("ok", ok);
        dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("ok"));
        dialog.set_close_response("cancel");
        let taken: Vec<String> = self
            .decks
            .iter()
            .filter(|d| Some(d.id) != rename)
            .map(|d| d.name.to_lowercase())
            .collect();
        let d = dialog.clone();
        let check = move |e: &gtk::Entry| {
            let name = e.text().trim().to_lowercase();
            d.set_response_enabled("ok", !name.is_empty() && !taken.contains(&name));
        };
        check(&entry);
        entry.connect_changed(check);
        let (s, e) = (sender.clone(), entry.clone());
        dialog.connect_response(Some("ok"), move |_, _| {
            let name = e.text().to_string();
            s.input(match rename {
                Some(id) => Msg::DoRenameDeck(id, name),
                None => Msg::CreateDeck(name),
            });
        });
        dialog.present(Some(&self.ui.window));
        entry.grab_focus();
    }

    fn confirm_delete_deck(&mut self, sender: &ComponentSender<Self>) {
        let Some(deck) = self.decks.iter().find(|d| Some(d.id) == self.deck).cloned() else {
            return;
        };
        if deck.card_count == 0 {
            return sender.input(Msg::DoDeleteDeck(deck.id));
        }
        if !self.leave_editor(Msg::DeleteDeck, sender) {
            return;
        }
        let body = format!(
            "This also deletes its {} {}. This can’t be undone.",
            deck.card_count,
            if deck.card_count == 1 {
                "card"
            } else {
                "cards"
            }
        );
        let dialog = adw::AlertDialog::new(Some(&format!("Delete “{}”?", deck.name)), Some(&body));
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("delete", "Delete");
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        let s = sender.clone();
        dialog.connect_response(Some("delete"), move |_, _| {
            s.input(Msg::DoDeleteDeck(deck.id))
        });
        dialog.present(Some(&self.ui.window));
    }

    // ----- practice -----

    fn practice_step(&mut self, step: impl FnOnce(&mut Practice)) {
        if let Some(p) = &mut self.practice {
            step(p);
            self.show_practice();
        }
    }

    fn show_practice(&mut self) {
        let Some(p) = &mut self.practice else { return };
        // Skip Cards deleted since Practice started.
        let card = loop {
            match p.current() {
                Some(id) => match self.coll.as_ref().expect("open").card(id) {
                    Ok(card) => break Some(card),
                    Err(_) => p.forget(id),
                },
                None => break None,
            }
        };
        let p = self.practice.as_ref().expect("checked above");
        let ui = &self.ui;
        let deck = self
            .decks
            .iter()
            .find(|d| Some(d.id) == self.deck)
            .map(|d| d.name.clone())
            .unwrap_or_default();
        ui.practice_title.set_title(&format!("Practice · {deck}"));
        let (pos, total) = p.progress();
        ui.practice_shuffle.set_active(p.shuffled());
        match card {
            Some(card) if !p.finished() => {
                ui.practice_title.set_subtitle(&format!("{pos} of {total}"));
                clear(&ui.practice_front);
                ui.practice_front.append(&render(&card.front));
                clear(&ui.practice_tags);
                let tags = tag_pills(&card.tags);
                ui.practice_tags.set_visible(tags.is_some());
                if let Some(tags) = tags {
                    ui.practice_tags.append(&tags);
                }
                clear(&ui.practice_back);
                ui.practice_back.append(&render(&card.back));
                ui.practice_revealer.set_reveal_child(p.revealed());
                ui.practice_next
                    .set_label(if p.revealed() { "Next" } else { "Show Back" });
                ui.practice_hint.set_label(if p.revealed() {
                    "Space for next"
                } else {
                    "Space to show back"
                });
                ui.practice_next.set_visible(true);
                ui.practice_prev.set_sensitive(pos > 1);
                ui.practice_stack.set_visible_child_name("card");
            }
            _ => {
                ui.practice_title.set_subtitle("");
                ui.practice_done.set_description(Some(&format!(
                    "You went through {total} {}.",
                    if total == 1 { "card" } else { "cards" }
                )));
                ui.practice_hint.set_label("");
                ui.practice_next.set_visible(false);
                ui.practice_prev.set_sensitive(total > 0);
                ui.practice_stack.set_visible_child_name("done");
            }
        }
    }

    // ----- import -----

    fn choose_import(&self, sender: &ComponentSender<Self>) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Anki packages"));
        filter.add_pattern("*.apkg");
        filter.add_pattern("*.colpkg");
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder()
            .title("Import Anki Package")
            .modal(true)
            .filters(&filters)
            .build();
        let s = sender.clone();
        dialog.open(
            Some(&self.ui.window),
            gio::Cancellable::NONE,
            move |result| {
                if let Some(path) = result.ok().and_then(|f| f.path()) {
                    s.input(Msg::Import(path));
                }
            },
        );
    }

    fn start_import(&mut self, sender: &ComponentSender<Self>, source: Source) {
        if self.importing {
            return self.toast("An import is already running");
        }
        self.importing = true;
        self.toast("Importing…");
        let db = self.db_path.clone();
        sender.spawn_oneshot_command(move || {
            // A second connection, so the window stays responsive meanwhile.
            let result = Collection::open(&db)
                .map_err(|e| e.to_string())
                .and_then(|c| {
                    match &source {
                        Source::Package(path) => anki::import_package(&c, path),
                        Source::Profile(dir) => anki::import_profile(&c, dir),
                    }
                    .map_err(|e| e.to_string())
                });
            Cmd::Imported(result)
        });
    }

    /// The one-time offer, on a new Collection, to import Anki Profiles found
    /// on this machine.
    fn offer_profiles(&self, sender: &ComponentSender<Self>) {
        if !startup::profile_offer_pending(self.coll()) {
            return;
        }
        let profiles = anki::find_profiles(&anki::anki_base_dir(&self.env));
        if profiles.is_empty() {
            return startup::close_profile_offer(self.coll());
        }
        let body = if profiles.len() == 1 {
            format!(
                "Temper found your Anki profile “{}” with {} notes. Import them now?\n\nYou can import Anki packages later from the menu.",
                profiles[0].name, profiles[0].note_count
            )
        } else {
            "Temper found these Anki profiles. Import one now?\n\nYou can import Anki packages later from the menu.".into()
        };
        let dialog = adw::AlertDialog::new(Some("Import from Anki?"), Some(&body));
        dialog.add_response("later", "Not Now");
        for (i, p) in profiles.iter().take(3).enumerate() {
            let id = format!("p{i}");
            dialog.add_response(&id, &format!("Import “{}”", p.name));
            dialog.set_response_appearance(&id, adw::ResponseAppearance::Suggested);
        }
        dialog.set_close_response("later");
        dialog.set_default_response(Some("p0"));
        let db = self.db_path.clone();
        let s = sender.clone();
        dialog.connect_response(None, move |_, response| {
            // The offer is made once, whatever the answer.
            if let Ok(c) = Collection::open(&db) {
                startup::close_profile_offer(&c);
            }
            if let Some(p) = response
                .strip_prefix('p')
                .and_then(|i| i.parse::<usize>().ok())
                .and_then(|i| profiles.get(i))
            {
                s.input(Msg::ImportProfile(p.dir.clone()));
            }
        });
        dialog.present(Some(&self.ui.window));
    }
}
