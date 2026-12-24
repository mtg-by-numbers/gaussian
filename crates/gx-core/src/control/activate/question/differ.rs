//! `gx-core::control::activate::question::differ`: a mana ability that adds two or three mana of
//! different colours (CR 106.1a, 106.1b), as the payment judge holds it.
//!
//! The colours are chosen when the ability resolves, so each set of them is a way to use it. A use of
//! the judge adds fixed units and units of any type of one mask, each unit on its own: two units of
//! one mask could both be one colour. So the sets are split by all their colours but the last in the
//! order of the colours: those are fixed units, and the last is one unit of any colour after them. No
//! set is in two of these ways, none is left out, and no way holds one colour twice.
//!
//! They are uses of one source with one tag, which only its `{T}`, or its leaving, keeps from being
//! used together (CR 602.5b): an ability with neither is not read.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::spell::Ability;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::costs::removes_self;
use super::super::potential::each::different;
use super::super::{Ctx, GameStore};
use crate::judge::Yield;
use crate::mana;

/// The ways of three colours, the most there are: the pairs of colours with one after them.
pub(super) const WAYS: usize = 6;

/// The ways to use `ab` of the object in `slot`, and how many; `None` where it adds no mana of
/// different colours, or could be used in two of them.
pub(super) fn ways<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
) -> Option<([Yield; WAYS], usize)> {
    // Engine point (wrong): such an ability adds an amount nobody knows.
    if !(ab.tap || removes_self(ab)) || gx_state::mutant::on("judge-different-colours-unread") {
        return None;
    }
    let (key, n) = different(ab, mana::slot_is_snow(&*cx.d, slot))?;
    let (class, attr) = (unit::class(key), unit::attr(key));
    let word = |ty: u8| unit::word(unit::key(class, ty, attr), 1);
    let (mut out, mut k) = ([Yield::default(); WAYS], 0);
    // The colours are types 0 to 4, `COLOURS` of them.
    for a in 0..COLOURS {
        for b in a + 1..COLOURS {
            // With two colours `a` is fixed alone, once.
            let (words, last) = match n {
                2 if b == a + 1 => ([word(a), 0], a),
                3 if b + 1 < COLOURS => ([word(a), word(b)], b),
                _ => continue,
            };
            let mut mask = (1u8 << COLOURS) - (2 << last);
            // Engine point (wrong): the last unit can be a colour that is there already.
            if gx_state::mutant::on("judge-different-colours-can-be-one") {
                mask |= 1 << last;
            }
            *out.get_mut(k)? = Yield {
                words,
                key,
                mask,
                n: 1,
                ..Yield::default()
            };
            k += 1;
        }
    }
    Some((out, k))
}

/// How many colours there are (CR 105.1).
const COLOURS: u8 = 5;
