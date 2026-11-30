//! Tag rules: Tags ignore case, contain no whitespace, and are shared across
//! the whole Collection.

use crate::TagUsage;

/// The case-insensitive identity of a Tag.
pub fn tag_key(tag: &str) -> String {
    tag.to_lowercase()
}

/// Splits typed text into Tags. Whitespace and commas separate Tags; duplicates
/// (ignoring case) are dropped, keeping the first spelling.
pub fn parse_tags(input: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in input.split(|c: char| c.is_whitespace() || c == ',') {
        if raw.is_empty() {
            continue;
        }
        if !out.iter().any(|t| tag_key(t) == tag_key(raw)) {
            out.push(raw.to_string());
        }
    }
    out
}

/// Tags whose name starts with `typed` come first, then those that merely
/// contain it; within each group the most used come first. Tags already in
/// `exclude` are left out.
pub fn suggest<'a>(
    all: &'a [TagUsage],
    typed: &str,
    exclude: &[String],
    limit: usize,
) -> Vec<&'a TagUsage> {
    let typed = tag_key(typed.trim());
    if typed.is_empty() {
        return Vec::new();
    }
    let excluded = |t: &TagUsage| exclude.iter().any(|e| tag_key(e) == tag_key(&t.name));
    let mut prefix: Vec<&TagUsage> = Vec::new();
    let mut contains: Vec<&TagUsage> = Vec::new();
    for t in all.iter().filter(|t| !excluded(t)) {
        let key = tag_key(&t.name);
        if key.starts_with(&typed) {
            prefix.push(t);
        } else if key.contains(&typed) {
            contains.push(t);
        }
    }
    // `all` is already ordered by usage, and the sorts below are stable.
    prefix.sort_by_key(|t| std::cmp::Reverse(t.count));
    contains.sort_by_key(|t| std::cmp::Reverse(t.count));
    prefix.into_iter().chain(contains).take(limit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(name: &str, count: usize) -> TagUsage {
        TagUsage {
            name: name.into(),
            count,
        }
    }

    #[test]
    fn parse_splits_on_whitespace_and_commas_and_dedupes_ignoring_case() {
        assert_eq!(
            parse_tags(" linux, Shell  shell lpic-1 "),
            vec!["linux", "Shell", "lpic-1"]
        );
    }

    #[test]
    fn suggestions_prefer_prefix_matches_then_usage() {
        let all = vec![
            usage("shell", 77),
            usage("linux", 78),
            usage("lpic-1", 28),
            usage("udev-linux", 1),
        ];
        let got: Vec<_> = suggest(&all, "li", &[], 10)
            .into_iter()
            .map(|t| t.name.as_str())
            .collect();
        assert_eq!(got, vec!["linux", "udev-linux"]);
        let got: Vec<_> = suggest(&all, "L", &["Linux".into()], 10)
            .into_iter()
            .map(|t| t.name.as_str())
            .collect();
        assert_eq!(got, vec!["lpic-1", "shell", "udev-linux"]);
    }
}
