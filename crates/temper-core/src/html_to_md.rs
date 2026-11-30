//! Converts the light HTML found in Anki fields into Markdown.
//!
//! Structure (`<br>`, `<div>`, `<code>`, bold, lists …) becomes Markdown;
//! entities are decoded; any other tag is dropped. Plain text is kept as
//! written, *not* escaped, so Markdown people already typed in Anki (such as
//! backticks) starts rendering.

/// The converted Markdown and how many media references were replaced by
/// placeholders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converted {
    pub markdown: String,
    pub media_replaced: usize,
}

pub fn convert(html: &str) -> Converted {
    let mut c = Converter::default();
    let mut rest = html;
    while let Some(lt) = rest.find('<') {
        c.text(&rest[..lt]);
        let after = &rest[lt..];
        match parse_tag(after) {
            Some((tag, len)) => {
                c.tag(&tag);
                rest = &after[len..];
            }
            None => {
                c.text("<");
                rest = &after[1..];
            }
        }
    }
    c.text(rest);
    c.finish()
}

#[derive(Debug)]
struct Tag {
    name: String,
    closing: bool,
    attrs: String,
}

impl Tag {
    fn attr(&self, name: &str) -> Option<String> {
        let lower = self.attrs.to_ascii_lowercase();
        let mut from = 0;
        while let Some(pos) = lower[from..].find(name) {
            let start = from + pos;
            from = start + name.len();
            let preceded_ok = start == 0 || lower.as_bytes()[start - 1].is_ascii_whitespace();
            let rest = self.attrs[from..].trim_start();
            if !preceded_ok || !rest.starts_with('=') {
                continue;
            }
            let rest = rest[1..].trim_start();
            let value = match rest.chars().next() {
                Some(q @ ('"' | '\'')) => rest[1..].split(q).next().unwrap_or(""),
                _ => rest
                    .split(|c: char| c.is_whitespace() || c == '>')
                    .next()
                    .unwrap_or(""),
            };
            return Some(html_escape::decode_html_entities(value).into_owned());
        }
        None
    }
}

/// Parses `<name attrs>` or `</name>` at the start of `s`, returning the tag
/// and its length in bytes.
fn parse_tag(s: &str) -> Option<(Tag, usize)> {
    let end = s.find('>')?;
    let inner = &s[1..end];
    let (closing, inner) = match inner.strip_prefix('/') {
        Some(i) => (true, i),
        None => (false, inner),
    };
    let name_len = inner
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(inner.len());
    if name_len == 0 || !inner.as_bytes()[0].is_ascii_alphabetic() {
        return None;
    }
    let name = inner[..name_len].to_ascii_lowercase();
    let attrs = inner[name_len..].trim_end_matches('/').to_string();
    Some((
        Tag {
            name,
            closing,
            attrs,
        },
        end + 1,
    ))
}

#[derive(Default)]
struct Converter {
    out: String,
    media: usize,
    in_pre: usize,
    lists: Vec<bool>, // true = ordered
    links: Vec<String>,
}

impl Converter {
    fn text(&mut self, raw: &str) {
        if raw.is_empty() {
            return;
        }
        let decoded = html_escape::decode_html_entities(raw).replace('\u{a0}', " ");
        let text = if self.in_pre > 0 {
            decoded
        } else {
            decoded.replace(['\r', '\n'], " ")
        };
        let text = self.replace_sounds(&text);
        self.out.push_str(&text);
    }

    fn replace_sounds(&mut self, text: &str) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some(start) = rest.find("[sound:") {
            let Some(len) = rest[start..].find(']') else {
                break;
            };
            out.push_str(&rest[..start]);
            out.push_str(&format!("[sound: {}]", &rest[start + 7..start + len]));
            self.media += 1;
            rest = &rest[start + len + 1..];
        }
        out.push_str(rest);
        out
    }

    fn newline(&mut self) {
        if !self.out.is_empty() && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
    }

    fn blank_line(&mut self) {
        if self.out.is_empty() {
            return;
        }
        while !self.out.ends_with("\n\n") {
            self.out.push('\n');
        }
    }

    fn tag(&mut self, t: &Tag) {
        match (t.name.as_str(), t.closing) {
            ("br", _) => self.out.push('\n'),
            ("div", false) => self.newline(),
            ("div", true) => {}
            ("p", _) => self.blank_line(),
            ("b" | "strong", _) => self.out.push_str("**"),
            ("i" | "em", _) => self.out.push('*'),
            ("s" | "strike" | "del", _) => self.out.push_str("~~"),
            ("code", _) if self.in_pre == 0 => self.out.push('`'),
            ("pre", false) => {
                self.newline();
                self.out.push_str("```\n");
                self.in_pre += 1;
            }
            ("pre", true) => {
                self.in_pre = self.in_pre.saturating_sub(1);
                self.newline();
                self.out.push_str("```\n");
            }
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", false) => {
                self.blank_line();
                let level = t.name[1..].parse::<usize>().unwrap_or(1);
                self.out.push_str(&"#".repeat(level));
                self.out.push(' ');
            }
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", true) => self.blank_line(),
            ("ul", false) => {
                self.newline();
                self.lists.push(false);
            }
            ("ol", false) => {
                self.newline();
                self.lists.push(true);
            }
            ("ul" | "ol", true) => {
                self.lists.pop();
                self.newline();
            }
            ("li", false) => {
                self.newline();
                let depth = self.lists.len().saturating_sub(1);
                self.out.push_str(&"   ".repeat(depth));
                self.out.push_str(if self.lists.last() == Some(&true) {
                    "1. "
                } else {
                    "- "
                });
            }
            ("a", false) => {
                self.links.push(t.attr("href").unwrap_or_default());
                self.out.push('[');
            }
            ("a", true) => {
                let href = self.links.pop().unwrap_or_default();
                self.out.push_str(&format!("]({href})"));
            }
            ("img", false) => {
                let src = t.attr("src").unwrap_or_default();
                self.out.push_str(&format!("[image: {src}]"));
                self.media += 1;
            }
            _ => {}
        }
    }

    fn finish(self) -> Converted {
        let mut lines: Vec<&str> = self.out.lines().map(str::trim_end).collect();
        while lines.last().is_some_and(|l| l.is_empty()) {
            lines.pop();
        }
        let mut markdown = String::new();
        let mut blank_run = 0;
        for line in lines.iter().skip_while(|l| l.trim().is_empty()) {
            if line.is_empty() {
                blank_run += 1;
                if blank_run > 1 {
                    continue;
                }
            } else {
                blank_run = 0;
            }
            markdown.push_str(line);
            markdown.push('\n');
        }
        let markdown = markdown.trim_end_matches('\n').to_string();
        Converted {
            markdown,
            media_replaced: self.media,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn md(html: &str) -> String {
        convert(html).markdown
    }

    #[test]
    fn line_breaks_and_divs_become_lines() {
        assert_eq!(md("a<br>b<br><br>c"), "a\nb\n\nc");
        assert_eq!(
            md("first<div>second</div><div><br></div><div>third</div>"),
            "first\nsecond\n\nthird"
        );
        assert_eq!(md("1. Pre<br>2. Comp"), "1. Pre\n2. Comp");
    }

    #[test]
    fn entities_are_decoded_and_nbsp_is_a_space() {
        assert_eq!(md("&lt;b&gt;&nbsp;x &amp; y"), "<b> x & y");
    }

    #[test]
    fn inline_formatting_becomes_markdown() {
        assert_eq!(
            md("<b>bold</b> <i>it</i> <code>$SHELL</code> <u>u</u>"),
            "**bold** *it* `$SHELL` u"
        );
        assert_eq!(
            md("<a href=\"https://x.org\">site</a>"),
            "[site](https://x.org)"
        );
    }

    #[test]
    fn existing_markdown_and_globs_are_kept_verbatim() {
        assert_eq!(
            md("Run `tr` on first_names.txt: ls [gpq]*"),
            "Run `tr` on first_names.txt: ls [gpq]*"
        );
    }

    #[test]
    fn media_becomes_placeholders() {
        let c = convert("<img src=\"diagram.png\"> and [sound:hi.mp3]");
        assert_eq!(c.markdown, "[image: diagram.png] and [sound: hi.mp3]");
        assert_eq!(c.media_replaced, 2);
    }

    #[test]
    fn lists_and_pre_blocks() {
        assert_eq!(md("<ul><li>a</li><li>b</li></ul>"), "- a\n- b");
        assert_eq!(md("<ol><li>a</li></ol>"), "1. a");
        assert_eq!(md("x<pre>ls -l\n  cd</pre>"), "x\n```\nls -l\n  cd\n```");
    }

    #[test]
    fn a_stray_less_than_survives() {
        assert_eq!(md("1 < 2 and a<b"), "1 < 2 and a<b");
    }
}
