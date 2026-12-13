//! The offered-source set at a payment window (D13, XPAY5; design
//! `xpar-payment-design-1204.md` §2 option (c), §6).
//!
//! Following the leader checks that the follower *accepts* the leader's
//! payment. It does not check that the two engines agree on *which other*
//! sources could have paid: a source wrongly offered (a summoning-sick
//! creature's `{T}` ability, CR 302.6; mana whose restriction forbids this
//! spell, CR 106.6) or wrongly withheld only shows up when some leader happens
//! to pick it. So each side computes, at the window's first pose, the sorted
//! set of `(ref, mana type)` it offers, the leader writes its own into the `M`
//! record's optional `offer=` trailer (`canon_follow.rs`), and the follower
//! compares the two.
//!
//! **Report-only.** A mismatch is a statistic (`pay_offer_diff`) and one
//! `<trace>.offer.tsv` line. It is never an `X`, never a class and never stops
//! a game: one engine's set is a policy surface the rules do not fix, and the
//! design's gate rule keeps a new check report-only for a week before it
//! becomes a class.
//!
//! The usability filter is CR 106.6's: a source contributes only the mana
//! types the locked cost can spend. gaussian counts an ability as making the
//! types its `ADD_MANA` words name ([`may_add`]); an ability whose yield is not
//! settled before it runs (a register amount, a branch) counts as making any
//! type the cost can use, so the set is never short of a source it really
//! offers.

use core::fmt::Write as _;

use gx_core::control::Decision;
use gx_core::legal::operand::{Action, decode};
use gx_state::event::mana as unit;
use gx_view::ce::part::Program;

use super::CanonSession;
use super::mana::may_add;

/// The mana types a pool group counts, in `WUBRGC` order (CR 106.1).
const TYPES: usize = unit::TYPES;

/// The type letters a set entry spells, in the same order.
const LETTERS: &[u8; TYPES] = b"WUBRGC";

/// One source the window offers, with the one mana type this entry names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Offer {
    /// The source's canonical object ref.
    pub(crate) obj: u16,
    /// The mana type's index in `WUBRGC` order.
    pub(crate) ty: u8,
}

/// The mana types a locked cost can spend, as a bitmask: a typed pip of the
/// cost, or every type when it holds a generic pip (CR 106.6, 107.4b).
pub(crate) fn usable(pips: Option<[u8; 8]>) -> u8 {
    let Some(pips) = pips else {
        return (1 << TYPES) - 1;
    };
    if pips[7] != 0 {
        return (1 << TYPES) - 1;
    }
    let mut mask = 0u8;
    for (t, &n) in pips[..TYPES].iter().enumerate() {
        if n != 0 {
            mask |= 1 << t;
        }
    }
    mask
}

/// The set as the `offer` trailer spells it: `RRRR:t,…` sorted, `-` when
/// empty. The caller passes an already sorted, deduplicated slice.
pub(crate) fn set_text(set: &[Offer]) -> String {
    let mut out = String::with_capacity(set.len() * 7 + 1);
    set_text_into(set, &mut out);
    out
}

/// [`set_text`] written into `out` (cleared first), so a caller that keeps the
/// string pays no allocation once it has grown.
pub(crate) fn set_text_into(set: &[Offer], out: &mut String) {
    out.clear();
    if set.is_empty() {
        out.push('-');
        return;
    }
    for (i, o) in set.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let ty = LETTERS
            .get(usize::from(o.ty))
            .map_or('?', |&b| char::from(b));
        let _ = write!(out, "{:04x}:{ty}", o.obj);
    }
}

/// Parses an `offer` value the trace grammar already accepted. An entry the
/// grammar let through but this cannot read is skipped: the set is report
/// data, never a reason to stop a game.
pub(crate) fn parse_set(text: &str) -> Vec<Offer> {
    if text == "-" {
        return Vec::new();
    }
    let mut out = Vec::new();
    for entry in text.split(',') {
        let Some((obj, ty)) = entry.split_once(':') else {
            continue;
        };
        if obj.len() != 4 {
            continue;
        }
        let Ok(obj) = u16::from_str_radix(obj, 16) else {
            continue;
        };
        let Some(t) = LETTERS.iter().position(|&b| ty.as_bytes() == [b]) else {
            continue;
        };
        out.push(Offer { obj, ty: t as u8 });
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// What one side offers that the other does not: `(leader-only,
/// follower-only)`, each as an `offer` value.
pub(crate) fn diff(follower: &[Offer], leader: &[Offer]) -> (String, String) {
    let only_leader: Vec<Offer> = leader
        .iter()
        .copied()
        .filter(|o| follower.binary_search(o).is_err())
        .collect();
    let only_follower: Vec<Offer> = follower
        .iter()
        .copied()
        .filter(|o| leader.binary_search(o).is_err())
        .collect();
    (set_text(&only_leader), set_text(&only_follower))
}

impl<P: Program> CanonSession<'_, P> {
    /// The sorted `(ref, mana type)` set this window offers, filtered by the
    /// types the locked cost can use (CR 106.6). Every offered `Action::Mana`
    /// is one source: a source the engine withheld (summoning sickness, CR
    /// 302.6; a tapped permanent) is not in `codes` and so not in the set.
    pub(super) fn offer_fill(&mut self, d: &Decision, codes: &[u32], out: &mut Vec<Offer>) {
        out.clear();
        let usable = usable(self.locked_pips(d));
        if usable == 0 {
            return;
        }
        for &c in codes {
            let Action::Mana { slot, ability } = decode(c) else {
                continue;
            };
            let Some((card, face, _)) = self.slot_ability_face(slot) else {
                continue;
            };
            let Some(obj) = self.refs.ref_of(self.g, slot) else {
                continue;
            };
            let mut mask = self
                .book
                .ability(card, face, ability)
                .map_or(0, |ab| may_add(&ab));
            if mask == 0 {
                // The yield is not settled before the ability runs: any type
                // the cost can use, never "no source at all".
                mask = (1 << TYPES) - 1;
            }
            mask &= usable;
            for t in 0..TYPES {
                if mask & (1 << t) != 0 {
                    out.push(Offer { obj, ty: t as u8 });
                }
            }
        }
        out.sort_unstable();
        out.dedup();
    }

    /// The window's set as the `offer` trailer spells it, into `text`, with
    /// `set` as the scratch the set is built in (both are the pay log's own).
    pub(super) fn offer_text_into(
        &mut self,
        d: &Decision,
        codes: &[u32],
        set: &mut Vec<Offer>,
        text: &mut String,
    ) {
        self.offer_fill(d, codes, set);
        set_text_into(set, text);
    }
}

#[cfg(test)]
#[path = "canon_offer_tests.rs"]
mod tests;
