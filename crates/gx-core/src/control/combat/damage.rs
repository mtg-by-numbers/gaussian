//! `gx-core::control::combat::damage`: the `CombatDamage` frame (CR 510).
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md) "Damage assignment".
//!
//! One frame per combat damage step. Attackers assign in row (slot) order,
//! then blockers (CR 510.1): an unblocked attacker deals its power to the
//! player or planeswalker it attacks (none once that is gone, 506.4c); a
//! blocked one divides it among its live blockers, a trampler also onto what
//! it attacks, as its controller chooses ([`super::assign`]: one `Choose`
//! per open amount, 510.1c, 702.19b; none once every blocker has left,
//! 509.1h, 702.19d); a blocker deals its power to the attacker it blocks
//! (510.1d). Every assignment is one `exec::damage` row with the combat
//! flag, and the whole step is one `act` call (CR 510.2; gx-d2a8's
//! interface), so damage prevention, shields and commander damage (903.10a:
//! only combat damage) apply there. Lethal damage is then the `Sba` frame's,
//! at the step's priority (510.3).
//!
//! The `DEAL` stage walks the step's assignments; at an open amount it
//! pushes that `Choose` and runs again once it pops (the amounts wait in the
//! frame), and only a walk with nothing open is staged and proposed, so a
//! step with no choice emits what it did before the choice existed.

use core::mem::offset_of;

use gx_state::event::emit::{combat_at, combat_flag, combat_header_flag, combat_role};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameHeader;
use gx_state::store::d10_combat::{Combatant, FrameDamage};
use gx_view::chars;
use gx_view::derive::Buffer;

use super::assign::Walk;
use super::{Unit, kw};
use crate::control::step::{Proposed, propose, stage};
use crate::control::{Ctx, Flow, FrameKind, FrameRef, GameStore, StepError};

/// The frame's stages (its header `pc`).
pub mod pc {
    /// Decide the step: first-strike (snapshot, then a second step) or regular.
    pub const ASSIGN: u16 = 0;
    /// Assign and deal (one batch).
    pub const DEAL: u16 = 1;
    /// Pop.
    pub const POP: u16 = 2;
    /// Snapshot the first-strike rows (CR 510.4), after the combatant
    /// check: a check that waits in a `Replace` frame resumes here, so the
    /// snapshot is never skipped.
    pub const SNAP: u16 = 3;
}

/// `step` operand: the first-strike combat damage step (CR 510.4).
pub const FIRST: u8 = 0;
/// `step` operand: the regular combat damage step (CR 510.4).
pub const REGULAR: u8 = 1;

const H: usize = FrameHeader::SIZE;
const STEP: usize = offset_of!(FrameDamage, step);
const NO_ROW: u16 = 0xFFFF;

/// Pushes the frame for the regular damage step (CR 510).
pub fn push<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<u16, StepError> {
    let mut body = [0u8; FrameDamage::SIZE - H];
    if let Some(b) = body.get_mut(STEP - H) {
        *b = REGULAR;
    }
    // The amount array: one slot per block pair, then one per row (`assign`).
    let size = super::assign::frame_size(super::n_pairs(cx.g), super::n_rows(cx.g));
    cx.push_sized(FrameKind::CombatDamage, size, pc::ASSIGN, 0, &body)
}

/// The frame's handler: the stage moves on before a batch is proposed, so
/// a batch suspended in a `Replace` frame is never proposed again.
#[inline(never)]
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    match f.pc {
        pc::ASSIGN => {
            cx.set_pc(f.at, pc::SNAP)?;
            // 506.4: a combatant that is no longer one leaves first (F7).
            if super::check(cx, f.at)? == Proposed::Suspended {
                return Ok(Flow::Continue);
            }
            cx.set_pc(f.at, pc::DEAL)?;
            snapshot(cx, f)?;
        }
        pc::SNAP => {
            cx.set_pc(f.at, pc::DEAL)?;
            snapshot(cx, f)?;
        }
        pc::DEAL => match deal(cx, f)? {
            // 510.1c, 702.19b: an open amount; this stage runs again after it.
            Walk::Ask(a) => super::assign::ask(cx, f.at, &a)?,
            Walk::Done(k) => {
                cx.set_pc(f.at, pc::POP)?;
                propose(cx, f.at, k)?;
            }
        },
        _ => cx.pop()?,
    }
    Ok(Flow::Continue)
}

/// CR 510.4: when no first step ran this combat and a live combatant has
/// first or double strike, this step is the first-strike step: one batch
/// snapshots those rows (`CombatSnap`, 03 ordinal 70) and inserts a second
/// combat damage step after this one (`AddStep`, 500.8).
fn snapshot<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let flags =
        cx.g.regions()
            .combat
            .get(combat_at::FLAGS)
            .copied()
            .unwrap_or(0);
    if flags & combat_header_flag::FIRST_STEP != 0 {
        return Ok(());
    }
    super::pull(cx)?;
    let mut k = 0;
    for i in 0..super::n_rows(cx.g) {
        let Some(c) = super::row(cx.g, i) else {
            continue;
        };
        let fighter =
            super::is(cx.g, &c, combat_role::ATTACKER) || super::is(cx.g, &c, combat_role::BLOCKER);
        if fighter
            && unit_of(cx, c.obj).is_some_and(|u| u.any(kw::FIRST_STRIKE | kw::DOUBLE_STRIKE))
        {
            stage(cx, k, Event::new(K::CombatSnap, 0).with_a(c.obj))?;
            k += 1;
        }
    }
    if k == 0 {
        return Ok(());
    }
    cx.set(f.at as usize + STEP, 1, u64::from(FIRST))?;
    let d = u32::from(crate::control::step::id::DAMAGE);
    stage(cx, k, Event::new(K::AddStep, 0).with_c(d | d << 8))?;
    propose(cx, f.at, k + 1)?;
    Ok(())
}

/// Whether row `c` deals damage in step `step` (CR 510.4): in the first
/// step the snapshot rows; in the regular step the rest, plus every row
/// with double strike now (702.4b).
pub(super) fn deals(c: &Combatant, u: &Unit, step: u8) -> bool {
    let snap = c.flags & combat_flag::FS_SNAP != 0;
    if step == FIRST {
        snap || victim_point()
    } else if snap {
        // Engine point (CR 702.4): wrong, double strike read as first strike.
        (u.any(kw::DOUBLE_STRIKE)
            && !shadow_point(u)
            && !gx_state::mutant::on("double-strike-read-as-first-strike"))
            || gx_state::mutant::on("first-strike-deals-again")
            || lost_double_point(u)
    } else {
        !late_first_point(u)
    }
}

/// Engine point (CR 702.7b, 702.4b): wrong, every creature deals damage in
/// the first-strike step. Debug builds only.
#[cold]
fn victim_point() -> bool {
    gx_state::mutant::on("first-strike-victim-strikes-back")
}

/// Engine point (CR 702.4d): wrong, a first striker that gains double strike
/// deals no damage a second time. Debug builds only.
#[cold]
fn shadow_point(u: &Unit) -> bool {
    gx_state::mutant::on("first-strike-shadows-double-strike") && u.any(kw::FIRST_STRIKE)
}

/// Engine point (CR 702.4c): wrong, a creature that lost double strike after
/// the first step deals damage again. Debug builds only.
#[cold]
fn lost_double_point(u: &Unit) -> bool {
    gx_state::mutant::on("lost-double-strike-still-deals") && !u.any(kw::FIRST_STRIKE)
}

/// Engine point (CR 702.7c): wrong, a creature that gains first strike after
/// the first step deals no damage in the regular step. Debug builds only.
#[cold]
fn late_first_point(u: &Unit) -> bool {
    gx_state::mutant::on("late-first-strike-deals-nothing") && u.any(kw::FIRST_STRIKE)
}

/// The step (`FIRST` or `REGULAR`) of the damage frame at `at`.
pub(super) fn step_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
) -> u8 {
    cx.read(at as usize + STEP, 1) as u8
}

/// Stages every assignment of this step for one batch, or stops at the
/// first open amount (attackers in row order).
fn deal<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Walk, StepError> {
    let step = step_of(cx, f.at);
    super::pull(cx)?;
    let mut k = 0;
    for i in 0..super::n_rows(cx.g) {
        let Some(c) = super::row(cx.g, i) else {
            continue;
        };
        if super::is(cx.g, &c, combat_role::ATTACKER) {
            match super::assign::attacker(cx, f.at, (i, &c), k, step, true)? {
                Walk::Done(n) => k = n,
                ask @ Walk::Ask(_) => return Ok(ask),
            }
        }
    }
    for i in 0..super::n_rows(cx.g) {
        let Some(c) = super::row(cx.g, i) else {
            continue;
        };
        // Engine point (CR 703.4m): wrong, combat damage is dealt one creature
        // at a time, attackers first: a blocker their damage destroys deals none.
        if gx_state::mutant::on("damage-in-sequence") && killed_first(cx, &c, k) {
            continue;
        }
        if super::is(cx.g, &c, combat_role::BLOCKER) {
            match super::assign::blocker(cx, f.at, (i, &c), k, step, true)? {
                Walk::Done(n) => k = n,
                ask @ Walk::Ask(_) => return Ok(ask),
            }
        }
    }
    Ok(Walk::Done(k))
}

/// Whether the first `k` staged damage rows are lethal to row `c`'s creature
/// ([`deal`]'s engine point, CR 703.4m).
#[cold]
fn killed_first<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    c: &Combatant,
    k: usize,
) -> bool {
    let Some(u) = unit_of(cx, c.obj) else {
        return false;
    };
    let rows = cx.env.staged.get(..k).unwrap_or(&[]);
    let hit: u32 = rows.iter().filter(|e| e.b == c.obj).map(|e| e.c()).sum();
    hit + u32::from(u.damage) >= u.toughness.max(0) as u32
}

/// The combat damage `u` deals (CR 510.1a): its power, or its toughness when
/// a rule says so (CR 510.1c, 609.4), never below 0; none while an effect says
/// it assigns none. A power below 0 may be read as positive ([`as_positive`]). A game whose program has
/// no rule reads the power and nothing else.
#[inline]
pub(super) fn dealt<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
) -> u32 {
    // Engine point (CR 120.2a): wrong, every creature deals combat damage equal
    // to its toughness.
    if super::checks::assigns_none(cx, u.obj) {
        return 0;
    }
    let rule = gx_state::mutant::on("combat-damage-is-toughness")
        || cx.env.derive.prog.has_rules()
            && (by_toughness(cx, u) || gx_state::mutant::on("toughness-damage-sticks"));
    if u.power < 0 && !rule && as_positive(cx, u) {
        return u32::from(u.power.unsigned_abs());
    }
    chars::combat_damage(i32::from(u.power), i32::from(u.toughness), rule)
}

/// Whether `u`, whose power is below 0, says that it assigns combat damage as though that were positive (CR 510.1a,
/// 609.4).
#[cold]
#[inline(never)]
pub fn as_positive<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
) -> bool {
    use gx_prog::player_rule::kind::POSITIVE_POWER;
    let (prog, v) = (cx.env.derive.prog, cx.d.view());
    let si = usize::from(u.obj.slot);
    // Engine point (CR 510.1a): wrong, a power below 0 assigns none.
    !gx_state::mutant::on("negative-power-assigns-none")
        && crate::control::player_rules::names_object(prog, cx.g, &v, POSITIVE_POWER, si)
}

/// Whether a rule makes `u` assign combat damage by its toughness.
#[cold]
#[inline(never)]
fn by_toughness<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
) -> bool {
    chars::toughness_damage(&cx.d.view(), usize::from(u.obj.slot))
}

pub(super) fn unit_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    obj: u32,
) -> Option<Unit> {
    let s = gx_state::store::resolve(cx.g.regions().slots, ObjRef::from_u32(obj))?;
    super::unit(cx, s as usize)
}

/// The live blockers of attacker row `i`.
pub(super) fn live_blockers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    i: usize,
) -> usize {
    (0..super::n_pairs(cx.g))
        .filter(|&p| pair_blocker(cx, p, i).is_some())
        .count()
}

/// Pair `p`'s blocker when the pair blocks attacker row `i` and the blocker
/// is still a live blocking creature.
pub(super) fn pair_blocker<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    p: usize,
    i: usize,
) -> Option<(Unit, u32)> {
    let pr = super::pair(cx.g, p)?;
    if pr.attacker as usize != i || pr.blocker == NO_ROW {
        return None;
    }
    let b = super::row(cx.g, pr.blocker as usize)?;
    if !super::is(cx.g, &b, combat_role::BLOCKER) {
        return None;
    }
    unit_of(cx, b.obj).map(|u| (u, b.obj))
}

/// The live attackers blocked by blocker row `i`.
pub(super) fn live_attackers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    i: usize,
) -> usize {
    (0..super::n_pairs(cx.g))
        .filter(|&p| pair_attacker(cx, p, i).is_some())
        .count()
}

/// Pair `p`'s attacker when the pair has blocker row `i` and the attacker is
/// still a live attacking creature (CR 510.1d).
pub(super) fn pair_attacker<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    p: usize,
    i: usize,
) -> Option<(Unit, u32)> {
    let pr = super::pair(cx.g, p)?;
    if pr.blocker as usize != i || pr.attacker == NO_ROW {
        return None;
    }
    let a = super::row(cx.g, pr.attacker as usize)?;
    if !super::is(cx.g, &a, combat_role::ATTACKER) {
        return None;
    }
    unit_of(cx, a.obj).map(|u| (u, a.obj))
}

/// What an unblocked attacker's target receives damage as: a live seat, or
/// a planeswalker still on the battlefield (CR 506.4c, 510.1b).
pub(super) fn recipient<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: u32,
) -> Option<u32> {
    if (t as usize) < cx.seats() {
        // Engine point (CR 510.1b): the damage goes to the attacking seat.
        let t = if gx_state::mutant::on("unblocked-hits-its-controller") {
            u32::from(crate::control::step::active(cx.g))
        } else {
            t
        };
        // CR 800.4e: a seat that left is dealt none (engine point there).
        let here = cx.live_mask() & (1 << t) != 0 || crate::act::damage_to_leaver();
        return here.then_some(t);
    }
    // CR 506.4c: an object receives it only while its `ATTACKED` row is in
    // combat (the combat check drops the row when it stops being one).
    // A blocker that stopped being a planeswalker or battle keeps its row but
    // is no longer attacked (CR 506.4d).
    let u = unit_of(cx, t)?;
    (u.types & (super::ty::PLANESWALKER | super::ty::BATTLE) != 0
        && super::defended::is_attacked(&cx.g.regions(), u.obj.to_u32()))
    .then_some(u.obj.to_u32())
}
