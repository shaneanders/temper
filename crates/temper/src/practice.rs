//! Practice: an ungraded pass through a set of Cards, showing each Front and
//! then revealing its Back.

use temper_core::CardId;

#[derive(Debug, Clone)]
pub struct Practice {
    cards: Vec<CardId>,
    order: Vec<CardId>,
    pos: usize,
    revealed: bool,
    shuffled: bool,
}

impl Practice {
    pub fn new(cards: Vec<CardId>, shuffled: bool) -> Self {
        let mut p = Self {
            order: cards.clone(),
            cards,
            pos: 0,
            revealed: false,
            shuffled: false,
        };
        p.set_shuffled(shuffled);
        p
    }

    pub fn current(&self) -> Option<CardId> {
        self.order.get(self.pos).copied()
    }

    pub fn revealed(&self) -> bool {
        self.revealed
    }

    pub fn shuffled(&self) -> bool {
        self.shuffled
    }

    pub fn finished(&self) -> bool {
        self.pos >= self.order.len()
    }

    /// 1-based position and total, for "3 / 16".
    pub fn progress(&self) -> (usize, usize) {
        ((self.pos + 1).min(self.order.len()), self.order.len())
    }

    /// Reveals the Back, or moves on to the next Card if it's already shown.
    pub fn advance(&mut self) {
        if self.finished() {
            return;
        }
        if self.revealed {
            self.pos += 1;
            self.revealed = false;
        } else {
            self.revealed = true;
        }
    }

    pub fn next(&mut self) {
        if !self.finished() {
            self.pos += 1;
            self.revealed = false;
        }
    }

    pub fn previous(&mut self) {
        if self.pos > 0 {
            self.pos -= 1;
            self.revealed = false;
        }
    }

    /// Changes the order and starts again from the first Card.
    pub fn set_shuffled(&mut self, shuffled: bool) {
        self.shuffled = shuffled;
        self.order = self.cards.clone();
        if shuffled {
            fastrand::shuffle(&mut self.order);
        }
        self.restart();
    }

    pub fn restart(&mut self) {
        self.pos = 0;
        self.revealed = false;
    }

    /// Drops a Card that no longer exists.
    pub fn forget(&mut self, card: CardId) {
        self.cards.retain(|c| *c != card);
        if let Some(i) = self.order.iter().position(|c| *c == card) {
            self.order.remove(i);
            if i < self.pos {
                self.pos -= 1;
            }
            self.revealed = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space_reveals_then_moves_on() {
        let mut p = Practice::new(vec![1, 2], false);
        assert_eq!((p.current(), p.revealed()), (Some(1), false));
        p.advance();
        assert_eq!((p.current(), p.revealed()), (Some(1), true));
        p.advance();
        assert_eq!(
            (p.current(), p.revealed(), p.progress()),
            (Some(2), false, (2, 2))
        );
        p.advance();
        p.advance();
        assert!(p.finished());
        p.previous();
        assert_eq!(p.current(), Some(2));
    }

    #[test]
    fn shuffling_keeps_every_card_and_restarts() {
        let mut p = Practice::new((1..=50).collect(), false);
        p.next();
        p.set_shuffled(true);
        assert_eq!(p.progress(), (1, 50));
        let mut seen = p.order.clone();
        seen.sort();
        assert_eq!(seen, (1..=50).collect::<Vec<_>>());
    }

    #[test]
    fn forgetting_a_card_keeps_the_position() {
        let mut p = Practice::new(vec![1, 2, 3], false);
        p.next();
        p.forget(1);
        assert_eq!(p.current(), Some(2));
    }
}
