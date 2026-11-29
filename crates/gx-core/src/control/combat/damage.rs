//! `gx-core::control::combat::damage`: the `CombatDamage` frame (CR 510).
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md) "Damage assignment".
//!
//! One frame per combat damage step. Attackers assign in row (slot) order,
//! then blockers (CR 510.1): an unblocked attacker deals its power to the
//! player or planeswalker it attacks (none once that is gone, 506.4c); a
//! blocked one deals it to its blockers (none once all have left, 509.1h,
//! 510.1c); a blocker deals its power to the attacker it blocks (510.1d).
//! Every assignment is one `exec::damage` row with the combat flag, and the
//! whole step is one `act` call (CR 510.2; gx-d2a8's interface), so damage
//! prevention, shields and commander damage (903.10a: only combat damage)
//! apply there. Lethal damage is then the `Sba` frame's, at the step's
//! priority (510.3).
//!
//! **Stand-ins.** With several blockers, the attacker's damage goes to them
//! in block-pair order, lethal (toughness less damage marked) to each but the
//! last, the rest to the last: the attacking seat's own division (510.1c, a
//! `Choose` per recipient in 10) is not built. Only the regular step runs:
//! first and double strike are unreadable (see [`super`]), so no `fs_snap`
//! bit is ever set.

use core::mem::offset_of;

use gx_state::event::EmitStore;
use gx_state::event::emit::{combat_at, combat_flag, combat_header_flag, combat_role};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameHeader;
use gx_state::store::d10_combat::{Combatant, FrameDamage};

use super::{Unit, kw};
use crate::control::step::{Proposed, propose, stage};
use crate::control::{Ctx, Flow, FrameKind, FrameRef, GameStore, StepError};
use crate::exec;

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
    /// snapshot is never skipped (REVIEW-main-c078104 F13).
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
    cx.push(FrameKind::CombatDamage, pc::ASSIGN, &body)
}

/// The frame's handler: the stage moves on before a batch is proposed, so
/// a batch suspended in a `Replace` frame is never proposed again.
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
        pc::DEAL => {
            cx.set_pc(f.at, pc::POP)?;
            deal(cx, f)?;
        }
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
    super::pull(cx);
    let mut k = 0;
    for i in 0..super::n_rows(cx.g) {
        let Some(c) = super::row(cx.g, i) else {
            continue;
        };
        let role = c.flags & combat_role::MASK;
        let fighter = role == combat_role::ATTACKER || role == combat_role::BLOCKER;
        if fighter
            && super::is(cx.g, &c, role)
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
fn deals(c: &Combatant, u: &Unit, step: u8) -> bool {
    let snap = c.flags & combat_flag::FS_SNAP != 0;
    if step == FIRST {
        snap
    } else {
        !snap || u.any(kw::DOUBLE_STRIKE)
    }
}

/// Stages every assignment of this step and proposes them as one batch.
fn deal<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let step = cx.read(f.at as usize + STEP, 1) as u8;
    super::pull(cx);
    let mut k = 0;
    for i in 0..super::n_rows(cx.g) {
        let Some(c) = super::row(cx.g, i) else {
            continue;
        };
        if super::is(cx.g, &c, combat_role::ATTACKER) {
            k = attacker(cx, i, &c, k, step)?;
        }
    }
    for p in 0..super::n_pairs(cx.g) {
        k = blocker(cx, p, k, step)?;
    }
    propose(cx, f.at, k)?;
    Ok(())
}

fn unit_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    obj: u32,
) -> Option<Unit> {
    let s = gx_state::store::resolve(cx.g.regions().slots, ObjRef::from_u32(obj))?;
    super::unit(cx, s as usize)
}

/// Stages row `i`'s assignment from staged row `k`; returns the next free
/// row. Blocked: lethal damage to each blocker but the last in block order
/// (1 is lethal from a deathtouch source, 702.2c), the rest to the last; with
/// trample, lethal to every blocker and the rest to what it attacks
/// (702.19b, 702.19e with no blocker left).
fn attacker<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    i: usize,
    c: &Combatant,
    mut k: usize,
    step: u8,
) -> Result<usize, StepError> {
    let Some(u) = unit_of(cx, c.obj) else {
        return Ok(k);
    };
    let power = u.power.max(0) as u32;
    if power == 0 || !deals(c, &u, step) {
        return Ok(k);
    }
    let trample = u.any(kw::TRAMPLE);
    if c.flags & combat_flag::BLOCKED == 0 {
        if let Some(to) = recipient(cx, c.target) {
            stage(cx, k, exec::damage(c.obj, to, power, true))?;
            k += 1;
        }
        return Ok(k);
    }
    let mut left = power;
    let blockers = live_blockers(cx, i);
    let deathtouch = u.any(kw::DEATHTOUCH);
    let mut seen = 0;
    for p in 0..super::n_pairs(cx.g) {
        let Some((b, obj)) = pair_blocker(cx, p, i) else {
            continue;
        };
        seen += 1;
        let rest = (b.toughness.max(0) as u32).saturating_sub(b.damage as u32);
        let lethal = if deathtouch { rest.min(1) } else { rest };
        let n = if seen == blockers && !trample {
            left
        } else {
            lethal.min(left)
        };
        if n > 0 {
            stage(cx, k, exec::damage(c.obj, obj, n, true))?;
            k += 1;
        }
        left -= n;
    }
    if trample
        && left > 0
        && let Some(to) = recipient(cx, c.target)
    {
        stage(cx, k, exec::damage(c.obj, to, left, true))?;
        k += 1;
    }
    Ok(k)
}

/// The live blockers of attacker row `i`.
fn live_blockers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    i: usize,
) -> usize {
    (0..super::n_pairs(cx.g))
        .filter(|&p| pair_blocker(cx, p, i).is_some())
        .count()
}

/// Pair `p`'s blocker when the pair blocks attacker row `i` and the blocker
/// is still a live blocking creature.
fn pair_blocker<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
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

/// Pair `p`'s blocker deals its power to the attacker (CR 510.1d).
fn blocker<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    p: usize,
    k: usize,
    step: u8,
) -> Result<usize, StepError> {
    let Some(pr) = super::pair(cx.g, p) else {
        return Ok(k);
    };
    if pr.blocker == NO_ROW || first_pair_of(cx.g, pr.blocker) != Some(p) {
        return Ok(k);
    }
    let (Some(b), Some(a)) = (
        super::row(cx.g, pr.blocker as usize),
        super::row(cx.g, pr.attacker as usize),
    ) else {
        return Ok(k);
    };
    if !super::is(cx.g, &b, combat_role::BLOCKER) || !super::is(cx.g, &a, combat_role::ATTACKER) {
        return Ok(k);
    }
    let Some(u) = unit_of(cx, b.obj) else {
        return Ok(k);
    };
    let power = u.power.max(0) as u32;
    if power == 0 || !deals(&b, &u, step) {
        return Ok(k);
    }
    stage(cx, k, exec::damage(b.obj, a.obj, power, true))?;
    Ok(k + 1)
}

/// The first pair naming blocker row `row` (a blocker deals its damage once).
fn first_pair_of<G: EmitStore>(g: &mut G, row: u16) -> Option<usize> {
    (0..super::n_pairs(g)).find(|&p| super::pair(g, p).is_some_and(|x| x.blocker == row))
}

/// What an unblocked attacker's target receives damage as: a live seat, or
/// a planeswalker still on the battlefield (CR 506.4c, 510.1b).
fn recipient<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: u32,
) -> Option<u32> {
    if (t as usize) < cx.seats() {
        return (cx.live_mask() & (1 << t) != 0).then_some(t);
    }
    // CR 506.4c: an object receives it only while its `ATTACKED` row is in
    // combat (the combat check drops the row when it stops being one).
    let u = unit_of(cx, t)?;
    attacked(cx.g, u.obj.to_u32()).then_some(u.obj.to_u32())
}

/// Whether object `o` has a live `ATTACKED` row.
fn attacked<G: EmitStore>(g: &mut G, o: u32) -> bool {
    (0..super::n_rows(g)).any(|i| {
        super::row(g, i)
            .is_some_and(|c| c.obj == o && c.flags & combat_role::MASK == combat_role::ATTACKED)
    })
}
