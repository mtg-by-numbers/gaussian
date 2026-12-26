//! `gx-core::control::activate::afford::fed`: a mana ability whose mana cost
//! is paid by sacrificing its own source (CR 605.3a, 113.7a, 601.2g, 118.3).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! A window lists a mana ability whose mana cost the pool pays, so the mana
//! for that cost is floated first ([`super::pays`]). That order fails for an
//! ability without `{T}` whose cost another mana ability pays by sacrificing
//! the first ability's own permanent: floated first, the sacrifice takes the
//! source before its ability is activated. The legal order activates the
//! ability first and pays its cost in a window of its own (CR 605.3a), where
//! the sacrifice happens; once activated the ability exists apart from its
//! source (CR 113.7a), so it still adds its mana. So a window also lists such
//! an ability ([`listed`]), and its frame poses that window ([`opens`]).
//! Neither runs for an ability with no mana cost or with `{T}`. The helper must
//! sacrifice that permanent (its one candidate: with another, the floated
//! order pays the same), and the window's total must stay payable, as for a
//! sacrificing source the window lists. Only a cast's or a non-mana
//! activation's window lets one in this way, so such windows never nest.

use gx_prog::spell::{Ability, Leg, leg};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::potential::{chosen_ty, merge_all};
use super::super::{
    Bar, Ctx, FLAGS, GameStore, OBJ, StepError, ability_of, costs, flag,
    try_potential_into_without_life, try_ready, walk,
};
use crate::control::{FrameKind, FrameRef};
use crate::cost::WidePips;
use crate::mana::{self, Supply};
use gx_state::event::mana as unit;

#[cfg(test)]
mod tests;

/// Whether a mana ability asked about now would be begun with priority (CR
/// 605.3a): its activator then gets the chance to activate other mana
/// abilities before its cost is paid (CR 602.2b, 601.2g). Inside a payment
/// that chance is the payment's own window, where the mana is floated first.
/// Engine point `paid-mana-ability-reads-pool-only`: wrong, never.
pub(super) fn first<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    cx.top().is_some_and(|t| t.kind == FrameKind::Priority)
        && !gx_state::mutant::on("paid-mana-ability-reads-pool-only")
}

/// Whether activating `ab` now, with priority, needs a window for its mana cost
/// ([`first`]): the pool does not pay it. Its frame then has an undo mark, so a
/// payment given up takes back what was tapped for it (CR 734.1). Engine point
/// `paid-mana-ability-unmarked`: wrong, no mark.
#[inline]
pub(in super::super) fn begins<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
) -> Result<bool, StepError> {
    let unmarked = gx_state::mutant::on("paid-mana-ability-unmarked");
    if !ab.mana || ab.cost == [0; 8] || unmarked || !first(cx) {
        return Ok(false);
    }
    let admit = crate::control::admit::listing(cx, seat, slot, Some(ab))?;
    Ok(mana::plan(&mana::pool(cx.g, seat), &ab.cost, admit).is_none())
}

/// Whether `ab` may be paid in a window of its own: a mana ability with a mana
/// cost, no `{T}` and a source it keeps. A constant test: every other ability
/// is done after it.
#[inline]
pub(in super::super) fn shaped(ab: &Ability<'_>) -> bool {
    ab.mana && !ab.tap && ab.cost != [0; 8] && !costs::removes_self(ab)
}

/// Where an ability of the permanent in `slot` is tested: in a cast's or a
/// non-mana activation's payment window (CR 601.2g, 602.2b, 605.3a), in the
/// window a mana ability poses for its own cost ([`opens`]) of that permanent
/// or of another, or elsewhere.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Window,
    Own,
    Fed,
    Out,
}

fn place<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Place {
    let Some(t) = cx.top() else {
        return Place::Out;
    };
    match t.kind {
        FrameKind::Cast if t.pc == crate::control::cast::stage::MANA => Place::Window,
        FrameKind::Activate if t.pc == super::super::stage::MANA => {
            let at = usize::from(t.at);
            let src = ObjRef::from_u32(cx.read(at + OBJ, 4) as u32).slot;
            match cx.read(at + FLAGS, 1) as u8 & flag::NO_STACK != 0 {
                true if src == slot => Place::Own,
                true => Place::Fed,
                false => Place::Window,
            }
        }
        _ => Place::Out,
    }
}

/// Whether `seat` may pay the mana cost of `ab`, a [`shaped`] ability of the
/// permanent in `slot`: never in the window that permanent's own mana ability
/// poses (its abilities wait for that one to be paid, so none is activated
/// twice before its limit is marked, CR 602.5b); else as [`super::pays`], and
/// in a cast's or a non-mana activation's window also when [`listed`]. In a
/// mana ability's own window none is let in unpaid, so such windows never nest.
#[cold]
#[inline(never)]
pub(in super::super) fn pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    af: &mut super::Afford,
) -> Result<bool, StepError> {
    let at = place(cx, slot);
    if at == Place::Own {
        return Ok(false);
    }
    if super::pays(cx, seat, slot, ab, af)? {
        return Ok(true);
    }
    let Some(top) = cx.top().filter(|_| at == Place::Window) else {
        return Ok(false);
    };
    let win = Win {
        bar: crate::control::pay::bar(cx, top)?,
        admit: crate::control::admit::admit(cx, top)?,
        total: cx.read_plan(usize::from(top.at)),
    };
    listed(cx, seat, (slot, ab), &win)
}

/// The payment window a [`listed`] ability is tested in: what it bars, the
/// units it admits and its locked total.
struct Win {
    bar: Bar,
    admit: u128,
    total: WidePips,
}

/// Whether a payment window lists mana ability `ab` of the permanent in `slot`
/// though `seat`'s pool does not pay its mana cost: it is [`shaped`], and
/// another ready mana ability of `seat` with no mana cost must sacrifice that
/// permanent ([`sacrifices`]) and adds mana that, with the pool, pays the cost,
/// and the window's total stays payable ([`keeps`]) (CR 605.3a, 113.7a). Never
/// when the cost this window pays still needs that permanent (CR 118.3).
/// Engine point `sac-fed-filter-unlisted`: wrong, never.
#[cold]
#[inline(never)]
fn listed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, ab): (u16, &Ability<'_>),
    win: &Win,
) -> Result<bool, StepError> {
    if !shaped(ab) || gx_state::mutant::on("sac-fed-filter-unlisted") {
        return Ok(false);
    }
    // CR 118.3: the cost paid here still needs this permanent, so no helper may sacrifice it.
    // Engine point (wrong): one may.
    if win.bar.bars_victim(slot) && !gx_state::mutant::on("sac-fed-filter-of-a-kept-source") {
        return Ok(false);
    }
    let admit = crate::control::admit::listing(cx, seat, slot, Some(ab))?;
    let pool = mana::pool(cx.g, seat);
    let prog = cx.env.derive.prog;
    let mut found = false;
    walk(cx, seat, true, true, |cx, s, mut want| {
        while want != 0 && s != slot {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some(other) = ability_of(cx.g, &*cx.d, prog, s, i) else {
                break;
            };
            // A helper with a mana cost of its own is left out: its cost
            // would need this test again.
            if !(other.mana && other.cost == [0; 8] && sacrifices(cx, seat, (s, &other), slot))
                || !try_ready(cx, seat, s, &other, true)?
            {
                continue;
            }
            let mut cells = pool;
            let src = (chosen_ty(cx, s), mana::slot_is_snow(&*cx.d, s));
            merge_all(cx, &mut cells, &other, seat, Some(s), src);
            if mana::plan(&cells, &ab.cost, admit).is_some()
                && keeps(cx, (seat, win), (slot, ab), (s, &other))?
            {
                found = true;
                return Ok(false);
            }
        }
        Ok(true)
    })?;
    Ok(found)
}

/// Whether the window `win` still pays its locked total after `ab` of the
/// permanent in `slot` is activated and its cost paid by `other` of the
/// permanent in `s` sacrificing it: the potential of every other source (the
/// pool with it, less what the window bars) with `other`'s yield and `ab` as a
/// coupled entry (its yield, once, for its cost paid by the rest) pays that
/// total (CR 601.2g, 605.3a). As for a sacrificing source the window lists
/// (`sacrifice`), the step cannot be taken back, so one that leaves the total
/// unpayable is not offered; an `ab` of more than one yield word is not.
fn keeps<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, win): (u8, &Win),
    (slot, ab): (u16, &Ability<'_>),
    (s, other): (u16, &Ability<'_>),
) -> Result<bool, StepError> {
    let mut sup = Supply::of([0; unit::CELLS]);
    let skip = [Some(slot), Some(s), win.bar.reserved(), None];
    let without = (skip, win.bar.lost.as_ref(), win.bar.outer_reserved());
    try_potential_into_without_life(cx, seat, without, win.bar.spends(0), (&mut sup, None, None))?;
    let src = (chosen_ty(cx, s), mana::slot_is_snow(&*cx.d, s));
    merge_all(cx, &mut sup.cells, other, seat, Some(s), src);
    let mut adds = [0u32; unit::CELLS];
    let src = (chosen_ty(cx, slot), mana::slot_is_snow(&*cx.d, slot));
    merge_all(cx, &mut adds, ab, seat, Some(slot), src);
    let mut words = adds.into_iter().filter(|&w| unit::count(w) > 0);
    let one = match (words.next(), words.next()) {
        (Some(w), None) => sup.coupled.push(ab.cost, w),
        _ => false,
    };
    Ok(one && mana::pays(&sup, &win.total, win.admit))
}

/// Whether a sacrifice leg of `other`, an ability of the permanent in `s`,
/// must take the permanent in `slot`: it takes one permanent and that is its
/// only candidate (CR 118.3, 701.21a). With another candidate the window's
/// order (that one sacrificed first, the mana floated) pays the same.
fn sacrifices<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (s, other): (u16, &Ability<'_>),
    slot: u16,
) -> bool {
    let kinds = |l: &&Leg| matches!(l.kind, leg::SACRIFICE | leg::SACRIFICE_OTHER);
    let mut legs = other.costs.iter().filter(kinds);
    let (Some(l), None) = (legs.next(), legs.next()) else {
        return false;
    };
    let (mut hit, mut others) = (false, false);
    costs::each_unordered(cx, l, (seat, s, false, None, None), |c| {
        hit |= c == slot;
        others |= c != slot;
        !others
    });
    l.n == 1 && hit && !others
}

/// Whether the `Activate` frame `f` of mana ability `ab` poses a window for its
/// own mana cost (CR 601.2g, 605.3a) in place of paying it from the pool: the
/// pool does not pay the cost, and it was begun with priority ([`first`]) or in the
/// payment of a cast or an activation, whose window lists it before its mana is there
/// (CR 602.2b). Where the pool pays, [`crate::control::pay::finish::waits`] says it.
#[inline]
pub(in super::super) fn opens<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    ab: &Ability<'_>,
) -> Result<bool, StepError> {
    if ab.cost == [0; 8] {
        return Ok(false);
    }
    let held = |p: FrameRef| p.kind == FrameKind::Priority;
    let inside = crate::control::pay::finish::inside(cx, f);
    if !shaped(ab) && !inside && !cx.frame(f.below).is_some_and(held) {
        return Ok(false);
    }
    Ok(!crate::control::pay::pool_pays(cx, f, seat)?)
}
