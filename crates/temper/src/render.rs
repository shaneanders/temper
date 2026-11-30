//! Draws a Card side's Markdown with GTK widgets: labels with Pango markup for
//! text, and read-only GtkSourceView for code blocks.

use relm4::adw;
use relm4::gtk::{self, glib, prelude::*};
use sourceview5::prelude::*;
use temper_core::markdown::{self, Block, Span};

pub fn render(md: &str) -> gtk::Box {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 12);
    for block in markdown::parse(md) {
        root.append(&block_widget(&block));
    }
    root
}

fn block_widget(block: &Block) -> gtk::Widget {
    match block {
        Block::Paragraph(spans) => text_label(&markup(spans)).upcast(),
        Block::Heading { level, spans } => {
            let label = text_label(&markup(spans));
            label.add_css_class(match level {
                1 => "title-1",
                2 => "title-2",
                3 => "title-3",
                _ => "title-4",
            });
            label.upcast()
        }
        Block::Code { lang, text } => code_block(lang.as_deref(), text),
        Block::List { start, items } => {
            let list = gtk::Box::new(gtk::Orientation::Vertical, 6);
            for (i, item) in items.iter().enumerate() {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                let marker = match start {
                    Some(n) => format!("{}.", n + i as u64),
                    None => "•".to_string(),
                };
                let marker = gtk::Label::builder()
                    .label(marker)
                    .valign(gtk::Align::Start)
                    .xalign(1.0)
                    .build();
                marker.set_width_chars(2);
                let body = gtk::Box::new(gtk::Orientation::Vertical, 6);
                body.set_hexpand(true);
                for b in item {
                    body.append(&block_widget(b));
                }
                row.append(&marker);
                row.append(&body);
                list.append(&row);
            }
            list.upcast()
        }
        Block::Quote(blocks) => {
            let quote = gtk::Box::new(gtk::Orientation::Vertical, 8);
            quote.add_css_class("md-quote");
            for b in blocks {
                quote.append(&block_widget(b));
            }
            quote.upcast()
        }
        Block::Rule => gtk::Separator::new(gtk::Orientation::Horizontal).upcast(),
    }
}

fn text_label(markup: &str) -> gtk::Label {
    let label = gtk::Label::builder()
        .use_markup(true)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .xalign(0.0)
        .selectable(true)
        .focusable(false)
        .build();
    label.set_markup(markup);
    label
}

fn markup(spans: &[Span]) -> String {
    let mut out = String::new();
    for span in spans {
        let mut text = glib::markup_escape_text(&span.text).to_string();
        if span.style.code {
            text =
                format!("<span font_family=\"monospace\" background=\"#80808030\">{text}</span>");
        }
        if span.style.bold {
            text = format!("<b>{text}</b>");
        }
        if span.style.italic {
            text = format!("<i>{text}</i>");
        }
        if span.style.strike {
            text = format!("<s>{text}</s>");
        }
        if let Some(href) = &span.link {
            text = format!("<a href=\"{}\">{text}</a>", glib::markup_escape_text(href));
        }
        out.push_str(&text);
    }
    out
}

fn code_block(lang: Option<&str>, text: &str) -> gtk::Widget {
    let buffer = sourceview5::Buffer::new(None);
    buffer.set_text(text);
    buffer.set_highlight_matching_brackets(false);
    if let Some(language) = lang.and_then(language_for) {
        buffer.set_language(Some(&language));
    }
    let dark = adw::StyleManager::default().is_dark();
    let scheme_id = if dark { "Adwaita-dark" } else { "Adwaita" };
    if let Some(scheme) = sourceview5::StyleSchemeManager::default().scheme(scheme_id) {
        buffer.set_style_scheme(Some(&scheme));
    }
    let view = sourceview5::View::builder()
        .buffer(&buffer)
        .editable(false)
        .cursor_visible(false)
        .monospace(true)
        .top_margin(10)
        .bottom_margin(10)
        .left_margin(12)
        .right_margin(12)
        .build();
    let scroller = gtk::ScrolledWindow::builder()
        .child(&view)
        .vscrollbar_policy(gtk::PolicyType::Never)
        .hscrollbar_policy(gtk::PolicyType::Automatic)
        .propagate_natural_height(true)
        .build();
    scroller.add_css_class("md-code");
    scroller.set_overflow(gtk::Overflow::Hidden);
    scroller.upcast()
}

fn language_for(tag: &str) -> Option<sourceview5::Language> {
    let id = match tag.to_lowercase().as_str() {
        "sh" | "bash" | "shell" | "zsh" | "console" => "sh".to_string(),
        "py" => "python3".to_string(),
        "js" | "javascript" => "js".to_string(),
        "ts" => "typescript".to_string(),
        "rs" => "rust".to_string(),
        "yml" => "yaml".to_string(),
        "dockerfile" => "docker".to_string(),
        "md" => "markdown".to_string(),
        other => other.to_string(),
    };
    sourceview5::LanguageManager::default().language(&id)
}
