//! `gx-front::lower::gift`: the gift lowering family (CR 702.174).
//!
//! The parser gives a gift as an `Ability::Gift` inside its presentation
//! wrapper: the gift instructions, and for an instant or sorcery the promised
//! and unpromised spell branches. A permanent's gift is given by an enters
//! trigger with the leading intervening "if the gift was promised"
//! (CR 702.174b, 603.4); a one-shot runs the gift before its own effects and
//! picks the promised branch only when the promise was made (CR 702.174j).
//! A promised-only target is a `TargetKind::GiftOnly` slot after every plain
//! one (CR 702.174m).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::ability::{announcement, instructions};
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::{Body, Effect, Target, TargetBase, TargetKind};
use gx_ir::filter::{Filter, ObjRef, Zone};
use gx_ir::flow::Cond;
use gx_ir::keyword::Keyword;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &["Ability::Gift"];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "gift/1";

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The abilities a printed gift `a` lowers to, or `None` when `a` (through
/// its presentation wrapper) is not a `Gift`.
pub fn abilities(a: &Value, one_shot: bool) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = field(args(a), "ability");
    }
    (kind(a) == Some("Gift")).then(|| lower(args(a), one_shot))
}

fn lower(a: &Value, one_shot: bool) -> Result<Vec<Ability>, Refusal> {
    let gift = programs(field(a, "gift"))?;
    let keyword = Ability::Keyword(Keyword::Gift);
    let mut out = vec![keyword];
    if one_shot {
        let (promised_targets, promised) = branch(field(a, "promised"))?;
        let (unpromised_targets, unpromised) = branch(field(a, "unpromised"))?;
        let targets = targets(&promised_targets, &unpromised_targets)?;
        out.push(Ability::Spell(Body {
            targets,
            effects: vec![
                // CR 702.174j: the gift is given first.
                Effect::If {
                    cond: Cond::GiftPromised,
                    then: gift,
                    otherwise: Vec::new(),
                },
                Effect::If {
                    cond: Cond::GiftPromised,
                    then: promised,
                    otherwise: unpromised,
                },
            ],
            ..Default::default()
        }));
    } else {
        // A permanent's Gift carries no spell branches (CR 702.174b).
        if !field(a, "promised").is_null() || !field(a, "unpromised").is_null() {
            return Err(shape("gift branches on a permanent"));
        }
        let mut effects = Vec::with_capacity(gift.len() + 1);
        effects.push(Effect::Intervening(Cond::GiftPromised));
        effects.extend(gift);
        out.push(Ability::Triggered {
            event: TriggerEvent::ZoneChange {
                from: None,
                to: Zone::Battlefield,
                objects: Filter::SameObject(ObjRef::Source),
            },
            body: Body {
                targets: Vec::new(),
                effects,
                ..Default::default()
            },
        });
    }
    Ok(out)
}

/// One `Spell` branch's targets and effects (CR 702.174a).
fn branch(v: &Value) -> Result<(Vec<Target>, Vec<Effect>), Refusal> {
    if kind(v) != Some("Spell") {
        return Err(shape("gift branches"));
    }
    // CR 608.2c, 603.7c: a later instruction or delayed trigger reads what an earlier one moved.
    let marked = super::lanes::m1_l19::branch(v)?;
    let cur = marked.as_ref().unwrap_or(v);
    let delayed = super::lanes::m1p_delayed::branch(cur)?;
    let x = args(delayed.as_ref().unwrap_or(cur));
    let since = crate::fields::mark();
    let targets = announcement(x.get("announcement"))?;
    let effects = program(field(x, "body"))?;
    // #3536: what lowering a rewritten copy read is the original's, the
    // innermost copy first (as `lanes::m1_l19`'s own abilities credit theirs).
    if let Some(d) = &delayed {
        crate::fields::read_rewritten(since, cur, d);
    }
    if let Some(m) = &marked {
        crate::fields::read_rewritten(since, v, m);
    }
    Ok((targets, effects))
}

/// The instructions of every `Program` in a `Vec<Program>`.
fn programs(v: &Value) -> Result<Vec<Effect>, Refusal> {
    let mut flat = Vec::new();
    for p in v.arr().unwrap_or(&[]) {
        flat.extend_from_slice(field(p, "instructions").arr().unwrap_or(&[]));
    }
    instructions(&flat)
}

/// The instructions of one `Program`.
pub(super) fn program(v: &Value) -> Result<Vec<Effect>, Refusal> {
    instructions(field(v, "instructions").arr().unwrap_or(&[]))
}

/// The announced targets: the unpromised ones, then the promised-only extras
/// as [`TargetKind::GiftOnly`] slots (CR 702.174m).
fn targets(promised: &[Target], unpromised: &[Target]) -> Result<Vec<Target>, Refusal> {
    if unpromised.len() > promised.len() || promised[..unpromised.len()] != *unpromised {
        return Err(shape("gift targets"));
    }
    let mut out = Vec::with_capacity(promised.len());
    out.extend_from_slice(unpromised);
    for t in &promised[unpromised.len()..] {
        let b = base(t.kind).ok_or_else(|| shape("gift targets"))?;
        out.push(Target {
            kind: TargetKind::GiftOnly(b),
            ..t.clone()
        });
    }
    Ok(out)
}

/// The plain target kind of a target (CR 115.1).
pub(super) fn base(k: TargetKind) -> Option<TargetBase> {
    match k {
        TargetKind::Player => Some(TargetBase::Player),
        TargetKind::Object(z) => Some(TargetBase::Object(z)),
        TargetKind::Any => Some(TargetBase::Any),
        // The parser never nests a conditional target; keep its base.
        TargetKind::GiftOnly(b)
        | TargetKind::KickedOnly(b)
        | TargetKind::UnpaidAltOnly(b)
        | TargetKind::PaidAltOnly(b)
        | TargetKind::UnkickedOnly(b)
        | TargetKind::UpTo(b, _) => Some(b),
        TargetKind::Either(..) => None,
    }
}
