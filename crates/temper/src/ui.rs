//! Builds the window's widgets and wires their signals to [`Msg`]s.
//!
//! Layout: Decks | Cards in the selected Deck | the selected Card (or the
//! editor). Practice takes over the two right-hand panes. Narrow windows
//! collapse the panes into back/forward navigation.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use relm4::ComponentSender;
use relm4::adw::{self, prelude::*};
use relm4::gtk::{self, gdk, gio, glib};
use sourceview5::prelude::*;
use temper_core::state::SidebarWidth;
use temper_core::{CardId, DeckId};

use crate::app::{App, Msg};
use crate::tag_editor::TagEditor;

pub const CSS: &str = "
.tag-chip { border-radius: 999px; padding: 0 0 0 10px; background: alpha(currentColor, .1); }
.tag-chip button { min-height: 22px; min-width: 22px; padding: 0; margin: 2px; }
.tag-pill { border-radius: 999px; padding: 2px 10px; background: alpha(@accent_bg_color, .15); color: @accent_color; font-size: smaller; }
.tag-editor { padding: 2px 4px; border-radius: 8px; background: alpha(currentColor, .06); }
.md-quote { border-left: 3px solid alpha(currentColor, .25); padding-left: 12px; }
.md-code { border-radius: 8px; }
.card-face { font-size: 1.15em; }
.side-label { font-size: smaller; font-weight: bold; opacity: .6; }
.editor-field { border-radius: 8px; padding: 0; }
.editor-field textview, .editor-field text { background: transparent; }
";

/// Handles to every widget the app updates after start-up.
#[derive(Clone)]
pub struct Ui {
    pub window: adw::ApplicationWindow,
    pub toasts: adw::ToastOverlay,
    pub banner: adw::Banner,
    pub root_stack: gtk::Stack,
    pub error_page: adw::StatusPage,

    pub outer: adw::NavigationSplitView,
    pub content_page: adw::NavigationPage,
    pub content_stack: gtk::Stack,
    pub deck_list: gtk::ListBox,
    pub deck_ids: Rc<RefCell<Vec<DeckId>>>,

    pub inner: adw::NavigationSplitView,
    pub deck_title: adw::WindowTitle,
    pub search: gtk::SearchEntry,
    pub filter: TagEditor,
    pub cards_stack: gtk::Stack,
    pub cards_empty: adw::StatusPage,
    pub card_list: gtk::ListBox,
    pub card_ids: Rc<RefCell<Vec<CardId>>>,
    pub deck_menu: gtk::MenuButton,

    pub detail_page: adw::NavigationPage,
    pub detail_stack: gtk::Stack,
    pub detail_view: gtk::Box,
    pub edit_button: gtk::Button,
    pub delete_button: gtk::Button,
    pub cancel_button: gtk::Button,
    pub save_button: gtk::Button,
    pub preview_toggle: gtk::ToggleButton,

    pub front_buffer: sourceview5::Buffer,
    pub back_buffer: sourceview5::Buffer,
    pub front_view: sourceview5::View,
    pub editor_tags: TagEditor,
    pub deck_dropdown: gtk::DropDown,
    pub deck_names: gtk::StringList,
    pub duplicate_label: gtk::Label,
    pub editor_stack: gtk::Stack,
    pub preview_box: gtk::Box,

    pub practice_title: adw::WindowTitle,
    pub practice_stack: gtk::Stack,
    pub practice_front: gtk::Box,
    /// The current Card's Tags, between its Front and Back.
    pub practice_tags: gtk::Box,
    pub practice_back: gtk::Box,
    pub practice_revealer: gtk::Revealer,
    pub practice_hint: gtk::Label,
    pub practice_next: gtk::Button,
    pub practice_prev: gtk::Button,
    pub practice_shuffle: gtk::ToggleButton,
    pub practice_done: adw::StatusPage,

    /// Set while lists are rebuilt in code, so their selection signals are ignored.
    pub updating: Rc<Cell<bool>>,
    pub actions: HashMap<&'static str, gio::SimpleAction>,
}

impl Ui {
    pub fn enable(&self, action: &str, enabled: bool) {
        if let Some(a) = self.actions.get(action) {
            a.set_enabled(enabled);
        }
    }
}

/// (action, accelerators, title shown in the shortcuts dialog)
pub const SHORTCUTS: &[(&str, &[&str], &str)] = &[
    ("new-card", &["<Control>n"], "New card"),
    ("new-deck", &["<Control><Shift>n"], "New deck"),
    ("rename-deck", &["F2"], "Rename deck"),
    ("import", &["<Control>i"], "Import Anki package"),
    ("search", &["<Control>f"], "Search cards"),
    ("edit-card", &["<Control>e"], "Edit card"),
    ("save", &["<Control>Return"], "Save card"),
    ("toggle-preview", &["<Control><Shift>p"], "Toggle preview"),
    ("practice", &["<Control>p"], "Practice"),
    ("shortcuts", &["<Control>question"], "Keyboard shortcuts"),
];

fn header_button(icon: &str, tooltip: &str) -> gtk::Button {
    gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(tooltip)
        .build()
}

fn scrolled(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .child(child)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .build()
}

/// Lets the person drag the line between a split view's sidebar and its
/// content to set the sidebar's width. `AdwNavigationSplitView` has no handle
/// of its own, so a drag that starts on that line sets the widest the sidebar
/// may be and the share of the view it takes. `resized` gets the new width
/// when a drag ends.
fn resizable_sidebar(
    split: &adw::NavigationSplitView,
    sidebar: &adw::NavigationPage,
    resized: impl Fn(SidebarWidth) + 'static,
) {
    // How close to the line, in pixels, a drag must start.
    const GRIP: f64 = 6.0;
    // The narrowest the content may be squeezed to.
    const MIN_CONTENT: f64 = 360.0;

    // The callbacks reach the split view through their controller, which it
    // owns, and hold the sidebar weakly, so neither widget keeps itself alive.
    let sidebar = sidebar.downgrade();
    let edge = {
        let sidebar = sidebar.clone();
        move |split: &adw::NavigationSplitView| -> Option<f64> {
            if split.is_collapsed() {
                return None;
            }
            let bounds = sidebar.upgrade()?.compute_bounds(split)?;
            let x = if split.direction() == gtk::TextDirection::Rtl {
                bounds.x()
            } else {
                bounds.x() + bounds.width()
            };
            Some(f64::from(x))
        }
    };
    let split_of = |c: &gtk::EventController| {
        c.widget()
            .and_then(|w| w.downcast::<adw::NavigationSplitView>().ok())
    };

    let motion = gtk::EventControllerMotion::new();
    {
        let edge = edge.clone();
        motion.connect_motion(move |c, x, _| {
            let Some(split) = split_of(c.upcast_ref()) else {
                return;
            };
            let on_edge = edge(&split).is_some_and(|e| (x - e).abs() <= GRIP);
            split.set_cursor_from_name(on_edge.then_some("col-resize"));
        });
    }
    motion.connect_leave(move |c| {
        if let Some(split) = split_of(c.upcast_ref()) {
            split.set_cursor(None);
        }
    });
    split.add_controller(motion);

    let drag = gtk::GestureDrag::new();
    drag.set_propagation_phase(gtk::PropagationPhase::Capture);
    let start_width = Rc::new(Cell::new(0.0));
    let moved = Rc::new(Cell::new(false));
    {
        let start_width = start_width.clone();
        let sidebar = sidebar.clone();
        drag.connect_drag_begin(move |g, x, _| {
            let on_edge = split_of(g.upcast_ref())
                .and_then(|split| edge(&split))
                .is_some_and(|e| (x - e).abs() <= GRIP);
            match sidebar.upgrade() {
                Some(sidebar) if on_edge => {
                    start_width.set(f64::from(sidebar.width()));
                    g.set_state(gtk::EventSequenceState::Claimed);
                }
                _ => {
                    g.set_state(gtk::EventSequenceState::Denied);
                }
            }
        });
    }
    {
        let moved = moved.clone();
        drag.connect_drag_end(move |g, _, _| {
            if !moved.replace(false) {
                return;
            }
            if let Some(split) = split_of(g.upcast_ref()) {
                resized(SidebarWidth {
                    max: split.max_sidebar_width(),
                    fraction: split.sidebar_width_fraction(),
                });
            }
        });
    }
    drag.connect_drag_update(move |g, dx, _| {
        let Some(split) = split_of(g.upcast_ref()) else {
            return;
        };
        let total = f64::from(split.width());
        if total <= 0.0 {
            return;
        }
        let dx = if split.direction() == gtk::TextDirection::Rtl {
            -dx
        } else {
            dx
        };
        // The split view measures its sidebar in `sp`; the pointer in pixels.
        let unit = split.sidebar_width_unit();
        let px_per_unit = unit.to_px(1.0, Some(&split.settings()));
        let narrowest = split.min_sidebar_width() * px_per_unit;
        let widest = (total - MIN_CONTENT).max(narrowest);
        let width = (start_width.get() + dx).clamp(narrowest, widest);
        split.set_max_sidebar_width(width / px_per_unit);
        split.set_sidebar_width_fraction(width / total);
        moved.set(true);
    });
    split.add_controller(drag);
}

fn editor_view(buffer: &sourceview5::Buffer, min_height: i32) -> (sourceview5::View, gtk::Frame) {
    let view = sourceview5::View::builder()
        .buffer(buffer)
        .monospace(true)
        .wrap_mode(gtk::WrapMode::WordChar)
        .top_margin(10)
        .bottom_margin(10)
        .left_margin(12)
        .right_margin(12)
        .accepts_tab(false)
        .height_request(min_height)
        .build();
    let frame = gtk::Frame::builder().child(&view).build();
    frame.add_css_class("editor-field");
    frame.add_css_class("view");
    (view, frame)
}

fn markdown_buffer() -> sourceview5::Buffer {
    let buffer = sourceview5::Buffer::new(None);
    if let Some(lang) = sourceview5::LanguageManager::default().language("markdown") {
        buffer.set_language(Some(&lang));
    }
    let scheme = |dark: bool| if dark { "Adwaita-dark" } else { "Adwaita" };
    let style = adw::StyleManager::default();
    if let Some(s) = sourceview5::StyleSchemeManager::default().scheme(scheme(style.is_dark())) {
        buffer.set_style_scheme(Some(&s));
    }
    let b = buffer.clone();
    style.connect_dark_notify(move |style| {
        if let Some(s) = sourceview5::StyleSchemeManager::default().scheme(scheme(style.is_dark()))
        {
            b.set_style_scheme(Some(&s));
        }
    });
    buffer
}

pub fn build(window: &adw::ApplicationWindow, sender: &ComponentSender<App>) -> Ui {
    let updating = Rc::new(Cell::new(false));
    let input = |msg: Msg| {
        let s = sender.clone();
        move || s.input(msg.clone())
    };

    // ----- actions -----
    let mut actions = HashMap::new();
    let app = relm4::main_application();
    let action_msgs: &[(&'static str, Msg)] = &[
        ("new-card", Msg::NewCard),
        ("new-deck", Msg::NewDeck),
        ("rename-deck", Msg::RenameDeck),
        ("delete-deck", Msg::DeleteDeck),
        ("import", Msg::ChooseImport),
        ("search", Msg::FocusSearch),
        ("edit-card", Msg::EditCard),
        ("save", Msg::Save),
        ("practice", Msg::StartPractice),
        ("shortcuts", Msg::ShowShortcuts),
    ];
    for (name, msg) in action_msgs {
        let action = gio::SimpleAction::new(name, None);
        let send = input(msg.clone());
        action.connect_activate(move |_, _| send());
        window.add_action(&action);
        actions.insert(*name, action);
    }
    for (name, accels, _) in SHORTCUTS {
        app.set_accels_for_action(&format!("win.{name}"), accels);
    }
    app.set_accels_for_action("window.close", &["<Control>w", "<Control>q"]);

    // ----- decks (left) -----
    let deck_list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .build();
    deck_list.add_css_class("navigation-sidebar");
    let deck_ids: Rc<RefCell<Vec<DeckId>>> = Rc::default();
    {
        let (s, ids, updating) = (sender.clone(), deck_ids.clone(), updating.clone());
        deck_list.connect_row_selected(move |_, row| {
            if let Some(row) = row
                && !updating.get()
                && let Some(id) = ids.borrow().get(row.index() as usize)
            {
                s.input(Msg::SelectDeck(*id));
            }
        });
    }
    let menu = gio::Menu::new();
    menu.append(Some("New Deck"), Some("win.new-deck"));
    menu.append(Some("Import Anki Package…"), Some("win.import"));
    menu.append(Some("Keyboard Shortcuts"), Some("win.shortcuts"));
    let main_menu = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .menu_model(&menu)
        .tooltip_text("Main menu")
        .primary(true)
        .build();
    let deck_header = adw::HeaderBar::new();
    deck_header.pack_end(&main_menu);
    let new_deck = gtk::Button::builder()
        .label("New Deck")
        .action_name("win.new-deck")
        .build();
    new_deck.add_css_class("flat");
    let deck_bottom = gtk::Box::builder()
        .margin_start(6)
        .margin_end(6)
        .margin_top(6)
        .margin_bottom(6)
        .build();
    deck_bottom.append(&new_deck);
    let deck_toolbar = adw::ToolbarView::new();
    deck_toolbar.add_top_bar(&deck_header);
    deck_toolbar.set_content(Some(&scrolled(&deck_list)));
    deck_toolbar.add_bottom_bar(&deck_bottom);
    let deck_page = adw::NavigationPage::new(&deck_toolbar, "Decks");

    // ----- cards (middle) -----
    let deck_title = adw::WindowTitle::new("", "");
    let deck_menu_model = gio::Menu::new();
    deck_menu_model.append(Some("Rename Deck…"), Some("win.rename-deck"));
    deck_menu_model.append(Some("Delete Deck…"), Some("win.delete-deck"));
    let deck_menu = gtk::MenuButton::builder()
        .icon_name("view-more-symbolic")
        .menu_model(&deck_menu_model)
        .tooltip_text("Deck menu")
        .build();
    let cards_header = adw::HeaderBar::builder().title_widget(&deck_title).build();
    cards_header.pack_end(&deck_menu);

    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search cards")
        .hexpand(true)
        .build();
    {
        let s = sender.clone();
        search.connect_search_changed(move |e| s.input(Msg::Search(e.text().to_string())));
        search.connect_stop_search(|e| e.set_text(""));
    }
    let filter = TagEditor::new("Filter by tag");
    {
        let s = sender.clone();
        filter.connect_changed(move |tags| s.input(Msg::FilterTags(tags)));
    }
    let filters = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .margin_start(6)
        .margin_end(6)
        .margin_bottom(6)
        .build();
    filters.append(&search);
    filters.append(filter.widget());

    let card_list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .build();
    card_list.add_css_class("navigation-sidebar");
    let card_ids: Rc<RefCell<Vec<CardId>>> = Rc::default();
    {
        let (s, ids, updating) = (sender.clone(), card_ids.clone(), updating.clone());
        card_list.connect_row_selected(move |_, row| {
            if let Some(row) = row
                && !updating.get()
                && let Some(id) = ids.borrow().get(row.index() as usize)
            {
                s.input(Msg::SelectCard(*id));
            }
        });
    }
    let cards_empty = adw::StatusPage::builder()
        .icon_name("view-paged-symbolic")
        .build();
    cards_empty.add_css_class("compact");
    let cards_stack = gtk::Stack::new();
    cards_stack.add_named(&scrolled(&card_list), Some("list"));
    cards_stack.add_named(&cards_empty, Some("empty"));

    let add_card = gtk::Button::builder()
        .label("New Card")
        .action_name("win.new-card")
        .build();
    add_card.add_css_class("suggested-action");
    let practice_button = gtk::Button::builder()
        .label("Practice")
        .action_name("win.practice")
        .build();
    let cards_bottom = gtk::Box::builder()
        .spacing(6)
        .margin_start(6)
        .margin_end(6)
        .margin_top(6)
        .margin_bottom(6)
        .build();
    cards_bottom.append(&add_card);
    cards_bottom.append(&gtk::Box::builder().hexpand(true).build());
    cards_bottom.append(&practice_button);

    let cards_toolbar = adw::ToolbarView::new();
    cards_toolbar.add_top_bar(&cards_header);
    cards_toolbar.add_top_bar(&filters);
    cards_toolbar.set_content(Some(&cards_stack));
    cards_toolbar.add_bottom_bar(&cards_bottom);
    let cards_page = adw::NavigationPage::new(&cards_toolbar, "Cards");

    // ----- card detail & editor (right) -----
    let edit_button = gtk::Button::builder()
        .label("Edit")
        .action_name("win.edit-card")
        .build();
    let delete_button = header_button("user-trash-symbolic", "Delete card (Delete)");
    {
        let send = input(Msg::DeleteCard);
        delete_button.connect_clicked(move |_| send());
    }
    let cancel_button = gtk::Button::with_label("Cancel");
    {
        let send = input(Msg::Cancel);
        cancel_button.connect_clicked(move |_| send());
    }
    let save_button = gtk::Button::builder()
        .label("Save")
        .action_name("win.save")
        .build();
    save_button.add_css_class("suggested-action");
    let preview_toggle = gtk::ToggleButton::builder()
        .icon_name("view-reveal-symbolic")
        .tooltip_text("Preview (Ctrl+Shift+P)")
        .build();
    {
        let s = sender.clone();
        preview_toggle.connect_toggled(move |b| s.input(Msg::TogglePreview(b.is_active())));
        let toggle = preview_toggle.clone();
        let action = gio::SimpleAction::new("toggle-preview", None);
        action.connect_activate(move |_, _| toggle.set_active(!toggle.is_active()));
        window.add_action(&action);
        actions.insert("toggle-preview", action);
    }
    let detail_header = adw::HeaderBar::new();
    detail_header.pack_start(&cancel_button);
    detail_header.pack_end(&save_button);
    detail_header.pack_end(&preview_toggle);
    detail_header.pack_end(&delete_button);
    detail_header.pack_end(&edit_button);

    let detail_view = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(18)
        .margin_top(24)
        .margin_bottom(24)
        .margin_start(24)
        .margin_end(24)
        .build();
    let detail_clamp = adw::Clamp::builder()
        .maximum_size(760)
        .child(&detail_view)
        .build();

    // Editor
    let front_buffer = markdown_buffer();
    let back_buffer = markdown_buffer();
    let (front_view, front_frame) = editor_view(&front_buffer, 110);
    let (_, back_frame) = editor_view(&back_buffer, 160);
    for buffer in [&front_buffer, &back_buffer] {
        let send = input(Msg::EditorChanged);
        buffer.connect_changed(move |_| send());
    }
    let duplicate_label = gtk::Label::builder()
        .label("Another card in this deck has the same front.")
        .xalign(0.0)
        .visible(false)
        .build();
    duplicate_label.add_css_class("warning");
    duplicate_label.add_css_class("caption");
    let editor_tags = TagEditor::new("Add tags");
    {
        let send = input(Msg::EditorChanged);
        editor_tags.connect_changed(move |_| send());
    }
    let deck_names = gtk::StringList::new(&[]);
    let deck_dropdown = gtk::DropDown::builder().model(&deck_names).build();
    {
        let send = input(Msg::EditorChanged);
        deck_dropdown.connect_selected_notify(move |_| send());
    }
    let side = |text: &str| {
        let l = gtk::Label::builder().label(text).xalign(0.0).build();
        l.add_css_class("side-label");
        l
    };
    let source = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .build();
    source.append(&side("FRONT"));
    source.append(&front_frame);
    source.append(&duplicate_label);
    source.append(&side("BACK"));
    back_frame.set_margin_bottom(6);
    source.append(&back_frame);
    source.append(&side("TAGS"));
    source.append(editor_tags.widget());
    let deck_row = gtk::Box::builder().spacing(12).margin_top(6).build();
    deck_row.append(&side("DECK"));
    deck_row.append(&deck_dropdown);
    source.append(&deck_row);
    let preview_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(18)
        .build();
    let editor_stack = gtk::Stack::new();
    editor_stack.add_named(&source, Some("source"));
    editor_stack.add_named(&preview_box, Some("preview"));
    let editor_clamp = adw::Clamp::builder()
        .maximum_size(760)
        .child(&editor_stack)
        .margin_top(18)
        .margin_bottom(18)
        .margin_start(18)
        .margin_end(18)
        .build();

    let detail_none = adw::StatusPage::builder()
        .icon_name("view-paged-symbolic")
        .title("No Card Selected")
        .description("Pick a card, or press Ctrl+N to write a new one.")
        .build();
    let detail_stack = gtk::Stack::new();
    detail_stack.add_named(&detail_none, Some("none"));
    detail_stack.add_named(&scrolled(&detail_clamp), Some("view"));
    detail_stack.add_named(&scrolled(&editor_clamp), Some("edit"));
    let detail_toolbar = adw::ToolbarView::new();
    detail_toolbar.add_top_bar(&detail_header);
    detail_toolbar.set_content(Some(&detail_stack));
    let detail_page = adw::NavigationPage::new(&detail_toolbar, "Card");

    let inner = adw::NavigationSplitView::builder()
        .sidebar(&cards_page)
        .content(&detail_page)
        .min_sidebar_width(260.0)
        .max_sidebar_width(420.0)
        .sidebar_width_fraction(0.4)
        .build();
    {
        let sender = sender.clone();
        resizable_sidebar(&inner, &cards_page, move |width| {
            sender.input(Msg::CardListResized(width));
        });
    }

    // ----- practice -----
    let practice_title = adw::WindowTitle::new("Practice", "");
    let practice_shuffle = gtk::ToggleButton::builder()
        .icon_name("media-playlist-shuffle-symbolic")
        .tooltip_text("Shuffle")
        .build();
    {
        let s = sender.clone();
        practice_shuffle.connect_toggled(move |b| s.input(Msg::PracticeShuffle(b.is_active())));
    }
    let practice_exit = gtk::Button::with_label("Done");
    {
        let send = input(Msg::ExitPractice);
        practice_exit.connect_clicked(move |_| send());
    }
    let practice_header = adw::HeaderBar::builder()
        .title_widget(&practice_title)
        .build();
    practice_header.pack_start(&practice_exit);
    practice_header.pack_end(&practice_shuffle);
    let practice_front = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    practice_front.add_css_class("card-face");
    let practice_tags = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    let practice_back = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(18)
        .build();
    practice_back.add_css_class("card-face");
    let back_with_rule = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(18)
        .build();
    back_with_rule.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    back_with_rule.append(&practice_back);
    let practice_revealer = gtk::Revealer::builder()
        .child(&back_with_rule)
        .transition_type(gtk::RevealerTransitionType::SlideDown)
        .build();
    let practice_hint = gtk::Label::new(None);
    practice_hint.add_css_class("dim-label");
    let practice_card = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(18)
        .margin_top(36)
        .margin_bottom(36)
        .margin_start(24)
        .margin_end(24)
        .build();
    practice_card.append(&practice_front);
    practice_card.append(&practice_tags);
    practice_card.append(&practice_revealer);
    let practice_clamp = adw::Clamp::builder()
        .maximum_size(760)
        .child(&practice_card)
        .build();
    let practice_prev = gtk::Button::builder()
        .icon_name("go-previous-symbolic")
        .tooltip_text("Previous (←)")
        .build();
    {
        let send = input(Msg::PracticePrevious);
        practice_prev.connect_clicked(move |_| send());
    }
    let practice_next = gtk::Button::builder().label("Show Back").build();
    practice_next.add_css_class("suggested-action");
    practice_next.add_css_class("pill");
    {
        let send = input(Msg::PracticeAdvance);
        practice_next.connect_clicked(move |_| send());
    }
    let practice_bottom = gtk::CenterBox::builder()
        .margin_start(12)
        .margin_end(12)
        .margin_top(8)
        .margin_bottom(8)
        .build();
    practice_bottom.set_start_widget(Some(&practice_prev));
    practice_bottom.set_center_widget(Some(&practice_next));
    practice_bottom.set_end_widget(Some(&practice_hint));

    let restart = gtk::Button::builder()
        .label("Practice Again")
        .halign(gtk::Align::Center)
        .build();
    restart.add_css_class("pill");
    restart.add_css_class("suggested-action");
    {
        let send = input(Msg::PracticeRestart);
        restart.connect_clicked(move |_| send());
    }
    let practice_done = adw::StatusPage::builder()
        .icon_name("object-select-symbolic")
        .title("All Done")
        .child(&restart)
        .build();
    let practice_stack = gtk::Stack::new();
    practice_stack.add_named(&scrolled(&practice_clamp), Some("card"));
    practice_stack.add_named(&practice_done, Some("done"));
    let practice_toolbar = adw::ToolbarView::new();
    practice_toolbar.add_top_bar(&practice_header);
    practice_toolbar.set_content(Some(&practice_stack));
    practice_toolbar.add_bottom_bar(&practice_bottom);
    {
        let s = sender.clone();
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(move |_, key, _, mods| {
            if !mods.is_empty() && mods != gdk::ModifierType::SHIFT_MASK {
                return glib::Propagation::Proceed;
            }
            let msg = match key {
                gdk::Key::space | gdk::Key::Return | gdk::Key::KP_Enter => Msg::PracticeAdvance,
                gdk::Key::Right => Msg::PracticeNext,
                gdk::Key::Left => Msg::PracticePrevious,
                _ => return glib::Propagation::Proceed,
            };
            s.input(msg);
            glib::Propagation::Stop
        });
        practice_toolbar.add_controller(keys);
    }

    // ----- no decks yet -----
    let first_deck = gtk::Button::builder()
        .label("New Deck")
        .action_name("win.new-deck")
        .build();
    first_deck.add_css_class("pill");
    first_deck.add_css_class("suggested-action");
    let first_import = gtk::Button::builder()
        .label("Import Anki Package…")
        .action_name("win.import")
        .build();
    first_import.add_css_class("pill");
    let first_buttons = gtk::Box::builder()
        .spacing(12)
        .halign(gtk::Align::Center)
        .build();
    first_buttons.append(&first_deck);
    first_buttons.append(&first_import);
    let no_decks = adw::StatusPage::builder()
        .icon_name("view-paged-symbolic")
        .title("No Decks Yet")
        .description(
            "Create a deck to start writing cards, or import a package exported from Anki.",
        )
        .child(&first_buttons)
        .build();
    let no_decks_toolbar = adw::ToolbarView::new();
    no_decks_toolbar.add_top_bar(&adw::HeaderBar::builder().show_title(false).build());
    no_decks_toolbar.set_content(Some(&no_decks));

    let content_stack = gtk::Stack::new();
    content_stack.add_named(&no_decks_toolbar, Some("nodecks"));
    content_stack.add_named(&inner, Some("browse"));
    content_stack.add_named(&practice_toolbar, Some("practice"));
    let content_page = adw::NavigationPage::new(&content_stack, "Cards");

    let outer = adw::NavigationSplitView::builder()
        .sidebar(&deck_page)
        .content(&content_page)
        .min_sidebar_width(180.0)
        .max_sidebar_width(260.0)
        .build();

    // ----- window -----
    let banner = adw::Banner::builder()
        .button_label("Dismiss")
        .revealed(false)
        .build();
    banner.connect_button_clicked(|b| b.set_revealed(false));
    let error_page = adw::StatusPage::builder()
        .icon_name("dialog-error-symbolic")
        .title("Temper Can’t Start")
        .build();
    let error_toolbar = adw::ToolbarView::new();
    error_toolbar.add_top_bar(&adw::HeaderBar::new());
    error_toolbar.set_content(Some(&error_page));
    let root_stack = gtk::Stack::new();
    root_stack.add_named(&outer, Some("main"));
    root_stack.add_named(&error_toolbar, Some("error"));
    let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
    column.append(&banner);
    root_stack.set_vexpand(true);
    column.append(&root_stack);
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&column));
    window.set_content(Some(&toasts));

    // Collapse panes on narrow windows; the last matching breakpoint wins.
    let medium = adw::Breakpoint::new(
        adw::BreakpointCondition::parse("max-width: 900sp").expect("valid condition"),
    );
    medium.add_setter(&inner, "collapsed", Some(&true.to_value()));
    window.add_breakpoint(medium);
    let narrow = adw::Breakpoint::new(
        adw::BreakpointCondition::parse("max-width: 560sp").expect("valid condition"),
    );
    narrow.add_setter(&inner, "collapsed", Some(&true.to_value()));
    narrow.add_setter(&outer, "collapsed", Some(&true.to_value()));
    window.add_breakpoint(narrow);

    // Esc and Delete, when nothing focused wants them.
    {
        let s = sender.clone();
        let w = window.clone();
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _, mods| {
            if !mods.is_empty() {
                return glib::Propagation::Proceed;
            }
            match key {
                gdk::Key::Escape => {
                    s.input(Msg::Escape);
                    glib::Propagation::Stop
                }
                gdk::Key::Delete | gdk::Key::KP_Delete => {
                    let typing = gtk::prelude::GtkWindowExt::focus(&w).is_some_and(|f| {
                        f.dynamic_cast_ref::<gtk::Editable>().is_some() || f.is::<gtk::TextView>()
                    });
                    if typing {
                        return glib::Propagation::Proceed;
                    }
                    s.input(Msg::DeleteCard);
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
        window.add_controller(keys);
    }

    // Drop an Anki Package on the window to import it.
    {
        let s = sender.clone();
        let drop = gtk::DropTarget::new(gio::File::static_type(), gdk::DragAction::COPY);
        drop.connect_drop(move |_, value, _, _| {
            match value.get::<gio::File>().ok().and_then(|f| f.path()) {
                Some(path) => {
                    s.input(Msg::Import(path));
                    true
                }
                None => false,
            }
        });
        window.add_controller(drop);
    }

    Ui {
        window: window.clone(),
        toasts,
        banner,
        root_stack,
        error_page,
        outer,
        content_page,
        content_stack,
        deck_list,
        deck_ids,
        inner,
        deck_title,
        search,
        filter,
        cards_stack,
        cards_empty,
        card_list,
        card_ids,
        deck_menu,
        detail_page,
        detail_stack,
        detail_view,
        edit_button,
        delete_button,
        cancel_button,
        save_button,
        preview_toggle,
        front_buffer,
        back_buffer,
        front_view,
        editor_tags,
        deck_dropdown,
        deck_names,
        duplicate_label,
        editor_stack,
        preview_box,
        practice_title,
        practice_stack,
        practice_front,
        practice_tags,
        practice_back,
        practice_revealer,
        practice_hint,
        practice_next,
        practice_prev,
        practice_shuffle,
        practice_done,
        updating,
        actions,
    }
}

pub fn shortcuts_dialog() -> adw::ShortcutsDialog {
    let dialog = adw::ShortcutsDialog::new();
    let general = adw::ShortcutsSection::new(Some("General"));
    for (_, accels, title) in SHORTCUTS {
        general.add(adw::ShortcutsItem::new(title, accels[0]));
    }
    general.add(adw::ShortcutsItem::new("Delete card", "Delete"));
    general.add(adw::ShortcutsItem::new("Back / cancel", "Escape"));
    general.add(adw::ShortcutsItem::new("Close window", "<Control>w"));
    dialog.add(general);
    let practice = adw::ShortcutsSection::new(Some("Practice"));
    practice.add(adw::ShortcutsItem::new(
        "Show back, then next card",
        "space",
    ));
    practice.add(adw::ShortcutsItem::new("Next card", "Right"));
    practice.add(adw::ShortcutsItem::new("Previous card", "Left"));
    dialog.add(practice);
    let tags = adw::ShortcutsSection::new(Some("Tags"));
    tags.add(adw::ShortcutsItem::new("Finish a tag", "space"));
    tags.add(adw::ShortcutsItem::new("Accept suggestion", "Tab"));
    tags.add(adw::ShortcutsItem::new("Remove last tag", "BackSpace"));
    dialog.add(tags);
    dialog
}
