//! Parses a Card's Markdown into a small document tree that a UI can draw.
//!
//! Supported: paragraphs, line breaks, emphasis, strong, strikethrough, inline
//! code, fenced and indented code, lists, headings, block quotes, links and
//! horizontal rules. Raw HTML is kept as literal text. A single newline is a
//! line break, as people expect on a flashcard.

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Paragraph(Vec<Span>),
    Heading {
        level: u8,
        spans: Vec<Span>,
    },
    Code {
        lang: Option<String>,
        text: String,
    },
    List {
        start: Option<u64>,
        items: Vec<Vec<Block>>,
    },
    Quote(Vec<Block>),
    Rule,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub style: Style,
    pub link: Option<String>,
}

pub fn parse(markdown: &str) -> Vec<Block> {
    let mut b = Builder {
        containers: vec![Container::Blocks(Vec::new())],
        ..Default::default()
    };
    for event in Parser::new_ext(markdown, Options::ENABLE_STRIKETHROUGH) {
        b.event(event);
    }
    b.flush_inline();
    match b.containers.pop() {
        Some(Container::Blocks(blocks)) => blocks,
        _ => Vec::new(),
    }
}

/// The first line of a Card side as plain text, for lists.
pub fn plain_preview(markdown: &str) -> String {
    fn text_of(blocks: &[Block], out: &mut String) {
        for block in blocks {
            if !out.is_empty() {
                return;
            }
            match block {
                Block::Paragraph(spans) | Block::Heading { spans, .. } => {
                    out.extend(spans.iter().map(|s| s.text.as_str()));
                }
                Block::Code { text, .. } => out.push_str(text),
                Block::List { items, .. } => items.iter().take(1).for_each(|i| text_of(i, out)),
                Block::Quote(inner) => text_of(inner, out),
                Block::Rule => {}
            }
        }
    }
    let mut out = String::new();
    text_of(&parse(markdown), &mut out);
    out.lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim()
        .to_string()
}

enum Container {
    Blocks(Vec<Block>),
    Quote(Vec<Block>),
    List {
        start: Option<u64>,
        items: Vec<Vec<Block>>,
    },
    Item(Vec<Block>),
}

enum InlineKind {
    Paragraph,
    Heading(u8),
}

#[derive(Default)]
struct Builder {
    containers: Vec<Container>,
    inline: Option<(InlineKind, Vec<Span>)>,
    code: Option<(Option<String>, String)>,
    bold: u32,
    italic: u32,
    strike: u32,
    link: Option<String>,
}

impl Builder {
    fn event(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(t) => {
                if let Some((_, code)) = &mut self.code {
                    code.push_str(&t);
                } else {
                    self.span(&t, false);
                }
            }
            Event::Code(t) => self.span(&t, true),
            Event::Html(t) | Event::InlineHtml(t) => self.span(&t, false),
            Event::SoftBreak | Event::HardBreak => self.span("\n", false),
            Event::Rule => self.push_block(Block::Rule),
            _ => {}
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Paragraph => self.begin_inline(InlineKind::Paragraph),
            Tag::Heading { level, .. } => {
                self.begin_inline(InlineKind::Heading(heading_level(level)))
            }
            Tag::BlockQuote(_) => {
                self.flush_inline();
                self.containers.push(Container::Quote(Vec::new()));
            }
            Tag::CodeBlock(kind) => {
                self.flush_inline();
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => info
                        .split_whitespace()
                        .next()
                        .filter(|l| !l.is_empty())
                        .map(str::to_string),
                    CodeBlockKind::Indented => None,
                };
                self.code = Some((lang, String::new()));
            }
            Tag::List(start) => {
                self.flush_inline();
                self.containers.push(Container::List {
                    start,
                    items: Vec::new(),
                });
            }
            Tag::Item => {
                self.flush_inline();
                self.containers.push(Container::Item(Vec::new()));
            }
            Tag::Emphasis => self.italic += 1,
            Tag::Strong => self.bold += 1,
            Tag::Strikethrough => self.strike += 1,
            Tag::Link { dest_url, .. } => self.link = Some(dest_url.to_string()),
            Tag::Image { dest_url, .. } => self.span(&format!("[image: {dest_url}] "), false),
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::HtmlBlock => self.flush_inline(),
            TagEnd::BlockQuote(_) => {
                self.flush_inline();
                if let Some(Container::Quote(blocks)) = self.containers.pop() {
                    self.push_block(Block::Quote(blocks));
                }
            }
            TagEnd::CodeBlock => {
                if let Some((lang, mut text)) = self.code.take() {
                    if text.ends_with('\n') {
                        text.pop();
                    }
                    self.push_block(Block::Code { lang, text });
                }
            }
            TagEnd::List(_) => {
                self.flush_inline();
                if let Some(Container::List { start, items }) = self.containers.pop() {
                    self.push_block(Block::List { start, items });
                }
            }
            TagEnd::Item => {
                self.flush_inline();
                if let Some(Container::Item(blocks)) = self.containers.pop()
                    && let Some(Container::List { items, .. }) = self.containers.last_mut()
                {
                    items.push(blocks);
                }
            }
            TagEnd::Emphasis => self.italic = self.italic.saturating_sub(1),
            TagEnd::Strong => self.bold = self.bold.saturating_sub(1),
            TagEnd::Strikethrough => self.strike = self.strike.saturating_sub(1),
            TagEnd::Link => self.link = None,
            _ => {}
        }
    }

    fn begin_inline(&mut self, kind: InlineKind) {
        self.flush_inline();
        self.inline = Some((kind, Vec::new()));
    }

    fn span(&mut self, text: &str, code: bool) {
        if self.inline.is_none() {
            // Text in a tight list item, or an HTML block, has no paragraph.
            self.inline = Some((InlineKind::Paragraph, Vec::new()));
        }
        let style = Style {
            bold: self.bold > 0,
            italic: self.italic > 0,
            strike: self.strike > 0,
            code,
        };
        let link = self.link.clone();
        let (_, spans) = self.inline.as_mut().expect("just set");
        if let Some(last) = spans.last_mut()
            && last.style == style
            && last.link == link
        {
            last.text.push_str(text);
            return;
        }
        spans.push(Span {
            text: text.to_string(),
            style,
            link,
        });
    }

    fn flush_inline(&mut self) {
        if let Some((kind, mut spans)) = self.inline.take() {
            if let Some(last) = spans.last_mut() {
                let trimmed = last.text.trim_end_matches('\n').len();
                last.text.truncate(trimmed);
            }
            spans.retain(|s| !s.text.is_empty());
            if spans.is_empty() {
                return;
            }
            self.push_block(match kind {
                InlineKind::Paragraph => Block::Paragraph(spans),
                InlineKind::Heading(level) => Block::Heading { level, spans },
            });
        }
    }

    fn push_block(&mut self, block: Block) {
        if self.inline.is_some() {
            self.flush_inline();
        }
        match self.containers.last_mut() {
            Some(Container::Blocks(b) | Container::Quote(b) | Container::Item(b)) => b.push(block),
            Some(Container::List { .. }) | None => {
                // A block directly in a list (shouldn't happen): give it its own item.
                if let Some(Container::List { items, .. }) = self.containers.last_mut() {
                    items.push(vec![block]);
                }
            }
        }
    }
}

fn heading_level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> Span {
        Span {
            text: text.into(),
            style: Style::default(),
            link: None,
        }
    }

    #[test]
    fn single_newlines_are_line_breaks() {
        assert_eq!(parse("a\nb"), vec![Block::Paragraph(vec![plain("a\nb")])]);
    }

    #[test]
    fn inline_styles_and_links() {
        let blocks = parse("**b** `c` [l](https://x.org)");
        let Block::Paragraph(spans) = &blocks[0] else {
            panic!()
        };
        assert!(spans[0].style.bold);
        assert!(spans[2].style.code);
        assert_eq!(spans[4].link.as_deref(), Some("https://x.org"));
    }

    #[test]
    fn fenced_code_keeps_language() {
        assert_eq!(
            parse("```sh\nls -l\n```"),
            vec![Block::Code {
                lang: Some("sh".into()),
                text: "ls -l".into()
            }]
        );
    }

    #[test]
    fn tight_and_ordered_lists() {
        assert_eq!(
            parse("1. one\n2. two"),
            vec![Block::List {
                start: Some(1),
                items: vec![
                    vec![Block::Paragraph(vec![plain("one")])],
                    vec![Block::Paragraph(vec![plain("two")])]
                ],
            }]
        );
    }

    #[test]
    fn raw_html_is_literal_text() {
        assert_eq!(
            parse("a <b>x</b>"),
            vec![Block::Paragraph(vec![plain("a <b>x</b>")])]
        );
    }

    #[test]
    fn globs_do_not_turn_into_emphasis() {
        let text = "ls [gpq]*\n\n[gpq] matches one char. Also [^umt]*";
        let all: String = parse(text)
            .iter()
            .flat_map(|b| match b {
                Block::Paragraph(s) => s.clone(),
                _ => vec![],
            })
            .map(|s| {
                assert!(!s.style.italic);
                s.text
            })
            .collect();
        assert!(all.contains("[gpq]*"));
    }

    #[test]
    fn preview_is_first_line_without_markup() {
        assert_eq!(plain_preview("**What** is `ls`?\nmore"), "What is ls?");
    }
}
