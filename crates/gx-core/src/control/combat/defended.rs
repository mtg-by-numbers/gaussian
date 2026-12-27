//! `gx-core::control::combat::defended`: the seat a blocker defends, for the
//! combat check (10 "Combat check", CR 509.1a, 506.4; #394). The first
//! pair of each blocker row is found by one pass over the block pairs into
//! a stack table, not by a scan of the pairs per blocker; a table with more
//! rows in use than the stack table covers scans as before.

use gx_prog::filter::Filter;
use gx_state::event::EmitStore;
use gx_state::event::emit::{Regions, protector_of};
use gx_state::store::ObjRef;
use gx_state::store::d10_combat::BlockPair;
use gx_view::chars;
use gx_view::derive::Buffer;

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
pub fn defended_of<G: EmitStore + ?Sized>(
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

/// The defending player of `source` for the stack object `stack_obj` (CR
/// 506.2, 508.5, 508.7, 113.7a, 800.4a): the live combat row first (so an
/// attacker that was reselected reads its present defender), else the seat
/// `stack_obj` saved ([`saved_attack_defender`]) when that seat is still in
/// the game.
pub(crate) fn defending_of_stack<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn gx_view::derive::Program,
    source: u32,
    stack_obj: u32,
) -> u8 {
    let live = defending_of_source(g, v, source);
    if live != gx_prog::filter::NO_DEFENDING {
        return live;
    }
    saved_attack_defender(g, prog, stack_obj)
}

/// The defending seat saved on a stack object (CR 508.5, 113.7a, 702.130a,
/// 800.4a): an activated ability whose source attacked as it was activated
/// (`REF_SEAT`), or an `On::Attacks`, `On::BlockersDeclared` or `On::Unblocked` triggered
/// ability (`counters_1` bits 0 to 15 for an attack, `REF_SEAT` for a blocked
/// trigger), stored as `seat + 1`; [`gx_prog::filter::NO_DEFENDING`] when
/// `stack_obj` holds none or that seat has left the game. Engine point:
/// `defending-fallback-ignores-on-attacks` omits the trigger-kind check.
fn saved_attack_defender<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    stack_obj: u32,
) -> u8 {
    use gx_state::event::push_ability::ACTIVATED;

    const NONE: u8 = gx_prog::filter::NO_DEFENDING;
    let Some(si) =
        gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(stack_obj)).map(usize::from)
    else {
        return NONE;
    };
    let Some(s) = g.regions().slots.get(si) else {
        return NONE;
    };
    if s.stack_source == 0 {
        return NONE;
    }
    let saved = if s.cast_flags & ACTIVATED != 0 {
        crate::trigger::player::ref_seat(g, si).map(|x| x + 1)
    } else {
        saved_by_trigger(g, prog, si)
    };
    let Some(seat) = saved
        .and_then(|x| x.checked_sub(1))
        .and_then(|x| u8::try_from(x).ok())
    else {
        return NONE;
    };
    if usize::from(seat) < crate::exec::seats(g) && !crate::exec::each::left(g, seat) {
        seat
    } else {
        NONE
    }
}

/// `seat + 1` as the compiled attack or blocked trigger in slot `si` saved it.
fn saved_by_trigger<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    si: usize,
) -> Option<u32> {
    use gx_state::event::push_ability::PROGRAM;

    let s = g.regions().slots.get(si)?;
    if s.cast_flags & PROGRAM == 0 || s.stack_ability & gx_view::trig_index::ABILITY_RECORD != 0 {
        return None;
    }
    let (count, on) = (
        s.counters_1 & 0xFFFF,
        prog.trigger_by_routine(s.stack_ability).map(|t| t.on),
    );
    // CR 702.130a, 603.7c: a blocked trigger keeps the seat in `REF_SEAT` (its
    // count rides in `counters_1`); an attack trigger in `counters_1`. Engine
    // point: every trigger reads `counters_1`, a blocker count as a seat.
    let by_count = gx_state::mutant::on("defending-fallback-ignores-on-attacks");
    match on {
        Some(gx_prog::spell::On::BlockersDeclared) if !by_count => {
            crate::trigger::player::ref_seat(g, si).map(|x| x + 1)
        }
        // CR 509.3g: the trigger of an attacker no creature blocks keeps it there too.
        // Engine point: it keeps none.
        Some(gx_prog::spell::On::Unblocked)
            if !by_count && !gx_state::mutant::on("unblocked-keeps-no-defender") =>
        {
            crate::trigger::player::ref_seat(g, si).map(|x| x + 1)
        }
        Some(gx_prog::spell::On::Attacks) => Some(count),
        _ if by_count => Some(count),
        _ => None,
    }
}

/// The `GET` of `prop::DEFENDING` for the object `source` (CR 506.2, 508.5):
/// the defending player's seat (live combat row first, else the attack
/// trigger's saved seat), nothing for a non-attacker.
pub(crate) fn get<G: EmitStore + gx_view::derive::Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    derive: &mut gx_view::derive::PullCx<'_>,
    source: u32,
    stack_obj: u32,
) -> Result<Option<u32>, gx_view::derive::DeriveError>
where
    G::Derived: gx_view::derive::Buffer,
{
    derive.pull(&*g, d, gx_view::derive::ViewId::Chars)?;
    Ok(
        match defending_of_stack(g, &d.view(), derive.prog, source, stack_obj) {
            gx_prog::filter::NO_DEFENDING => None,
            s => Some(u32::from(s)),
        },
    )
}

/// The seat a live attacker in slot `si` attacks (CR 508.1b), or `None` when
/// the slot is not an attacking creature or attacks a planeswalker or battle:
/// a creature attacks one player, planeswalker or battle, so one attacking a
/// permanent attacks no player, whatever controls that permanent.
///
/// Cost: one pass over the combat table's live rows; a game with no combat
/// pays a zero-row test.
pub(crate) fn attacked_seat<B: ?Sized>(r: &Regions<'_, B>, si: usize) -> Option<u8> {
    let t = attacked_target(r, si)?;
    // 508.1b: only a seat target is a player being attacked.
    (t < crate::exec::SEAT_LIMIT)
        .then(|| u8::try_from(t).ok())
        .flatten()
}

/// The combat row's target of the live attacker in slot `si`: a seat, or an
/// object (a planeswalker or battle; CR 508.1b), `None` for a non-attacker.
pub(crate) fn attacked_target<B: ?Sized>(r: &Regions<'_, B>, si: usize) -> Option<u32> {
    let n = super::rows(r.combat).min(r.combatants.len());
    let row = r.combatants.get(..n)?.iter().position(|c| {
        c.obj != 0
            && c.flags & gx_state::event::emit::combat_role::MASK
                == gx_state::event::emit::combat_role::ATTACKER
            && usize::from(ObjRef::from_u32(c.obj).slot) == si
    })?;
    Some(r.combatants.get(row)?.target)
}

/// Whether slot `si` is an unblocked attacker from declare blockers to end
/// of combat (CR 509.1h, 702.49c).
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

/// Whether slot `si` is an attacking creature that became blocked this combat (CR 509.1h):
/// it stays blocked though every creature that blocked it has left.
fn is_blocked_attacker<B: ?Sized>(r: &Regions<'_, B>, si: usize) -> bool {
    use gx_state::event::emit::{combat_flag, combat_role};
    let n = super::rows(r.combat).min(r.combatants.len());
    r.combatants.get(..n).is_some_and(|rows| {
        rows.iter().any(|c| {
            c.obj != 0
                && c.flags & combat_role::MASK == combat_role::ATTACKER
                && usize::from(ObjRef::from_u32(c.obj).slot) == si
                && c.flags & combat_flag::BLOCKED != 0
        })
    })
}

/// Whether slot `si` is an attacker whose row says it had to attack (CR 506.7):
/// the bit the declaration set, kept until the combat ends.
pub(crate) fn had_to_attack<B: ?Sized>(r: &Regions<'_, B>, si: usize) -> bool {
    let n = super::rows(r.combat).min(r.combatants.len());
    r.combatants.get(..n).is_some_and(|rows| {
        rows.iter().any(|c| {
            c.obj != 0
                && c.flags & gx_state::event::emit::combat_role::MASK
                    == gx_state::event::emit::combat_role::ATTACKER
                && usize::from(ObjRef::from_u32(c.obj).slot) == si
                && c.flags & gx_state::event::emit::combat_flag::HAD_TO != 0
        })
    })
}

/// The [`gx_prog::filter::defender`] code of slot `si` for controller `you`
/// (CR 508.1b, 509.1h, 508.7a): seat code, [`UNBLOCKED`](gx_prog::filter::defender::UNBLOCKED)
/// (only when `f` tests it) and the declared seat plus 1 in the high nibble.
#[inline(always)]
pub(crate) fn defender_code<B: ?Sized>(
    r: &Regions<'_, B>,
    v: &gx_view::derive::View<'_>,
    si: usize,
    you: u8,
    f: &Filter,
) -> u16 {
    let seat = attacked_seat(r, si).map_or(gx_prog::filter::defender::NONE, |s| {
        gx_prog::filter::defender::code(s, you)
    });
    let mut code = u16::from(seat)
        | u16::from(super::declared::declared_bits(r, si))
            << gx_prog::filter::defender::DECLARED_SHIFT;
    if f.reads_had_to() && had_to_attack(r, si) {
        code |= gx_prog::filter::defender::HAD_TO;
    }
    if f.reads_unblocked() && is_unblocked_attacker(r, si) {
        code |= u16::from(gx_prog::filter::defender::UNBLOCKED);
    }
    if f.reads_blocked() && is_blocked_attacker(r, si) {
        code |= gx_prog::filter::defender::BLOCKED;
    }
    // CR 506.4c: an attacker of a permanent: only a filter that may hold the
    // planeswalker atom pays for the controller of the permanent.
    if code & u16::from(gx_prog::filter::defender::SEAT_MASK) == 0 && f.may_read_walker() {
        code |= u16::from(walker_code(r, v, (si, you), f));
    }
    code
}

/// [`YOUR_WALKER`](gx_prog::filter::defender::YOUR_WALKER) when the attacker in
/// slot `si` attacks a planeswalker that `you` controls now (CR 508.1b, 506.4c),
/// [`OTHER_WALKER`](gx_prog::filter::defender::OTHER_WALKER) for another seat's,
/// else [`NONE`](gx_prog::filter::defender::NONE): a battle is neither (CR
/// 310.8), and a planeswalker that left, stopped being one or changed
/// controller is not one of yours, though the creature stays attacking.
#[cold]
#[inline(never)]
fn walker_code<B: ?Sized>(
    r: &Regions<'_, B>,
    v: &gx_view::derive::View<'_>,
    (si, you): (usize, u8),
    f: &Filter,
) -> u8 {
    use gx_prog::filter::defender::{NONE, OTHER_WALKER, YOUR_WALKER};
    if !f.reads_walker() || gx_state::mutant::on("attacking-walker-not-counted") {
        return NONE;
    }
    let Some(target) = attacked_target(r, si).filter(|&t| t >= crate::exec::SEAT_LIMIT) else {
        return NONE;
    };
    let Some(slot) = gx_state::store::resolve(r.slots, ObjRef::from_u32(target)) else {
        return NONE;
    };
    let Some(e) = chars::get(v, usize::from(slot)) else {
        return NONE;
    };
    if chars::types(&e) & ty::PLANESWALKER == 0 {
        return NONE;
    }
    // CR 506.4c: its controller now; an opponent's is the other relation's.
    if e.controller() == you || gx_state::mutant::on("attacking-walker-any-controller") {
        if gx_state::mutant::on("attacking-your-walker-is-an-opponents") {
            OTHER_WALKER
        } else {
            YOUR_WALKER
        }
    } else if gx_state::mutant::on("attacking-opponents-walker-not-counted") {
        NONE
    } else {
        OTHER_WALKER
    }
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
