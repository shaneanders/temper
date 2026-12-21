//! The order of a Practice: an ungraded pass through a set of Cards.

use crate::CardId;

/// The order to show `cards` in: as given, or shuffled by `seed`.
///
/// The same Cards and seed always give the same order, so a Practice can be
/// rebuilt from its seed alone. Each Card's place comes from its own id, so
/// adding or deleting one leaves the others in the same order.
pub fn order(cards: &[CardId], seed: Option<u32>) -> Vec<CardId> {
    let mut order = cards.to_vec();
    if let Some(seed) = seed {
        order.sort_by_cached_key(|id| (scramble(seed, *id), *id));
    }
    order
}

/// SplitMix64's finaliser, written out so that an update to a random number
/// crate can't reorder a Practice that's under way.
fn scramble(seed: u32, id: CardId) -> u64 {
    let mut z = (id as u64).wrapping_add(u64::from(seed).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_seed_the_order_is_kept() {
        assert_eq!(order(&[3, 1, 2], None), [3, 1, 2]);
    }

    #[test]
    fn a_seed_shuffles_repeatably_and_keeps_every_card() {
        let cards: Vec<CardId> = (1..=50).collect();
        let first = order(&cards, Some(7));
        assert_eq!(first, order(&cards, Some(7)));
        assert_ne!(first, cards);
        assert_ne!(first, order(&cards, Some(8)));
        let mut sorted = first;
        sorted.sort();
        assert_eq!(sorted, cards);
    }

    #[test]
    fn deleting_a_card_keeps_the_rest_in_order() {
        let cards: Vec<CardId> = (1..=50).collect();
        let mut expected = order(&cards, Some(7));
        expected.retain(|id| *id != 20);
        let fewer: Vec<CardId> = cards.into_iter().filter(|id| *id != 20).collect();
        assert_eq!(order(&fewer, Some(7)), expected);
    }
}
