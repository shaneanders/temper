//! Turns a Card side's Markdown into HTML. Everything is escaped, so raw HTML
//! in a Card shows as the text it was written as.

use maud::{Html, html};
use temper_core::markdown::{self, Block, Span};

pub fn markdown(md: &str) -> Html {
    html! { div.md { (blocks(&markdown::parse(md))) } }
}

fn blocks(blocks: &[Block]) -> Html {
    html! { @for b in blocks { (block(b)) } }
}

fn block(block: &Block) -> Html {
    match block {
        Block::Paragraph(s) => html! { p { (spans(s)) } },
        // The page has its own headings, so a Card's start at h3.
        Block::Heading { level: 1, spans: s } => html! { h3 { (spans(s)) } },
        Block::Heading { level: 2, spans: s } => html! { h4 { (spans(s)) } },
        Block::Heading { level: 3, spans: s } => html! { h5 { (spans(s)) } },
        Block::Heading { spans: s, .. } => html! { h6 { (spans(s)) } },
        Block::Code { text, .. } => html! { pre { code { (text) } } },
        Block::List { start, items } => {
            let items = html! { @for item in items { li { (blocks(item)) } } };
            match start {
                Some(n) => html! { ol start=(n) { (items) } },
                None => html! { ul { (items) } },
            }
        }
        Block::Quote(inner) => html! { blockquote { (blocks(inner)) } },
        Block::Rule => html! { hr; },
    }
}

fn spans(spans: &[Span]) -> Html {
    html! { @for s in spans { (span(s)) } }
}

fn span(span: &Span) -> Html {
    let mut out = html! { (span.text) };
    if span.style.code {
        out = html! { code { (out) } };
    }
    if span.style.bold {
        out = html! { strong { (out) } };
    }
    if span.style.italic {
        out = html! { em { (out) } };
    }
    if span.style.strike {
        out = html! { s { (out) } };
    }
    match &span.link {
        Some(href) if is_safe_link(href) => {
            html! { a href=(href) target="_blank" rel="noopener noreferrer" { (out) } }
        }
        _ => out,
    }
}

/// Imported Cards can hold any link, and a `javascript:` one would run with
/// full access to the Collection.
fn is_safe_link(href: &str) -> bool {
    let href = href.to_ascii_lowercase();
    ["http://", "https://", "mailto:"]
        .iter()
        .any(|scheme| href.starts_with(scheme))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn html(md: &str) -> String {
        markdown(md).into_string()
    }

    #[test]
    fn draws_blocks_and_styles() {
        assert_eq!(
            html("# T\n\n**b** `c`\n\n3. x\n\n> q\n\n```rs\na < b\n```"),
            "<div class=\"md\"><h3>T</h3><p><strong>b</strong> <code>c</code></p>\
             <ol start=\"3\"><li><p>x</p></li></ol><blockquote><p>q</p></blockquote>\
             <pre><code>a &lt; b</code></pre></div>"
        );
    }

    #[test]
    fn raw_html_is_shown_not_run() {
        let out = html("<script>alert(1)</script>");
        assert!(!out.contains("<script"), "{out}");
        assert!(out.contains("&lt;script&gt;"), "{out}");
    }

    #[test]
    fn only_web_and_mail_links_are_links() {
        assert!(html("[x](https://a.example)").contains("href=\"https://a.example\""));
        for bad in ["JavaScript:alert(1)", "data:text/html,x", "/decks/1"] {
            let out = html(&format!("[x]({bad})"));
            assert!(!out.contains("<a"), "{out}");
        }
    }
}
