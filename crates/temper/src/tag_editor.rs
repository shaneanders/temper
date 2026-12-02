//! An entry that collects Tags as removable chips and suggests existing Tags
//! as you type. Space, comma or Enter completes a Tag; Tab, Enter or a click
//! accepts the highlighted suggestion; Backspace in an empty entry removes the
//! last chip.

use std::cell::RefCell;
use std::rc::Rc;

use relm4::gtk::{self, gdk, glib, prelude::*};
use temper_core::TagUsage;
use temper_core::tags::{parse_tags, suggest, tag_key};

const MAX_SUGGESTIONS: usize = 8;

#[derive(Clone)]
pub struct TagEditor {
    root: gtk::FlowBox,
    entry: gtk::Entry,
    popover: gtk::Popover,
    list: gtk::ListBox,
    state: Rc<RefCell<State>>,
}

#[derive(Default)]
struct State {
    tags: Vec<String>,
    chips: Vec<gtk::FlowBoxChild>,
    vocabulary: Vec<TagUsage>,
    suggestions: Vec<String>,
    on_change: Vec<Rc<dyn Fn(Vec<String>)>>,
}

impl TagEditor {
    pub fn new(placeholder: &str) -> Self {
        let root = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .column_spacing(6)
            .row_spacing(6)
            .max_children_per_line(64)
            .homogeneous(false)
            .build();
        root.add_css_class("tag-editor");
        let entry = gtk::Entry::builder()
            .placeholder_text(placeholder)
            .hexpand(true)
            .width_chars(12)
            .build();
        entry.add_css_class("flat");
        root.append(&entry);

        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Single)
            .build();
        list.add_css_class("navigation-sidebar");
        let popover = gtk::Popover::builder()
            .child(&list)
            .autohide(false)
            .has_arrow(false)
            .position(gtk::PositionType::Bottom)
            .can_focus(false)
            .build();
        popover.set_parent(&entry);

        let editor = Self {
            root,
            entry,
            popover,
            list,
            state: Rc::new(RefCell::new(State::default())),
        };
        editor.connect_signals();
        editor
    }

    pub fn widget(&self) -> &gtk::FlowBox {
        &self.root
    }

    /// The Tags people can be offered, most used first.
    pub fn set_vocabulary(&self, vocabulary: Vec<TagUsage>) {
        self.state.borrow_mut().vocabulary = vocabulary;
    }

    /// Replaces the Tags without notifying listeners.
    pub fn set_tags(&self, tags: &[String]) {
        self.entry.set_text("");
        let chips = std::mem::take(&mut self.state.borrow_mut().chips);
        for chip in chips {
            self.root.remove(&chip);
        }
        self.state.borrow_mut().tags.clear();
        for tag in tags {
            self.push_tag(tag);
        }
        self.hide_suggestions();
    }

    /// The Tags, including anything still typed in the entry.
    pub fn tags(&self) -> Vec<String> {
        let mut tags = self.state.borrow().tags.clone();
        for t in parse_tags(&self.entry.text()) {
            if !tags.iter().any(|x| tag_key(x) == tag_key(&t)) {
                tags.push(self.spelling(&t));
            }
        }
        tags
    }

    /// The Collection's spelling of a Tag, or `raw` if the Collection lacks it.
    fn spelling(&self, raw: &str) -> String {
        let key = tag_key(raw);
        self.state
            .borrow()
            .vocabulary
            .iter()
            .find(|t| tag_key(&t.name) == key)
            .map(|t| t.name.clone())
            .unwrap_or_else(|| raw.to_string())
    }

    pub fn connect_changed(&self, f: impl Fn(Vec<String>) + 'static) {
        self.state.borrow_mut().on_change.push(Rc::new(f));
    }

    fn notify(&self) {
        let tags = self.state.borrow().tags.clone();
        let listeners = self.state.borrow().on_change.clone();
        for f in listeners {
            f(tags.clone());
        }
    }

    /// Adds a Tag, reusing the existing spelling if the Collection has it.
    fn push_tag(&self, raw: &str) -> bool {
        let key = tag_key(raw);
        if key.is_empty() || self.state.borrow().tags.iter().any(|t| tag_key(t) == key) {
            return false;
        }
        let spelled = self.spelling(raw);

        let chip = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        chip.add_css_class("tag-chip");
        chip.append(&gtk::Label::new(Some(&spelled)));
        let remove = gtk::Button::from_icon_name("window-close-symbolic");
        remove.add_css_class("flat");
        remove.add_css_class("circular");
        remove.set_tooltip_text(Some(&format!("Remove {spelled}")));
        remove.set_focusable(false);
        chip.append(&remove);
        let child = gtk::FlowBoxChild::builder()
            .child(&chip)
            .focusable(false)
            .build();
        let entry_pos = self.state.borrow().chips.len() as i32;
        self.root.insert(&child, entry_pos);

        let this = self.clone();
        let tag = spelled.clone();
        remove.connect_clicked(move |_| this.remove_tag(&tag));

        let mut state = self.state.borrow_mut();
        state.tags.push(spelled);
        state.chips.push(child);
        true
    }

    fn remove_tag(&self, tag: &str) {
        let child = {
            let mut state = self.state.borrow_mut();
            let Some(i) = state.tags.iter().position(|t| t == tag) else {
                return;
            };
            state.tags.remove(i);
            state.chips.remove(i)
        };
        self.root.remove(&child);
        self.notify();
    }

    /// Turns whatever is typed into Tags.
    fn commit_typed(&self) -> bool {
        let typed = self.entry.text().to_string();
        self.entry.set_text("");
        let mut changed = false;
        for t in parse_tags(&typed) {
            changed |= self.push_tag(&t);
        }
        self.hide_suggestions();
        if changed {
            self.notify();
        }
        changed
    }

    fn accept_suggestion(&self, index: usize) {
        let Some(tag) = self.state.borrow().suggestions.get(index).cloned() else {
            return;
        };
        self.entry.set_text("");
        if self.push_tag(&tag) {
            self.notify();
        }
        self.hide_suggestions();
    }

    fn update_suggestions(&self) {
        let typed = self.entry.text().to_string();
        let suggestions: Vec<String> = {
            let state = self.state.borrow();
            suggest(&state.vocabulary, &typed, &state.tags, MAX_SUGGESTIONS)
                .into_iter()
                .map(|t| t.name.clone())
                .collect()
        };
        self.list.remove_all();
        for s in &suggestions {
            let label = gtk::Label::builder().label(s).xalign(0.0).build();
            self.list.append(&label);
        }
        let any = !suggestions.is_empty();
        self.state.borrow_mut().suggestions = suggestions;
        if any {
            self.list.select_row(self.list.row_at_index(0).as_ref());
            self.popover.popup();
        } else {
            self.popover.popdown();
        }
    }

    fn hide_suggestions(&self) {
        self.state.borrow_mut().suggestions.clear();
        self.popover.popdown();
    }

    fn selected_suggestion(&self) -> Option<usize> {
        if !self.popover.is_visible() {
            return None;
        }
        self.list.selected_row().map(|r| r.index() as usize)
    }

    fn move_selection(&self, delta: i32) {
        let n = self.state.borrow().suggestions.len() as i32;
        if n == 0 {
            return;
        }
        let current = self.list.selected_row().map(|r| r.index()).unwrap_or(-1);
        let next = (current + delta).rem_euclid(n);
        self.list.select_row(self.list.row_at_index(next).as_ref());
    }

    fn connect_signals(&self) {
        let this = self.clone();
        self.entry.connect_changed(move |entry| {
            let text = entry.text();
            if text.contains(|c: char| c.is_whitespace() || c == ',') {
                // Typed or pasted a separator: everything before it becomes Tags.
                let (done, rest) = match text.rfind(|c: char| c.is_whitespace() || c == ',') {
                    Some(i) => (text[..i].to_string(), text[i + 1..].to_string()),
                    None => (String::new(), text.to_string()),
                };
                let this = this.clone();
                // Changing the text inside its own `changed` handler is not allowed.
                glib::idle_add_local_once(move || {
                    let mut changed = false;
                    for t in parse_tags(&done) {
                        changed |= this.push_tag(&t);
                    }
                    this.entry.set_text(&rest);
                    this.entry.set_position(-1);
                    if changed {
                        this.notify();
                    }
                    this.update_suggestions();
                });
                return;
            }
            this.update_suggestions();
        });

        let this = self.clone();
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(move |_, key, _, mods| {
            if mods.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK) {
                return glib::Propagation::Proceed;
            }
            match key {
                gdk::Key::Down => {
                    this.move_selection(1);
                    glib::Propagation::Stop
                }
                gdk::Key::Up => {
                    this.move_selection(-1);
                    glib::Propagation::Stop
                }
                gdk::Key::Tab if this.selected_suggestion().is_some() => {
                    this.accept_suggestion(this.selected_suggestion().unwrap_or(0));
                    glib::Propagation::Stop
                }
                gdk::Key::Return | gdk::Key::KP_Enter => {
                    if let Some(i) = this.selected_suggestion() {
                        this.accept_suggestion(i);
                        glib::Propagation::Stop
                    } else if !this.entry.text().is_empty() {
                        this.commit_typed();
                        glib::Propagation::Stop
                    } else {
                        glib::Propagation::Proceed
                    }
                }
                gdk::Key::Escape if this.popover.is_visible() => {
                    this.hide_suggestions();
                    glib::Propagation::Stop
                }
                gdk::Key::BackSpace if this.entry.text().is_empty() => {
                    let last = this.state.borrow().tags.last().cloned();
                    if let Some(last) = last {
                        this.remove_tag(&last);
                    }
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
        self.entry.add_controller(keys);

        let this = self.clone();
        self.list
            .connect_row_activated(move |_, row| this.accept_suggestion(row.index() as usize));

        let this = self.clone();
        let focus = gtk::EventControllerFocus::new();
        focus.connect_leave(move |_| {
            let this = this.clone();
            // Let a click on a suggestion land before hiding them.
            glib::timeout_add_local_once(std::time::Duration::from_millis(150), move || {
                if !this
                    .entry
                    .state_flags()
                    .contains(gtk::StateFlags::FOCUS_WITHIN)
                {
                    this.commit_typed();
                }
            });
        });
        self.entry.add_controller(focus);
    }
}
