//! `gx-core::control::cast::origin::top_permit::cost`: a play permission whose spells cost something: more than their
//! own cost, or that rather than their mana cost (CR 118.8, 118.9, 601.2b, 601.3).
//!
//! The permission is a [`kind::PLAY_LIMITED`](gx_prog::player_rule::kind::PLAY_LIMITED) rule, and the rule beside it with
//! [`enters::COST`] names a [`Casting`] record of their face, as a rule for every spell does ([`RecAt`]). [`of`] finds
//! it, [`castable`] asks whether a card can be cast so, and [`take`] writes it in the `Cast` frame as the permission is
//! used ([`super::each_turn`]):
//!
//! - a cost **rather than** the mana cost is the one of [`ruled`], and no other alternative cost is asked for (CR
//!   118.9a);
//! - a cost **beside** the spell's own is one part that is no mana, which stage `COSTS` pays ([`leg`]), or mana, which
//!   joins the total ([`mana`], CR 601.2f). It can stand
//!   beside any other cost (CR 118.9d), so it has a byte of the plan of its own ([`BESIDE_AT`]): none, or one more than
//!   its number among those of the program (`Program::added_cost`). The permanent may leave while the spell is cast.
//!
//! Cost: a program without such a rule pays the test of one byte for each cast that asks for its parts.
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::casting::Casting;
use gx_prog::player_rule::{enters, names_cost};
use gx_prog::spell::{Leg, Spell};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::Program;

use super::super::ruled::{self, RecAt};
use super::Src;
use crate::control::cast::{FLAGS, Listing, PLAN, Way, flag, required_cost};
use crate::control::question::offered;
use crate::control::{Ctx, FrameRef, GameStore, StepError, player_rules::rules_of};

/// Where the plan of a `Cast` frame says which cost beside its own the spell has.
const BESIDE_AT: usize = PLAN + 11;

/// The cost of the permission `s`, if its spells have one.
pub(super) fn of(prog: &dyn Program, s: &Src) -> Option<RecAt> {
    of_face(prog, (s.card, s.face))
}

/// The cost of the one permission among the rules of the face `at`, if its spells have one.
pub(in crate::control::cast::origin) fn of_face(
    prog: &dyn Program,
    at: (u16, u8),
) -> Option<RecAt> {
    let mut rules = rules_of(prog, at.0, at.1).iter();
    let n = rules.position(|r| r.n & enters::COST != 0 && r.kind == ENTERS && names_cost(r))?;
    // Engine point (CR 118.8, 118.9): wrong, a spell cast by the permission costs what it always does.
    if gx_state::mutant::on("permit-cost-unread") {
        return None;
    }
    Some(RecAt::named_by(prog, at, n))
}

const ENTERS: u8 = gx_prog::player_rule::kind::PLAY_LIMITED_ENTERS;

/// Whether `seat` can pay the cost at `at`, the part `l`, beside the {3} of `spell`, cast face down: all of it is one question
/// ([`offered::spell`]; CR 118.3, 118.8, 601.2g, 601.2h, 708.4).
fn down_payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    id: (u16, u16, u8),
    spell: &Spell<'_>,
    l: &Leg,
) -> Result<bool, StepError> {
    let o = required_cost::slot_obj(cx, id.0);
    let there = l.kind == 0 || required_cost::leg_payable(cx, o, seat, l)?;
    let cost = (spell, &[][..], required_cost::DOWN, there);
    Ok(offered::spell(cx, seat, id, cost) == Some(true))
}

/// Whether `seat` can cast the card `(slot, card)` as `face`, `spell`, or `down` face down, for the cost at `at`;
/// `test` is whether it can be cast for its own.
pub(in crate::control::cast::origin) fn castable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    id: (u16, u16, u8),
    (spell, down): (&Spell<'_>, bool),
    memo: &mut Listing<MODS, FLEX>,
    (at, test): (
        RecAt,
        impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>, &mut Listing<MODS, FLEX>, &Spell<'_>) -> bool,
    ),
) -> Result<bool, StepError> {
    let (slot, card, face) = id;
    let Some(rec) = ruled::cost(cx.env.derive.prog, at, (card, face)) else {
        return Ok(false);
    };
    if !rec.added() {
        // CR 118.9a, 708.4: the {3} of a face-down spell is an alternative cost already.
        // Engine point: wrong, the card is cast face down for it.
        if down && !gx_state::mutant::on("permit-cost-rather-than-three") {
            return Ok(false);
        }
        // CR 118.9b: it is cast for a cost of that keyword, whichever the card has.
        if rec.given_keyword() != 0 {
            let was = cx.env.cost_for.replace((slot, at));
            let how = (false, true, true);
            let ok =
                super::super::alt_cast::alt_castable(cx, seat, slot, (card, true), face, memo, how);
            cx.env.cost_for = was;
            return ok;
        }
        let way = (&rec, Way::Given(at, 0));
        let id = (seat, slot, card, face);
        return super::super::alt_cast::at_cost(cx, id, way, false, memo, false);
    }
    let l = rec.alt;
    // Engine point (CR 601.2f): wrong, the mana of the permission is not asked about.
    let spell = match gx_state::mutant::on("permit-mana-unasked") {
        true => spell,
        false => &required_cost::with_mana(spell, &rec),
    };
    // Whatever cost of its own `test` tries, the mana is beside it (CR 118.9d).
    let more = core::mem::replace(&mut memo.more, rec.pips);
    if l.kind == 0 {
        // The answers kept are for the card at its own cost.
        let was = memo.save_paid();
        memo.clear_paid();
        let ok = test(cx, memo, spell);
        memo.more = more;
        memo.restore_paid(was);
        return Ok(ok && (!down || down_payable(cx, seat, id, spell, &l)?));
    }
    // Each way that `test` tries asks for the part beside it ([`beside_paid`]).
    let was = cx.env.cost_for.replace((slot, at));
    let ok = memo.with_leg(cx, (seat, slot, face), &l, |cx, memo| {
        Ok(test(cx, memo, spell))
    });
    memo.more = more;
    let ok = ok.and_then(|ok| Ok(ok && (!down || down_payable(cx, seat, id, spell, &l)?)));
    cx.env.cost_for = was;
    ok
}

/// Whether the search surely says that the cast of `spell` is paid with the part that the permission asked about has beside
/// it (CR 118.3, 118.8, 118.9d, 601.2g, 601.2h); `None` where no such part is asked for. The count does not
/// know that part, so its yes is not enough. `spell` has the cost of the way it is cast, `way` is how a choice of costs is
/// paid, and `printed` says that no other cost is paid rather than the mana cost.
#[cold]
#[inline(never)]
pub(in crate::control::cast) fn beside_paid<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &Listing<MODS, FLEX>,
    (seat, slot, card, face): (u8, u16, u16, u8),
    (spell, way, printed): (&Spell<'_>, u8, bool),
) -> Result<Option<bool>, StepError> {
    let Some(l) = ruled::beside(cx, slot) else {
        return Ok(None);
    };
    let prog = cx.env.derive.prog;
    let o = required_cost::slot_obj(cx, slot);
    let there = required_cost::leg_payable(cx, o, seat, &l)?;
    // Engine point (CR 118.3, 601.2g): wrong, what the rest of the cost takes, or is given up for mana, pays for it too.
    if gx_state::mutant::on("permit-cost-asked-apart") {
        return Ok(Some(there));
    }
    if let Some(other) = memo.way {
        // Engine point (CR 118.9): wrong, such a part is beside the mana cost alone.
        let asked = !gx_state::mutant::on("permit-cost-beside-the-printed-alone");
        let said = offered::other(cx, seat, (slot, face), (other, way));
        return Ok(Some(asked && said == Some(true)));
    }
    let symbols = memo.symbols(prog, (card, face), printed);
    let said = offered::spell(cx, seat, (slot, card, face), (spell, symbols, way, there));
    Ok(Some(said == Some(true)))
}

/// Writes the cost at `at` in the new `Cast` frame `f`: its spell is cast for it (CR 601.2b).
pub(in crate::control::cast::origin) fn take<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    at: RecAt,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    // Engine point (CR 601.2f): wrong, the cost is asked about and never paid.
    if gx_state::mutant::on("permit-cost-unpaid") {
        return Ok(());
    }
    if at.of(prog).is_some_and(Casting::added) {
        let mut all = (0..u8::MAX).map_while(|n| Some((n, prog.added_cost(n)?)));
        let n = all.find(|(_, p)| *p == at.parts());
        let (n, _) = n.ok_or(StepError::OutOfRange)?;
        return cx.set(f.at as usize + BESIDE_AT, 1, u64::from(n) + 1);
    }
    ruled::put(cx, f, Some(at))?;
    // The cost is asked about as every other is, of that keyword's alone (`alt_cast::announce`).
    if at.of(prog).is_some_and(|c| c.given_keyword() != 0) {
        return Ok(());
    }
    let to = f.at as usize + FLAGS;
    let fl = cx.read(to, 1);
    // Engine point (CR 118.9a): wrong, another alternative cost is asked for.
    let asked = !gx_state::mutant::on("permit-cost-asks-for-another");
    cx.set(
        to,
        1,
        fl | u64::from(if asked { flag::ALT_ASKED } else { 0 }),
    )
}

/// Whether the permission that the spell in frame `f` is cast by asks for a cost beside its own (CR 118.8).
pub(in crate::control::cast) fn asks<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    cx.read(f.at as usize + BESIDE_AT, 1) != 0
}

/// The part that is no mana of the cost beside its own that the spell in frame `f` has (CR 118.8).
pub(in crate::control::cast) fn leg<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<Leg> {
    beside(cx, f).map(|c| c.alt).filter(|l| l.kind != 0)
}

/// Puts the mana that the permission of the cast in frame `f` has it cost more beside the cost of its `spell`, whichever
/// that is (CR 118.9d, 601.2f).
#[inline]
pub(in crate::control::cast) fn raise<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    spell: &mut Spell<'_>,
) {
    if cx.env.has_casting && cx.read(f.at as usize + BESIDE_AT, 1) != 0 {
        raise_by(cx, f, spell);
    }
}

#[cold]
#[inline(never)]
fn raise_by<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    spell: &mut Spell<'_>,
) {
    // Engine point (CR 601.2f): wrong, the mana is asked about and never paid.
    if let Some(c) = beside(cx, f).filter(|_| !gx_state::mutant::on("permit-mana-unpaid")) {
        *spell = required_cost::with_pips(spell, &c.pips);
    }
}

/// The cost beside its own that the spell in frame `f` has.
#[inline]
fn beside<'e, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'e, J, L, G, C>,
    f: FrameRef,
) -> Option<&'e Casting> {
    let n = (cx.read(f.at as usize + BESIDE_AT, 1) as u8).checked_sub(1)?;
    let prog = cx.env.derive.prog;
    RecAt::from_parts(prog.added_cost(n)?).of(prog)
}
