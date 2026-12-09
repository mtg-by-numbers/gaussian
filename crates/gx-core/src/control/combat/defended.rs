//! `gx-core::control::combat::defended`: the seat a blocker defends, for the
//! combat check (10 "Combat check", CR 509.1a, 506.4; #394). The first
//! pair of each blocker row is found by one pass over the block pairs into
//! a stack table, not by a scan of the pairs per blocker; a table with more
//! rows in use than the stack table covers scans as before.

use gx_state::event::EmitStore;
use gx_state::event::emit::{Regions, protector_of};
use gx_state::store::ObjRef;
use gx_state::store::d10_combat::BlockPair;
use gx_view::chars;

use super::ty;

/// Blocker rows the stack table covers.
pub(super) const ROWS: usize = 64;

/// No pair for this blocker row.
pub(super) const NONE: u16 = u16::MAX;

/// `first[b]`: the attacker of blocker row `b`'s first pair in pair order
/// (CR 509.1a: the seat it defends is that attacker's), or [`NONE`]. One
/// pass; a blocker row past the table is left to [`first_scan`].
pub(super) fn first_pairs(pairs: &[BlockPair], first: &mut [u16; ROWS]) {
    first.fill(NONE);
    for p in pairs {
        if let Some(x) = first.get_mut(usize::from(p.blocker))
            && *x == NONE
        {
            *x = p.attacker;
        }
    }
}

/// The attacker of blocker row `b`'s first pair, by a scan of the pairs.
pub(super) fn first_scan(pairs: &[BlockPair], b: usize) -> Option<u16> {
    pairs
        .iter()
        .find(|p| usize::from(p.blocker) == b)
        .map(|p| p.attacker)
}

/// The seat a blocker of combatant row `attacker` defends: the seat it
/// attacks, the controller of the permanent it attacks, or a battle's
/// protector (CR 509.1a, 310.9). `None` when its target is gone.
pub(super) fn defended_of<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    attacker: u16,
) -> Option<u8> {
    let t = g.regions().combatants.get(usize::from(attacker))?.target;
    if t < crate::exec::SEAT_LIMIT {
        return u8::try_from(t).ok();
    }
    defended_permanent(g, v, t)
}

/// The defending player of the attacking creature `source` (an `ObjRef`
/// word; CR 506.2, 508.1b): the seat it attacks, the controller of the
/// planeswalker it attacks or the protector of the battle it attacks, or
/// [`gx_prog::filter::NO_DEFENDING`] when it is not an attacker of the
/// current combat. One pass over the combat table's live rows.
pub(crate) fn defending_of_source<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    source: u32,
) -> u8 {
    let r = g.regions();
    let n = super::rows(r.combat).min(r.combatants.len());
    let Some(row) = r.combatants.get(..n).and_then(|cs| {
        cs.iter().position(|c| {
            c.obj == source
                && c.flags & gx_state::event::emit::combat_role::MASK
                    == gx_state::event::emit::combat_role::ATTACKER
        })
    }) else {
        return gx_prog::filter::NO_DEFENDING;
    };
    u16::try_from(row)
        .ok()
        .and_then(|row| defended_of(g, v, row))
        .unwrap_or(gx_prog::filter::NO_DEFENDING)
}

/// The `GET` of `prop::DEFENDING` for the object `source` (CR 506.2): the
/// defending player's seat, nothing for a non-attacker.
pub(crate) fn get<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    source: u32,
) -> Option<u32> {
    match defending_of_source(g, v, source) {
        gx_prog::filter::NO_DEFENDING => None,
        s => Some(u32::from(s)),
    }
}

/// The seat a live attacker in slot `si` attacks (CR 508.1b), or `None` when
/// the slot is not an attacking creature or attacks a planeswalker or battle:
/// a creature attacks one player, planeswalker or battle, so one attacking a
/// permanent attacks no player, whatever controls that permanent.
///
/// Cost: one pass over the combat table's live rows; a game with no combat
/// pays a zero-row test.
pub(crate) fn attacked_seat<B: ?Sized>(r: &Regions<'_, B>, si: usize) -> Option<u8> {
    let n = super::rows(r.combat).min(r.combatants.len());
    let row = r.combatants.get(..n)?.iter().position(|c| {
        c.obj != 0
            && c.flags & gx_state::event::emit::combat_role::MASK
                == gx_state::event::emit::combat_role::ATTACKER
            && usize::from(ObjRef::from_u32(c.obj).slot) == si
    })?;
    let t = r.combatants.get(row)?.target;
    // 508.1b: only a seat target is a player being attacked.
    (t < crate::exec::SEAT_LIMIT)
        .then(|| u8::try_from(t).ok())
        .flatten()
}

/// Whether the creature in slot `si` is an unblocked attacking creature
/// (CR 509.1h, 702.49c): a live attacker row not marked blocked, from the
/// declare blockers step through the end of combat step.
pub(crate) fn is_unblocked_attacker<B: ?Sized>(r: &Regions<'_, B>, si: usize) -> bool {
    use crate::control::step::id;
    let post_blockers = matches!(
        r.turn_plan.cursor,
        id::BLOCKERS | id::DAMAGE | id::END_COMBAT
    );
    if !post_blockers && !gx_state::mutant::on("ninjutsu-before-blockers") {
        return false;
    }
    let n = super::rows(r.combat).min(r.combatants.len());
    r.combatants.get(..n).is_some_and(|rows| {
        rows.iter().any(|c| {
            c.obj != 0
                && c.flags & gx_state::event::emit::combat_role::MASK
                    == gx_state::event::emit::combat_role::ATTACKER
                && usize::from(ObjRef::from_u32(c.obj).slot) == si
                && (c.flags & gx_state::event::emit::combat_flag::BLOCKED == 0
                    || gx_state::mutant::on("ninjutsu-allows-blocked"))
        })
    })
}

/// The [`gx_prog::filter::defender`] code of the object in slot `si` for the
/// ability's controller `you`, for a filter candidate (CR 508.1b, 509.1h).
///
/// Bits 0..2 hold the attacked-seat code (`NONE`/`YOU`/`OTHER`), bit 2 holds
/// [`UNBLOCKED`](gx_prog::filter::defender::UNBLOCKED), and the high nibble
/// holds the seat it was declared against plus 1 (CR 508.7a), read from its
/// facts word, for the `ATTACKED_CONTROLLER_THIS_COMBAT` atom.
pub(crate) fn defender_code<B: ?Sized>(r: &Regions<'_, B>, si: usize, you: u8) -> u8 {
    let mut code = attacked_seat(r, si).map_or(gx_prog::filter::defender::NONE, |s| {
        gx_prog::filter::defender::code(s, you)
    }) | super::declared::declared_bits(r, si)
        << gx_prog::filter::defender::DECLARED_SHIFT;
    if is_unblocked_attacker(r, si) {
        code |= gx_prog::filter::defender::UNBLOCKED;
    }
    code
}

/// The seat the permanent `t` defends: its controller, or a battle's
/// protector (CR 310.9).
fn defended_permanent<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    t: u32,
) -> Option<u8> {
    let r = g.regions();
    let slot = gx_state::store::resolve(r.slots, ObjRef::from_u32(t))?;
    let e = chars::get(v, usize::from(slot))?;
    if chars::types(&e) & ty::BATTLE != 0 {
        r.slots
            .get(usize::from(slot))
            .and_then(|s| protector_of(s.cmdr))
    } else {
        Some(e.controller())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(blocker: u16, attacker: u16) -> BlockPair {
        BlockPair { blocker, attacker }
    }

    /// The table answers as the scan does for every blocker row: six
    /// blockers, row 3 blocking two attackers (its first pair wins, in pair
    /// order, not attacker order), one row with no pair, pairs out of row
    /// order, and a row past the table (left to the scan).
    #[test]
    fn the_table_equals_the_scan_for_every_blocker() {
        let boards: [&[BlockPair]; 4] = [
            &[
                pair(6, 0),
                pair(3, 2),
                pair(7, 1),
                pair(3, 0),
                pair(8, 4),
                pair(9, 5),
            ],
            &[pair(3, 5), pair(3, 2), pair(3, 0)],
            &[],
            &[pair(63, 1), pair(64, 2), pair(200, 3), pair(0, 4)],
        ];
        for pairs in boards {
            let mut first = [0u16; ROWS];
            first_pairs(pairs, &mut first);
            for b in 0..ROWS {
                let got = first.get(b).copied().filter(|&a| a != NONE);
                assert_eq!(got, first_scan(pairs, b), "row {b} of {pairs:?}");
            }
        }
        let mut first = [0u16; ROWS];
        first_pairs(&[pair(3, 2), pair(3, 0)], &mut first);
        assert_eq!(first[3], 2, "the first pair, not the last");
    }
}
