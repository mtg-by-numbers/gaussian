//! `gx-core::control::combat::defended`: the one place that says who the
//! defending player is ([`defending_player`], CR 508.5), and the seat a
//! blocker defends, for the combat check (10 "Combat check", CR 509.1a, 506.4; #394). The first
//! pair of each blocker row is found by one pass over the block pairs into
//! a stack table, not by a scan of the pairs per blocker; a table with more
//! rows in use than the stack table covers scans as before.

use gx_prog::filter::Filter;
use gx_state::event::emit::{Regions, protector_of};
use gx_state::event::{EmitStore, Event, EventKind};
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

/// Whether object `o` has a live `ATTACKED` row in combat (CR 506.4c).
pub(crate) fn is_attacked<B: ?Sized>(r: &Regions<'_, B>, o: u32) -> bool {
    let n = super::rows(r.combat).min(r.combatants.len());
    r.combatants.get(..n).is_some_and(|cs| {
        cs.iter().any(|c| {
            c.obj == o
                && c.flags & gx_state::event::emit::combat_role::MASK
                    == gx_state::event::emit::combat_role::ATTACKED
        })
    })
}

/// The seat a stored `seat + 1` names, including one that left the game (CR 800.4i).
fn stored_seat<G: EmitStore + ?Sized>(g: &mut G, stored: u64) -> Option<u8> {
    let s = u8::try_from(stored.checked_sub(1)?).ok()?;
    (usize::from(s) < crate::exec::seats(g)).then_some(s)
}

/// The seat a stored `seat + 1` names; `None` for 0 and for a seat that left the game (CR
/// 800.4a).
fn in_game<G: EmitStore + ?Sized>(g: &mut G, stored: u64) -> Option<u8> {
    let s = stored_seat(g, stored)?;
    (!crate::exec::each::left(g, s)).then_some(s)
}

/// The defending player of the attacker in combatant row `attacker` (CR 508.5), as the row keeps
/// it: who defended what it attacks when it was declared, entered attacking or was moved. It stays
/// when the attacked permanent leaves combat or changes hands (506.4c). `None` for a row that is no
/// attacker's.
pub fn defended_of<G: EmitStore + ?Sized>(g: &mut G, attacker: u16) -> Option<u8> {
    let c = g.regions().combatants.get(usize::from(attacker)).copied()?;
    in_game(g, u64::from(c.defending))
}

/// The defending player of the attacking creature `source` (an `ObjRef` word; CR 506.2, 508.5),
/// also when it has left the current combat, or [`gx_prog::filter::NO_DEFENDING`] when it was no
/// attacker of it. One pass over the combat table's live rows.
pub(crate) fn defending_of_source<G: EmitStore + ?Sized>(g: &mut G, source: u32) -> u8 {
    match last_attack(g, source) {
        0 => gx_prog::filter::NO_DEFENDING,
        v => in_game(g, u64::from(v)).unwrap_or(gx_prog::filter::NO_DEFENDING),
    }
}

/// [`defending_of_source`] including a defending player who has left the game (CR 800.4i), for
/// reading last-known seat counters or life. Actions on the defending player keep using
/// [`defending_of_source`] / [`defending_player`] so a player who left is skipped (CR 800.4a).
pub(crate) fn defending_of_source_lki<G: EmitStore + ?Sized>(g: &mut G, source: u32) -> u8 {
    // Engine point (CR 800.4i): wrong, a defending player who left the game is forgotten.
    if departed_forgotten() {
        return defending_of_source(g, source);
    }
    match last_attack(g, source) {
        0 => gx_prog::filter::NO_DEFENDING,
        v => stored_seat(g, u64::from(v)).unwrap_or(gx_prog::filter::NO_DEFENDING),
    }
}

/// The player that creature `source` attacks, or attacked last before it left this combat, seat
/// + 1; 0 for none. Engine point: one that left names nobody.
fn last_attack<G: EmitStore + ?Sized>(g: &mut G, source: u32) -> u8 {
    use gx_state::event::emit::combat_role::{ATTACKER, MASK};
    let r = g.regions();
    let n = super::rows(r.combat).min(r.combatants.len());
    let mut live = r.combatants.get(..n).unwrap_or(&[]).iter();
    if let Some(c) = live.find(|c| c.obj == source && c.flags & MASK == ATTACKER) {
        return c.defending;
    }
    left_seat(&r, source)
}

/// [`last_attack`] of a creature that attacks no more.
fn left_seat<B: ?Sized>(r: &Regions<'_, B>, source: u32) -> u8 {
    if gx_state::mutant::on("left-attacker-names-nobody") {
        return 0;
    }
    gx_state::event::emit::left_defending(r.combatants, source)
}

/// The defending player of the attacker `gone`, seat + 1, that has just left the battlefield; 0
/// for any other object. One compare while no attacker has left this combat.
pub(crate) fn defending_of_left<G: EmitStore + ?Sized>(g: &mut G, gone: u32) -> u8 {
    left_seat(&g.regions(), gone)
}

/// CR 508.5: the defending player of `attacker`, for the ability `asker` on the stack (0 for
/// none): of its last attack this combat, else the one `asker` keeps ([`kept_by`]), else
/// [`gx_prog::filter::NO_DEFENDING`].
pub(crate) fn defending_player<G: EmitStore + ?Sized>(g: &mut G, attacker: u32, asker: u32) -> u8 {
    if last_attack(g, attacker) != 0 {
        return defending_of_source(g, attacker);
    }
    kept_by(g, asker)
        .and_then(|v| in_game(g, v))
        .unwrap_or(gx_prog::filter::NO_DEFENDING)
}

/// [`defending_player`] including a defending player who has left the game (CR 800.4i), for
/// reading last-known seat counters. Actions on the defending player keep using
/// [`defending_player`] so a player who left is skipped (CR 800.4a).
pub(crate) fn defending_player_lki<G: EmitStore + ?Sized>(
    g: &mut G,
    attacker: u32,
    asker: u32,
) -> u8 {
    // Engine point (CR 800.4i): wrong, a defending player who left the game is forgotten.
    if departed_forgotten() {
        return defending_player(g, attacker, asker);
    }
    if last_attack(g, attacker) != 0 {
        return defending_of_source_lki(g, attacker);
    }
    kept_by(g, asker)
        .and_then(|v| stored_seat(g, v))
        .unwrap_or(gx_prog::filter::NO_DEFENDING)
}

/// The defending player that a reflexive trigger takes over from the ability `asker` that makes
/// it, whose source is `source` (CR 508.5, 603.12): the one `asker` keeps, else that of the
/// source's attack.
pub(crate) fn handed_on<G: EmitStore + ?Sized>(g: &mut G, source: u32, asker: u32) -> Option<u8> {
    match kept_by(g, asker) {
        Some(v) if v != 0 => in_game(g, v),
        _ => {
            let v = last_attack(g, source);
            in_game(g, u64::from(v))
        }
    }
}

/// The defending player, seat + 1, that the ability `asker` on the stack keeps (CR 508.5, 113.7a):
/// the facts word's `ATTACKED_SEAT`, which means another thing on a permanent. Engine point:
/// `defending-fallback-ignores-on-attacks` reads the event's player instead.
fn kept_by<G: EmitStore + ?Sized>(g: &mut G, asker: u32) -> Option<u64> {
    use gx_state::facts::{ATTACKED_SEAT, REF_SEAT, get};
    let r = g.regions();
    let si = usize::from(gx_state::store::resolve(r.slots, ObjRef::from_u32(asker))?);
    if r.slots.get(si)?.zone != gx_state::zone::stack(r.n) {
        return None;
    }
    let field = if gx_state::mutant::on("defending-fallback-ignores-on-attacks") {
        REF_SEAT
    } else {
        ATTACKED_SEAT
    };
    Some(get(*r.facts.get(si)?, field))
}

/// The ability in stack slot `slot` that keeps a defending player, and the attacker it keeps it
/// for (CR 508.5): the first object of its event group, also when that attacks no more (508.5a: the
/// player it last attacked, whatever its source does), else its source.
pub(crate) fn kept_for<G: EmitStore + ?Sized>(g: &mut G, slot: u16) -> Option<(ObjRef, u32)> {
    let si = usize::from(slot);
    let r = g.regions();
    if gx_state::facts::get(*r.facts.get(si)?, gx_state::facts::ATTACKED_SEAT) == 0 {
        return None;
    }
    let s = r.slots.get(si)?;
    let (source, incarnation) = (s.stack_source, s.incarnation);
    let group = gx_state::event::emit::ability_group(r.slots, r.choices, si)
        .and_then(|(at, _)| crate::trigger::held::group_run(r.targets, at));
    let attacker = match group {
        Some((first, _)) => crate::exec::Exec::group_member_at(g, first)?.to_u32(),
        None => source,
    };
    Some((ObjRef { slot, incarnation }, attacker))
}

/// The row that makes the ability `o` on the stack keep the defending player `seat` (CR 508.5).
pub(crate) const fn keep(o: ObjRef, seat: u8) -> Event {
    Event::new(EventKind::Designate, 0)
        .with_a(o.to_u32())
        .with_seat(gx_state::event::SEAT_NONE)
        .with_c(gx_state::facts::id::ATTACKED_SEAT as u32 | (seat as u32 + 1) << 8)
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
    if f.reads_alone() && super::checks::alone::is_alone(r, si) {
        code |= gx_prog::filter::defender::ALONE;
    }
    // CR 506.4c: an attacker of a permanent: only a filter that may hold the
    // planeswalker atom pays for the controller of the permanent.
    if code & u16::from(gx_prog::filter::defender::SEAT_MASK) == 0 && f.may_read_walker() {
        code |= u16::from(walker_code(r, v, (si, you), f));
    }
    code
}

/// [`defender_code`] of the object `obj` of the event group at `group`, which has left the
/// battlefield (CR 608.2h): whom it was attacking as it left, and the player it was declared
/// against (508.7a), while the combat lasts. A planeswalker it was attacking was its defending
/// player's then, wherever it is now: one that changes hands leaves combat (506.4).
#[cold]
#[inline(never)]
pub(crate) fn departed_code<G: EmitStore + ?Sized>(
    g: &mut G,
    (group, obj): (Option<u16>, u32),
    you: u8,
    f: &Filter,
) -> u16 {
    use gx_prog::filter::defender::{DECLARED_SHIFT, NONE, OTHER_WALKER, YOUR_WALKER, code};
    // Engine point (CR 608.2h): wrong, a creature that has left attacked nobody.
    if !super::declared::in_combat_phase(g.regions().turn_plan.cursor)
        || gx_state::mutant::on("departed-member-attacked-nobody")
    {
        return 0;
    }
    let w = crate::act::lki::held_lki_facts(g, group, obj).unwrap_or(0);
    let declared = gx_state::facts::get(w, gx_state::facts::ATTACKED_SEAT) as u16;
    let now = match crate::act::lki::group_lki_attacked(g, group, obj) {
        None => NONE,
        Some(t) if t < crate::exec::SEAT_LIMIT => code(t as u8, you),
        Some(_) if !f.reads_walker() => NONE,
        Some(_) => match left_seat(&g.regions(), obj).checked_sub(1) {
            None => NONE,
            Some(s) if s == you => YOUR_WALKER,
            Some(_) => OTHER_WALKER,
        },
    };
    u16::from(now) | declared << DECLARED_SHIFT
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
    if !is_attacked(r, target) {
        return NONE;
    }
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

/// The seat permanent `t` names (CR 310.9, 508.1b): a battle's protector
/// (`true`), or its controller (`false`) as layer 2 says, else as the store does. Who would defend
/// it now: asked as a creature begins to attack it, never afterwards (506.4c).
pub(super) fn permanent_seat<B: ?Sized>(
    r: &Regions<'_, B>,
    v: &gx_view::derive::View<'_>,
    t: u32,
) -> Option<(u8, bool)> {
    let slot = usize::from(gx_state::store::resolve(r.slots, ObjRef::from_u32(t))?);
    let sl = r.slots.get(slot)?;
    match chars::get(v, slot) {
        Some(e) if chars::types(&e) & ty::BATTLE != 0 => protector_of(sl.cmdr).map(|p| (p, true)),
        Some(e) => Some((e.controller(), false)),
        None => Some((sl.controller(), false)),
    }
}

/// Engine point (CR 800.4i): wrong, a defending player who left the game is nobody.
fn departed_forgotten() -> bool {
    gx_state::mutant::on("departed-defender-forgotten")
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
