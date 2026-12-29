//! `gx-core::mana::any`: mana that is spent as though it were mana of any colour or type (CR 609.4b).
//!
//! What a payment's `admit` says of the mana that pays it: which restricted mana may
//! ([`super::admits`]), and with one of the two bits here, as what any mana pays. They are the bits of
//! two classes that no mana has: 0, which every payment admits, and 56, mana for land spells alone (a
//! land is never cast, CR 305.9). So whoever is told a total and its `admit` is told this too, and the
//! total stays as it was determined (CR 601.2f).
//!
//! Only mana is spent like that. A permanent tapped for convoke pays for a symbol of its own colour or
//! for generic mana, and one tapped for improvise or a card exiled with delve for generic mana, whatever
//! a rule says of mana (CR 702.51a, 702.66a, 702.126a). So [`eased`] first takes off as many symbols as
//! the taps can pay, each for what it can be, and only what is left is paid for by any mana.
//!
//! Cost: absent, one test of `admit` in a payment that needs a matching. Present, a matching of the taps.
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::spell::{GENERIC, Pips};
use gx_state::event::mana;

use super::flex::{Flex, TAP, TYPE_BITS};
use super::multi::GEN_ONLY;
use super::{G_GENERIC, GROUPS, Match, NODES, Supply, coupled, pip_of};
use crate::cost::{PipCost, WidePips};

/// The bit of `admit` with which any mana pays as mana of any colour.
pub(crate) const COLOUR: u128 = 1;
/// The bit with which it pays as mana of any type, colourless mana too.
pub(crate) const TYPE: u128 = 1 << 56;

/// Every class of mana, each spent as what it is.
pub(crate) const BARE: u128 = !(COLOUR | TYPE);

/// Whether `admit` lets mana pay as though it were other mana (CR 609.4b).
#[inline(always)]
pub(crate) fn any(admit: u128) -> bool {
    admit & !BARE != 0
}

/// How many of the lanes `W U B R G C` any mana pays under `admit`: {C} is no colour (CR 107.4c).
fn lanes(admit: u128) -> usize {
    match (admit & TYPE != 0, admit & COLOUR != 0) {
        (true, _) => mana::TYPES,
        (_, true) => mana::TYPES - 1,
        _ => 0,
    }
}

/// The types that a unit of `key` with the types `mask` pays for under `admit`: any that it reaches,
/// when it may pay generic mana. The judges of a payment ask unit by unit.
#[inline]
pub(crate) fn types(admit: u128, key: u16, mask: u8) -> u8 {
    if any(admit) && mana::attr(key) & mana::GENERIC != 0 {
        mask | ((1u8 << lanes(admit)) - 1)
    } else {
        mask
    }
}

/// `total` as mana alone pays it, and the `admit` for that: what any mana pays for is generic. The
/// symbols {S} stay, they ask for a snow source (CR 107.4h).
#[cold]
pub(crate) fn plain(total: &impl PipCost, admit: u128) -> (WidePips, u128) {
    let mut t = total.wide();
    for p in t.typed.iter_mut().take(lanes(admit)) {
        t.generic = t.generic.saturating_add(u16::from(core::mem::take(p)));
    }
    (t, admit & BARE)
}

/// [`super::owed`] under such an `admit`: what mana does not pay, generic mana before the symbols.
#[cold]
pub(super) fn owed(cells: &[u32; mana::CELLS], pips: &Pips, admit: u128) -> Pips {
    let (t, bare) = plain(pips, admit);
    let mut out = super::owed(cells, &t.saturating_pips(), bare);
    let (all, given) = (out[GENERIC], pips[GENERIC]);
    let mut left = all.saturating_sub(given);
    out[GENERIC] = all.min(given);
    for (o, p) in out.iter_mut().zip(pips).take(lanes(admit)) {
        let n = left.min(*p);
        (*o, left) = (*o + n, left - n);
    }
    out
}

/// A supply and a total under such an `admit` as a supply of mana alone and what is left for it: the
/// most symbols that taps can pay are paid by them, as any mana pays for each of the others.
#[cold]
#[inline(never)]
pub(super) fn eased(s: &Supply, total: &impl PipCost, admit: u128) -> (Supply, WidePips, u128) {
    let (mut mana, mut t) = (*s, total.wide());
    // Engine point (CR 702.51a, 702.66a, 702.126a): wrong, help pays for what any mana pays for.
    if !help_pays_any() {
        let (taps, only) = taps(&mut mana);
        t.generic = t.generic.saturating_sub(only);
        let mut m = Match::<NODES>::of_supply(&taps, 0);
        for g in 0..GROUPS {
            let pip = pip_of(g);
            let mut paid = 0;
            while paid < t.count(pip) && m.augment(g) {
                paid += 1;
            }
            match t.typed.get_mut(pip) {
                Some(p) if g != G_GENERIC => *p -= paid as u8,
                _ => t.generic -= paid,
            }
        }
    }
    let (t, bare) = plain(&t, admit);
    (mana, t, bare)
}

/// Takes the tap-pay units out of `s`: those that pay for a colour too, and how many pay for generic
/// mana alone. A source of which one tap is either mana or such a unit stays: mana pays for as much.
fn taps(s: &mut Supply) -> (Supply, u16) {
    let mut out = Supply::of([0; mana::CELLS]);
    let mut only = 0u16;
    let f = core::mem::replace(&mut s.flex, Flex::NONE);
    let n = usize::from(f.len);
    for ((&k, &m), &c) in f.keys.iter().zip(&f.masks).zip(&f.counts).take(n) {
        let to = if m & TAP == 0 {
            &mut s.flex
        } else {
            &mut out.flex
        };
        to.put(k, m & TYPE_BITS, c);
    }
    let m = &mut s.multi;
    let of = m
        .count
        .iter_mut()
        .zip(&m.n_alts)
        .zip(&m.alt_key)
        .zip(&m.alt_mask);
    for (((c, &alts), key), mask) in of.take(usize::from(m.len)) {
        if alts != 1 || !coupled::is_tap_pay(key[0]) {
            continue;
        }
        let c = core::mem::take(c);
        if mask[0] == GEN_ONLY {
            only += u16::from(c);
        } else {
            out.flex.put(key[0], mask[0] & TYPE_BITS, c);
        }
    }
    (out, only)
}

/// What is left of `total` for mana and taps once `n` units that pay for generic mana alone (a card
/// exiled with delve, a colourless creature or an artifact tapped) paid all they can (CR 702.51a, 702.66a,
/// 702.126a): never for a symbol that only `admit` lets any mana pay for.
#[inline]
pub(crate) fn helped(total: &impl PipCost, n: u8, admit: u128) -> WidePips {
    let mut t = total.wide();
    // Engine point (CR 702.66a): wrong, as in [`eased`].
    if n != 0 && any(admit) && help_pays_any() {
        t = plain(&t, admit).0;
    }
    t.generic = t.generic.saturating_sub(u16::from(n));
    t
}

/// Engine point (CR 702.51a, 702.66a, 702.126a): wrong, what helps to pay is spent like mana of any type.
#[inline(always)]
fn help_pays_any() -> bool {
    gx_state::mutant::on("help-pays-a-coloured-symbol")
}
