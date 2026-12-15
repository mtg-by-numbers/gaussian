//! A digest of the cards a run plays, so a result says which decks it measured.
//!
//! The digest hashes each deck's effective list (stand-ins applied, the
//! commander included) by the cards' stable keys, not by the program's dense
//! card numbers, which move when any card of any deck changes. Two runs with
//! the same digest played the same cards in the same decks.
//!
//! Design: [15-everything-in.md](../../../../docs/hld/15-everything-in.md) ("Stand-in stamp").

use super::game::Tables;

/// FNV-1a 64 over `<deck>\t<key>\t<count>\n` for every distinct card of each
/// deck's list (the commander as `c`, the library by key order), decks in seat
/// order.
pub fn digest(t: &Tables) -> u64 {
    let decks: Vec<(i32, Vec<i32>)> = (0..t.seats)
        .map(|s| {
            (
                t.facts.key(t.commanders[s]),
                t.decks[s].iter().map(|&c| t.facts.key(c)).collect(),
            )
        })
        .collect();
    of_keys(&decks)
}

/// [`digest`] over each deck's commander key and library keys.
pub fn of_keys(decks: &[(i32, Vec<i32>)]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |s: &str| {
        for b in s.bytes() {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    };
    for (s, (commander, library)) in decks.iter().enumerate() {
        eat(&format!("{s}\tc\t{commander:08x}\t1\n"));
        let mut keys = library.clone();
        keys.sort_unstable();
        let mut i = 0;
        while i < keys.len() {
            let n = keys[i..].iter().take_while(|&&k| k == keys[i]).count();
            eat(&format!("{s}\t{:08x}\t{n}\n", keys[i]));
            i += n;
        }
    }
    h
}

#[cfg(test)]
mod tests {
    use super::of_keys;

    fn base() -> Vec<(i32, Vec<i32>)> {
        vec![(9, vec![1, 2, 2, 3]), (8, vec![4, 5])]
    }

    #[test]
    fn library_order_does_not_change_the_digest() {
        let mut b = base();
        b[0].1 = vec![3, 2, 1, 2];
        assert_eq!(of_keys(&b), of_keys(&base()));
    }

    #[test]
    fn replacing_one_line_changes_the_digest() {
        let mut b = base();
        b[1].1[1] = 6;
        assert_ne!(of_keys(&b), of_keys(&base()));
        let mut c = base();
        c[0].0 = 7;
        assert_ne!(of_keys(&c), of_keys(&base()));
    }

    #[test]
    fn the_count_and_the_deck_a_card_sits_in_matter() {
        let mut b = base();
        b[0].1 = vec![1, 2, 3, 3];
        assert_ne!(of_keys(&b), of_keys(&base()));
        let swapped = vec![base()[1].clone(), base()[0].clone()];
        assert_ne!(of_keys(&swapped), of_keys(&base()));
    }

    #[test]
    fn the_fixed_decks_digest_is_stable_and_not_the_empty_one() {
        let Ok(t) = super::super::game::fixed() else {
            return; // no card release linked: the data test skips
        };
        let again = super::super::game::fixed().expect("fixed decks");
        assert_eq!(super::digest(&t), super::digest(&again));
        assert_ne!(super::digest(&t), of_keys(&[]));
    }
}
