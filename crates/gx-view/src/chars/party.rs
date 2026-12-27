//! `gx-view::chars::party`: the size of a seat's party (CR 700.8), read from
//! the committed `chars` and shared by the op path (`GET #PARTY`) and the
//! layer path.
//!
//! A creature fills one role among Cleric, Rogue, Warrior and Wizard (CR
//! 700.8a); one with several of those types fills whichever lets the party be
//! largest (CR 700.8b), so the size is the largest matching of creatures to
//! the four roles, 0 to 4 (CR 700.8c: four is a full party). A changeling has
//! all four types (CR 702.73a). Each creature folds into a 4-bit mask; the
//! sixteen mask counts give the matching with no allocation.
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md); module map row in
//! [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Facts, ch_flag, field, sig, sig_of, subtype};
use crate::ce::part::{Program, zone_bit};
use crate::derive::View;
use gx_state::zone;
use gx_state::zone::status as slot_status;

/// The party roles in mask order: bit 0 Cleric, 1 Rogue, 2 Warrior, 3 Wizard.
pub const ROLES: [&str; 4] = ["Cleric", "Rogue", "Warrior", "Wizard"];

/// A creature's card-type bit (02-signature bit order).
const CREATURE: u16 = 1 << 3;

/// The largest number of roles the creatures filled, 0 to 4, given how many
/// creatures hold each mask (`counts[m]`, `m` a 4-bit role mask; `counts[0]`
/// holds no role and is ignored) (CR 700.8a, 700.8b).
///
/// By deficiency (Hall): the matching is 4 less the most any set `s` of roles
/// exceeds the creatures that could fill one of them.
pub fn matching(counts: &[u16; 16]) -> u8 {
    let mut worst = 0u16;
    for s in 1..16usize {
        let near: u32 = counts
            .iter()
            .enumerate()
            .filter(|(m, _)| m & s != 0)
            .map(|(_, &c)| u32::from(c))
            .sum();
        worst = worst.max((s.count_ones() as u16).saturating_sub(near.min(4) as u16));
    }
    (4 - worst) as u8
}

/// The role mask of entry `e`: a changeling has every party type; else the
/// party types among its subtypes, read as the entry holds them now (CR 205.3,
/// 613.1d).
fn mask_of(prog: &dyn Program, e: &super::ChEntry) -> u8 {
    if e.flags & ch_flag::ALL_CREATURE_TYPES != 0 {
        return 0xF;
    }
    let mut m = 0u8;
    for id in subtype::of(prog, e) {
        if let Some(name) = prog.subtype_name(id).filter(|_| id != 0)
            && let Some(k) = ROLES.iter().position(|r| *r == name)
        {
            m |= 1 << k;
        }
    }
    m
}

/// The size of seat `seat`'s party (CR 700.8): the creatures it controls on
/// the battlefield, phased in, as their current characteristics give them; 0
/// for a seat that has left the game (CR 800.4a).
pub fn size(prog: &dyn Program, f: &Facts<'_>, v: &View<'_>, seat: u8) -> u8 {
    size_by(prog, f, seat, |si| super::get(v, si))
}

/// [`size`] with the characteristics `of` gives for a slot: a layer walk's, as it stands.
pub(super) fn size_by(
    prog: &dyn Program,
    f: &Facts<'_>,
    seat: u8,
    of: impl Fn(usize) -> Option<super::ChEntry>,
) -> u8 {
    if seat < 8 && f.left & (1u8 << seat) != 0 {
        return 0;
    }
    let mut counts = [0u16; 16];
    // Wrong rules the scenario crate turns on (docs/hld/16-scenarios.md).
    let greedy = gx_state::mutant::on("party-greedy-first-type");
    let any_owner = gx_state::mutant::on("party-reads-any-controller");
    let mut taken = 0u8;
    let bf = zone::segment(f.order, f.zones, f.index, zone::battlefield(f.n));
    for &si in bf {
        let si = usize::from(si);
        let Some(slot) = f.slots.get(si) else {
            continue;
        };
        if slot.status & slot_status::PHASED_OUT != 0 {
            continue;
        }
        let Some(w) = of(si) else {
            continue;
        };
        let s = sig_of(&w);
        if field(s, sig::ZONE, 8) as u8 != zone_bit::BATTLEFIELD
            || field(s, sig::TYPES, 16) as u16 & CREATURE == 0
            || (w.controller() != seat && !any_owner)
        {
            continue;
        }
        let mut m = mask_of(prog, &w);
        if greedy {
            // Each creature takes its lowest free role and never gives it up.
            let free = m & !taken;
            m = free.isolate_lowest_one();
            taken |= m;
        }
        if let Some(c) = counts.get_mut(usize::from(m)) {
            *c = c.saturating_add(1);
        }
    }
    if gx_state::mutant::on("party-counts-creatures") {
        let n: u16 = counts.iter().skip(1).sum();
        return n.min(4) as u8;
    }
    let full = matching(&counts);
    if gx_state::mutant::on("party-full-at-three") {
        return full.min(3);
    }
    full
}

#[cfg(test)]
mod tests {
    use super::matching;

    /// The best assignment of each creature (a mask) to a distinct role, by
    /// trying every choice of role (or none) for every creature.
    fn brute(masks: &[u8], at: usize, used: u8) -> u8 {
        let Some(&m) = masks.get(at) else {
            return used.count_ones() as u8;
        };
        let mut best = brute(masks, at + 1, used);
        for r in 0..4 {
            if m >> r & 1 != 0 && used >> r & 1 == 0 {
                best = best.max(brute(masks, at + 1, used | 1 << r));
            }
        }
        best
    }

    /// CR 700.8b: the matching equals the brute-force best over every multiset
    /// of up to five creatures drawn from the fifteen nonempty masks.
    #[test]
    fn matching_equals_brute_force_over_small_multisets() {
        let mut seen = 0u32;
        let mut masks = [0u8; 5];
        // Each digit of `code`, in base 16, is one creature's mask (0 none).
        for code in 0..16u32.pow(5) {
            let mut c = code;
            let mut counts = [0u16; 16];
            for m in masks.iter_mut() {
                *m = (c % 16) as u8;
                c /= 16;
                counts[usize::from(*m)] += 1;
            }
            counts[0] = 0;
            // A zero mask fills nothing: it adds no choice to the brute force.
            assert_eq!(matching(&counts), brute(&masks, 0, 0), "masks {masks:?}");
            seen += 1;
        }
        assert_eq!(seen, 16u32.pow(5));
    }

    /// CR 700.8a-c: two of one type are one; a creature with two types and one
    /// with the first of them are two, whichever is listed first; four fill it.
    #[test]
    fn named_shapes() {
        let mut c = [0u16; 16];
        c[0b0001] = 2;
        assert_eq!(matching(&c), 1);
        let mut c = [0u16; 16];
        c[0b0011] = 1;
        c[0b0001] = 1;
        assert_eq!(matching(&c), 2);
        let mut c = [0u16; 16];
        c[0b1111] = 1;
        c[0b0001] = 1;
        c[0b0010] = 1;
        c[0b0100] = 1;
        assert_eq!(matching(&c), 4);
        assert_eq!(matching(&[0; 16]), 0);
    }
}
