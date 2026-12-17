//! Kicked-spell target checks for [`super::spell_routine`] (CR 702.33g).
//!
//! A plain target read only when the spell was kicked becomes a
//! `TargetKind::KickedOnly` slot ([`promote`]: a bargained spell reads the same
//! bits, CR 702.166d), or is refused (`engine:kicked target`) when it cannot
//! (not a trailing slot, not a plain player, object or any-target kind). A
//! `KickedOnly` slot is the built form and must be read only inside the
//! then-branch of `Cond::Kicked`, in a plain (not modal, not divided) spell.

use gx_ir::effect::{Body, Effect, Target, TargetBase, TargetKind};
use gx_ir::flow::Cond;

use crate::filter::Refusal;
use crate::routine;

/// Whether condition `c` tests whether the spell was kicked (CR 702.33d, 702.33f).
fn cond_mentions_kick(c: &gx_ir::flow::Cond) -> bool {
    use gx_ir::flow::Cond;
    match c {
        Cond::Kicked | Cond::KickedWith(_) => true,
        Cond::Not(x) | Cond::OnEvent(x) => cond_mentions_kick(x),
        Cond::All(v) | Cond::Any(v) => v.iter().any(cond_mentions_kick),
        Cond::Compare(_, _, _) | Cond::Is(_, _) | Cond::Paid(_) | Cond::GiftPromised => false,
        // CR 601.2a, 603.2: the zone the event's spell was cast from.
        Cond::SpellCastFrom(_) => false,
        // Seam M1-IR2 (M1L-17, M1L-22): none reads a kick.
        Cond::OpponentHasMore(_)
        | Cond::Monarch(_)
        | Cond::MaxSpeed(_)
        | Cond::AttacksEnchanted(_)
        | Cond::DayNight(_)
        | Cond::FlipWon
        | Cond::HighestAmong(..)
        | Cond::SubjectHadCounters
        | Cond::SubjectCounters(..)
        | Cond::EventSubjectIs(_) => false,
        // Seam M1-combat (M1Z-8), M1P-0b: the turn's step and its active player.
        Cond::DuringStep(_)
        | Cond::ActivePlayerIs(_)
        | Cond::OpponentHistory(..)
        | Cond::OpponentCounters(..)
        | Cond::OpponentCount(..) => false,
        // CR 702.30a, 702.74a: the echo-due mark and the alternative cost read no kick.
        Cond::EchoDue
        | Cond::AltCostPaid
        | Cond::SourceCast(_)
        | Cond::Renowned
        | Cond::TributeNotPaid
        | Cond::DefenderHasMostLife
        | Cond::DefenderCount(..) => false,
    }
}

/// Target mask of a `GainControlThen` recipient and permanent.
fn gain_mask(p: gx_ir::filter::PlayerRef, o: gx_ir::filter::ObjRef) -> u8 {
    let om = match o {
        gx_ir::filter::ObjRef::Target(i) if i < 8 => 1u8 << i,
        _ => 0,
    };
    routine::targets::player_mask(p) | om
}

/// Records target mask `m`: always in `kicked`, and in `uncond` outside kick branches.
fn kicked_mask(m: u8, in_kicked: bool, kicked: &mut u8, uncond: &mut u8) {
    if !in_kicked {
        *uncond |= m;
    }
    *kicked |= m;
}

/// Walks `list` collecting target-index bitmasks `kicked` (used inside a
/// kick-gated branch) and `uncond` (used unconditionally outside every
/// kick-gated branch, or in both branches of a kick-gated `If`).
fn walk_kicked_targets(
    list: &[gx_ir::effect::Effect],
    in_kicked: bool,
    kicked: &mut u8,
    uncond: &mut u8,
) {
    use gx_ir::effect::Effect;
    for e in list {
        match e {
            Effect::If {
                cond,
                then,
                otherwise,
            } => {
                let cm = routine::targets::cond_mask(cond);
                if in_kicked || cond_mentions_kick(cond) {
                    *kicked |= cm;
                } else {
                    *uncond |= cm;
                }
                if in_kicked {
                    walk_kicked_targets(then, true, kicked, uncond);
                    walk_kicked_targets(otherwise, true, kicked, uncond);
                } else if cond_mentions_kick(cond) {
                    let (mut tk, mut tu) = (0u8, 0u8);
                    let (mut ek, mut eu) = (0u8, 0u8);
                    walk_kicked_targets(then, false, &mut tk, &mut tu);
                    walk_kicked_targets(otherwise, false, &mut ek, &mut eu);
                    // Targets used unconditionally in both branches are required
                    // whether or not the spell was kicked.
                    *uncond |= tu & eu;
                    *kicked |= tk | tu | ek | eu;
                } else {
                    walk_kicked_targets(then, false, kicked, uncond);
                    walk_kicked_targets(otherwise, false, kicked, uncond);
                }
            }
            Effect::May(v) | Effect::MayOnceEachTurn(v) => {
                walk_kicked_targets(v, in_kicked, kicked, uncond)
            }
            Effect::MayBy(p, v) => {
                kicked_mask(routine::targets::player_mask(*p), in_kicked, kicked, uncond);
                walk_kicked_targets(v, in_kicked, kicked, uncond);
            }
            Effect::MayByElse(p, arms) => {
                kicked_mask(routine::targets::player_mask(*p), in_kicked, kicked, uncond);
                arms.iter()
                    .for_each(|v| walk_kicked_targets(v, in_kicked, kicked, uncond));
            }
            Effect::GainControlThen(p, o, v) => {
                kicked_mask(gain_mask(*p, *o), in_kicked, kicked, uncond);
                walk_kicked_targets(v, in_kicked, kicked, uncond);
            }
            Effect::ChooseOne(arms) | Effect::MayElse(arms) | Effect::MayCast(arms) => {
                arms.iter()
                    .for_each(|v| walk_kicked_targets(v, in_kicked, kicked, uncond));
            }
            Effect::ChooseAmong(lists) | Effect::ChooseSubset(lists) => {
                lists
                    .iter()
                    .for_each(|v| walk_kicked_targets(v, in_kicked, kicked, uncond));
            }
            Effect::ForEachPlayer(x) => walk_kicked_targets(&x.body, in_kicked, kicked, uncond),
            Effect::Modal(m) => {
                for (_, v) in &m.modes {
                    walk_kicked_targets(v, in_kicked, kicked, uncond);
                }
            }
            Effect::ModalPick(p) | Effect::ModalCommander(p) => {
                for (_, v) in &p.modal.modes {
                    walk_kicked_targets(v, in_kicked, kicked, uncond);
                }
            }
            Effect::ModalWeighted(p) => {
                for (_, v) in &p.pick.modal.modes {
                    walk_kicked_targets(v, in_kicked, kicked, uncond);
                }
            }
            other => {
                let m = routine::targets::mask(core::slice::from_ref(other));
                if in_kicked {
                    *kicked |= m;
                } else {
                    *uncond |= m;
                }
            }
        }
    }
}

/// The targets of `b` with every slot read only inside a kicked branch marked
/// [`TargetKind::KickedOnly`] (CR 702.33g, 702.166d: chosen only when the spell
/// was kicked or bargained), or `None` when no slot is, or when the marked
/// slots would not be the trailing ones, or one is no plain or `UpTo` kind.
/// An `UpTo` slot promoted here keeps its optional and continuation bits in
/// `Row::up_to`, which `parts::spell_routine` reads from `&b.targets`.
pub(super) fn promote(b: &Body) -> Option<Vec<Target>> {
    if b.targets.is_empty() {
        return None;
    }
    let (mut kicked, mut uncond) = (0u8, 0u8);
    walk_kicked_targets(&b.effects, false, &mut kicked, &mut uncond);
    let gated = kicked & !uncond;
    let first = (0..b.targets.len().min(8)).find(|i| gated & (1 << i) != 0)?;
    let mut out = b.targets.clone();
    for (i, t) in out.iter_mut().enumerate().skip(first) {
        let base = match t.kind {
            TargetKind::Player => TargetBase::Player,
            TargetKind::Object(z) => TargetBase::Object(z),
            TargetKind::Any => TargetBase::Any,
            TargetKind::UpTo(b, _) => b,
            _ => return None,
        };
        if i >= 8 || gated & (1 << i) == 0 {
            return None;
        }
        t.kind = TargetKind::KickedOnly(base);
    }
    Some(out)
}

/// Refuses a spell whose targets include one referenced only inside a kicked
/// branch that [`promote`] left plain (`engine:kicked target`).
fn check_kicked_targets(b: &Body, only: u8) -> Result<(), Refusal> {
    if b.targets.is_empty() {
        return Ok(());
    }
    let (mut kicked, mut uncond) = (0u8, 0u8);
    walk_kicked_targets(&b.effects, false, &mut kicked, &mut uncond);
    if (kicked & !uncond & !only) != 0 {
        return Err("engine:kicked target".into());
    }
    Ok(())
}

/// Where a walk is: outside every kick branch, inside a `Cond::Kicked`
/// then-branch, or inside a `Cond::KickedWith` then-branch.
#[derive(Clone, Copy, PartialEq)]
enum Ctx {
    Outside,
    Kicked,
    With,
}

/// Adds `m` to the mask `ctx` collects.
fn put(ctx: Ctx, outside: &mut u8, with: &mut u8, m: u8) {
    match ctx {
        Ctx::Outside => *outside |= m,
        Ctx::With => *with |= m,
        Ctx::Kicked => {}
    }
}

/// Collects the target indexes read outside any kick branch and read inside a
/// `KickedWith` branch.
fn walk_only(list: &[Effect], ctx: Ctx, outside: &mut u8, with: &mut u8) {
    for e in list {
        match e {
            Effect::If {
                cond,
                then,
                otherwise,
            } => {
                put(ctx, outside, with, routine::targets::cond_mask(cond));
                let inner = match (cond, ctx) {
                    (Cond::Kicked, Ctx::Outside) => Ctx::Kicked,
                    (Cond::KickedWith(_), Ctx::Outside) => Ctx::With,
                    _ => ctx,
                };
                walk_only(then, inner, outside, with);
                walk_only(otherwise, ctx, outside, with);
            }
            Effect::May(v) | Effect::MayOnceEachTurn(v) => walk_only(v, ctx, outside, with),
            Effect::MayBy(p, v) => {
                put(ctx, outside, with, routine::targets::player_mask(*p));
                walk_only(v, ctx, outside, with);
            }
            Effect::MayByElse(p, arms) => {
                put(ctx, outside, with, routine::targets::player_mask(*p));
                arms.iter().for_each(|v| walk_only(v, ctx, outside, with));
            }
            Effect::GainControlThen(p, o, v) => {
                put(ctx, outside, with, gain_mask(*p, *o));
                walk_only(v, ctx, outside, with);
            }
            Effect::ChooseOne(arms) | Effect::MayElse(arms) | Effect::MayCast(arms) => {
                arms.iter().for_each(|v| walk_only(v, ctx, outside, with));
            }
            Effect::ChooseAmong(lists) | Effect::ChooseSubset(lists) => {
                for v in lists {
                    walk_only(v, ctx, outside, with);
                }
            }
            Effect::ForEachPlayer(x) => walk_only(&x.body, ctx, outside, with),
            Effect::Modal(m) => {
                for (_, v) in &m.modes {
                    walk_only(v, ctx, outside, with);
                }
            }
            Effect::ModalPick(p) | Effect::ModalCommander(p) => {
                for (_, v) in &p.modal.modes {
                    walk_only(v, ctx, outside, with);
                }
            }
            Effect::ModalWeighted(p) => {
                for (_, v) in &p.pick.modal.modes {
                    walk_only(v, ctx, outside, with);
                }
            }
            other => put(
                ctx,
                outside,
                with,
                routine::targets::mask(core::slice::from_ref(other)),
            ),
        }
    }
}

/// Whether any effect at any depth of `list` is a modal choice.
fn has_modes(list: &[Effect]) -> bool {
    list.iter().any(|e| match e {
        Effect::Modal(_)
        | Effect::ModalPick(_)
        | Effect::ModalCommander(_)
        | Effect::ModalWeighted(_) => true,
        Effect::If {
            then, otherwise, ..
        } => has_modes(then) || has_modes(otherwise),
        Effect::May(v)
        | Effect::MayBy(_, v)
        | Effect::MayOnceEachTurn(v)
        | Effect::GainControlThen(_, _, v) => has_modes(v),
        Effect::ChooseOne(arms)
        | Effect::MayElse(arms)
        | Effect::MayCast(arms)
        | Effect::MayByElse(_, arms) => arms.iter().any(|v| has_modes(v)),
        Effect::ChooseAmong(lists) | Effect::ChooseSubset(lists) => {
            lists.iter().any(|v| has_modes(v))
        }
        Effect::ForEachPlayer(x) => has_modes(&x.body),
        _ => false,
    })
}

/// The kicked-target checks of a spell body: the plain-target refusal, then
/// the placement of every `KickedOnly` slot (CR 702.33g).
pub(super) fn check(b: &Body, targets: &[Target]) -> Result<(), Refusal> {
    let mut only = 0u8;
    for (i, t) in targets.iter().enumerate() {
        if i < 8 && matches!(t.kind, TargetKind::KickedOnly(_)) {
            only |= 1 << i;
        }
    }
    check_kicked_targets(b, only)?;
    if only == 0 {
        return Ok(());
    }
    if has_modes(&b.effects) {
        return Err("compile:kicked target in modes".into());
    }
    if routine::targets::share_mask(&b.effects) != 0 {
        return Err("compile:kicked target divided".into());
    }
    let (mut outside, mut with) = (0u8, 0u8);
    walk_only(&b.effects, Ctx::Outside, &mut outside, &mut with);
    if outside & only != 0 {
        return Err("compile:kicked target outside kick".into());
    }
    if with & only != 0 {
        return Err("engine:kicked target with".into());
    }
    Ok(())
}
