//! What a URL's query says: which Cards are chosen, and how far a Practice of
//! them has got. A Practice lives entirely in its URL.

use temper_core::{CardFilter, DeckId};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    pub text: String,
    pub tags: Vec<String>,
}

impl Selection {
    pub fn parse(query: &str) -> Self {
        let mut s = Self::default();
        for (key, value) in form_urlencoded::parse(query.as_bytes()) {
            match &*key {
                "q" => s.text = value.trim().to_string(),
                "tag" if !value.is_empty() && !s.tags.iter().any(|t| *t == value) => {
                    s.tags.push(value.into_owned());
                }
                _ => {}
            }
        }
        s
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.tags.is_empty()
    }

    pub fn filter(&self) -> CardFilter {
        CardFilter {
            text: self.text.clone(),
            tags: self.tags.clone(),
        }
    }

    /// The same selection with `tag` added, or removed if it's already there.
    pub fn toggled(&self, tag: &str) -> Self {
        let mut s = self.clone();
        if s.tags.iter().any(|t| t == tag) {
            s.tags.retain(|t| t != tag);
        } else {
            s.tags.push(tag.to_string());
        }
        s
    }

    pub fn deck_url(&self, deck: DeckId) -> String {
        let mut query = form_urlencoded::Serializer::new(String::new());
        self.write(&mut query);
        let query = query.finish();
        if query.is_empty() {
            format!("/decks/{deck}")
        } else {
            format!("/decks/{deck}?{query}")
        }
    }

    fn write(&self, query: &mut form_urlencoded::Serializer<'_, String>) {
        if !self.text.is_empty() {
            query.append_pair("q", &self.text);
        }
        for tag in &self.tags {
            query.append_pair("tag", tag);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PracticeUrl {
    pub deck: DeckId,
    pub selection: Selection,
    /// Shuffles the Cards; without one they're in the Deck's order.
    pub seed: Option<u32>,
    /// How many Cards have been passed.
    pub at: usize,
}

impl PracticeUrl {
    /// `None` if the query doesn't name a Deck.
    pub fn parse(query: &str) -> Option<Self> {
        let (mut deck, mut seed, mut at) = (None, None, 0);
        for (key, value) in form_urlencoded::parse(query.as_bytes()) {
            match &*key {
                "deck" => deck = value.parse().ok(),
                "seed" => seed = value.parse().ok(),
                "at" => at = value.parse().unwrap_or(0),
                _ => {}
            }
        }
        Some(Self {
            deck: deck?,
            selection: Selection::parse(query),
            seed,
            at,
        })
    }

    pub fn at(&self, at: usize) -> Self {
        Self { at, ..self.clone() }
    }

    /// A Practice of the same Cards from the start, in another order.
    pub fn restarted(&self, seed: Option<u32>) -> Self {
        Self {
            seed,
            at: 0,
            ..self.clone()
        }
    }

    pub fn url(&self) -> String {
        format!("/practice?{}", self.query())
    }

    pub fn query(&self) -> String {
        let mut query = form_urlencoded::Serializer::new(String::new());
        query.append_pair("deck", &self.deck.to_string());
        self.selection.write(&mut query);
        if let Some(seed) = self.seed {
            query.append_pair("seed", &seed.to_string());
        }
        if self.at > 0 {
            query.append_pair("at", &self.at.to_string());
        }
        query.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_practice_survives_its_url() {
        let practice = PracticeUrl {
            deck: 3,
            selection: Selection {
                text: "a & b=ü".into(),
                tags: vec!["c++".into(), "50%".into()],
            },
            seed: Some(8812),
            at: 14,
        };
        let url = practice.url();
        let query = url.strip_prefix("/practice?").unwrap();
        assert_eq!(PracticeUrl::parse(query), Some(practice));
    }

    #[test]
    fn nonsense_numbers_fall_back_to_the_start() {
        let p = PracticeUrl::parse("deck=3&seed=x&at=-1").unwrap();
        assert_eq!((p.seed, p.at), (None, 0));
        assert_eq!(PracticeUrl::parse("deck=x"), None);
        assert_eq!(PracticeUrl::parse(""), None);
    }

    #[test]
    fn toggling_a_tag_twice_changes_nothing() {
        let s = Selection::parse("q=hi&tag=rust");
        assert_eq!(s.toggled("web").tags, ["rust", "web"]);
        assert_eq!(s.toggled("web").toggled("web"), s);
        assert_eq!(s.toggled("rust").deck_url(1), "/decks/1?q=hi");
    }
}
