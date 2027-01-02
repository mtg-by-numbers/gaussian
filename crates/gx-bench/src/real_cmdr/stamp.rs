//! What a run's output header says about its stand-ins
//! ([`super::standins`]): [`PICKER_VERSION`], the count per deck, whether a
//! commander was stood in and a digest of the Oracle id pairs. `gx-run
//! pair`, the `play` runner and `gx-bench --decks` write it.
//!
//! Design: [15-everything-in.md](../../../../docs/hld/15-everything-in.md) ("Stand-in stamp").

use super::standins::{Pair, StoodIn};

/// The version of the rule [`super::standins::stand_in`] picks by. Bumped
/// whenever the same list and release could get a different stand-in, so a
/// run's [`Stamp`] says which rule built its decks.
pub const PICKER_VERSION: u32 = 3;

/// What a run's output header says about its stand-ins: always written, a
/// run with none reads zeros (count 0, no commander, digest 0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stamp {
    /// [`PICKER_VERSION`].
    pub picker: u32,
    /// Stand-ins per deck, in the run's deck order.
    pub per_deck: Vec<usize>,
    /// A commander was stood in, per deck.
    pub commander: Vec<bool>,
    /// FNV-1a 64 over `<deck>\t<blocked>\t<stand-in>\n` for every pair in
    /// deck order (Oracle ids only); 0 when there is no pair.
    pub digest: u64,
}

impl Stamp {
    /// The stamp of `decks` decks with no stand-ins.
    pub fn none(decks: usize) -> Stamp {
        Stamp::of(&vec![None; decks])
    }

    /// The stamp of a run's decks in order; `None` for a deck not stood in.
    pub fn of(decks: &[Option<&StoodIn>]) -> Stamp {
        fn pairs<'a>(d: &Option<&'a StoodIn>) -> &'a [Pair] {
            d.map_or(&[], |s| s.pairs.as_slice())
        }
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut any = false;
        for (k, d) in decks.iter().enumerate() {
            for p in pairs(d) {
                any = true;
                for b in format!("{k}\t{}\t{}\n", p.blocked, p.stand_in).bytes() {
                    h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
                }
            }
        }
        Stamp {
            picker: PICKER_VERSION,
            per_deck: decks.iter().map(|d| pairs(d).len()).collect(),
            commander: decks
                .iter()
                .map(|d| d.is_some_and(|s| s.commander))
                .collect(),
            digest: if any { h } else { 0 },
        }
    }

    /// The stamp as one JSON object: `{"picker": 3, "per_deck": [..],
    /// "commander": [..], "digest": "<16 hex>"}`.
    pub fn json(&self) -> String {
        let list = |v: Vec<String>| v.join(", ");
        format!(
            "{{\"picker\": {}, \"per_deck\": [{}], \"commander\": [{}], \"digest\": \"{:016x}\"}}",
            self.picker,
            list(self.per_deck.iter().map(usize::to_string).collect()),
            list(self.commander.iter().map(bool::to_string).collect()),
            self.digest
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{PICKER_VERSION, Pair, Stamp, StoodIn};

    fn stood(pairs: &[(&str, &str)], commander: bool) -> StoodIn {
        StoodIn {
            pairs: pairs
                .iter()
                .map(|&(b, s)| Pair {
                    blocked: b.to_owned(),
                    stand_in: s.to_owned(),
                    primary: "creature",
                })
                .collect(),
            commander,
            ..StoodIn::default()
        }
    }

    #[test]
    fn no_stand_ins_stamp_zeros() {
        let none = Stamp::none(4);
        assert_eq!(
            none,
            Stamp::of(&[None, Some(&stood(&[], false)), None, None])
        );
        assert_eq!(
            none.json(),
            format!(
                "{{\"picker\": {PICKER_VERSION}, \"per_deck\": [0, 0, 0, 0], \"commander\": [false, false, false, false], \"digest\": \"0000000000000000\"}}"
            )
        );
    }

    #[test]
    fn stamp_counts_and_digests_the_id_pairs() {
        let a = stood(&[("id-a", "id-x"), ("id-b", "id-y")], true);
        let b = stood(&[("id-c", "id-z")], false);
        let s = Stamp::of(&[Some(&a), None, Some(&b)]);
        assert_eq!(s.per_deck, [2, 0, 1]);
        assert_eq!(s.commander, [true, false, false]);
        assert_ne!(s.digest, 0);
        assert_eq!(s, Stamp::of(&[Some(&a), None, Some(&b)]), "deterministic");
        // The digest is over the pairs and their deck: another pair, or the
        // same pairs in another deck, reads differently.
        let c = stood(&[("id-c", "id-w")], false);
        assert_ne!(s.digest, Stamp::of(&[Some(&a), None, Some(&c)]).digest);
        assert_ne!(s.digest, Stamp::of(&[Some(&a), Some(&b), None]).digest);
        assert_eq!(s.json().matches("\"digest\": \"").count(), 1);
    }
}
