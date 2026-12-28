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
        let (promised_targets, mut promised, required) = branch(field(a, "promised"))?;
        let (unpromised_targets, unpromised, _) = branch(field(a, "unpromised"))?;
        // A declined gift with one legal object rewinds when the word's extra
        // place is required: the engine picks it before dropping it (CR 702.174m).
        if required.is_some_and(|i| i >= unpromised_targets.len()) {
            return Err(shape("gift targets"));
        }
        let targets = targets(&promised_targets, &unpromised_targets)?;
        // CR 702.174j: the gift is given first.
        let mut effects = vec![Effect::If {
            cond: Cond::GiftPromised,
            then: gift,
            otherwise: Vec::new(),
        }];
        let (then, otherwise) = if kept_start(&promised, &unpromised) {
            let more = promised.split_off(unpromised.len());
            effects.append(&mut promised);
            (more, Vec::new())
        } else {
            (promised, unpromised)
        };
        effects.push(Effect::If {
            cond: Cond::GiftPromised,
            then,
            otherwise,
        });
        out.push(Ability::Spell(Body {
            targets,
            effects,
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

/// Whether the `promised` branch is the `unpromised` one and then more, which reads what it kept
/// ([`Effect::Kept`]): the common part is done once, whatever was promised (CR 608.2c, 702.174j).
fn kept_start(promised: &[Effect], unpromised: &[Effect]) -> bool {
    let Some(start) = promised.get(..unpromised.len()) else {
        return false;
    };
    let bare = |e: &Effect| match e {
        Effect::Kept(_, e) => (**e).clone(),
        e => e.clone(),
    };
    promised.len() > start.len()
        && start.iter().any(|e| matches!(e, Effect::Kept(..)))
        && start.iter().zip(unpromised).all(|(a, b)| bare(a) == *b)
}

/// A branch's targets, its effects, and where its optional part starts, when it has one.
type Branch = (Vec<Target>, Vec<Effect>, Option<usize>);

/// One `Spell` branch's targets and effects (CR 702.174a), spreading any
/// "up to N" or fixed multi-target word (CR 601.2c, 702.174m).
/// Also gives the last required later place of a spread word, if any.
fn branch(v: &Value) -> Result<Branch, Refusal> {
    if kind(v) != Some("Spell") {
        return Err(shape("gift branches"));
    }
    // CR 608.2c, 603.7c: a later instruction or delayed trigger reads what an earlier one moved.
    let named = super::player_rule::named::branch(v);
    let one = named.as_ref().unwrap_or(v);
    let marked = super::lanes::m1_l19::branch(one)?;
    let cur = marked.as_ref().unwrap_or(one);
    let delayed = super::lanes::m1p_delayed::branch(cur)?;
    let since = crate::fields::mark();
    let x = args(delayed.as_ref().unwrap_or(cur));
    let (a, bd) = (field(x, "announcement"), field(x, "body"));
    let spread = super::modeword::spread_mode(a, bd, None, false, false, false);
    let (targets, effects) = match &spread {
        Some(ms) => {
            let mut ts = announcement(Some(&ms.ann))?;
            super::lanes::m1_t4::mark(&mut ts, &ms.places)?;
            super::lanes::m1_t4::apply_distinct(&mut ts, &ms.distinct, 0);
            let effects = program(&ms.body)?;
            // #3536: what lowering the spread copy read is the branch's, read.
            crate::fields::read_rewritten(since, a, &ms.ann);
            crate::fields::read_rewritten(since, bd, &ms.body);
            (ts, effects)
        }
        None => (announcement(x.get("announcement"))?, program(bd)?),
    };
    // #3536: what lowering a rewritten copy read is the original's, the
    // innermost copy first (as `lanes::m1_l19`'s own abilities credit theirs).
    if let Some(d) = &delayed {
        crate::fields::read_rewritten(since, cur, d);
    }
    if let Some(m) = &marked {
        crate::fields::read_rewritten(since, one, m);
    }
    if let Some(n) = &named {
        super::player_rule::named::credited(since, v, n);
    }
    let required = spread.as_ref().and_then(|ms| {
        ms.distinct.iter().enumerate().rposition(|(i, &(lo, hi))| {
            lo < hi && !matches!(targets.get(i).map(|t| t.kind), Some(TargetKind::UpTo(..)))
        })
    });
    Ok((targets, effects, required))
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
/// as [`TargetKind::GiftOnly`] slots, or as [`TargetKind::UpTo`] slots when
/// continuing an optional word (promoted to gift-only by `gx-compile` while
/// keeping their up-to mask, CR 702.174m, 601.2c).
fn targets(promised: &[Target], unpromised: &[Target]) -> Result<Vec<Target>, Refusal> {
    if unpromised.len() > promised.len() || promised[..unpromised.len()] != *unpromised {
        return Err(shape("gift targets"));
    }
    let mut out = Vec::with_capacity(promised.len());
    out.extend_from_slice(unpromised);
    for t in &promised[unpromised.len()..] {
        if matches!(t.kind, TargetKind::UpTo(..)) {
            out.push(t.clone());
            continue;
        }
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
        TargetKind::Either(..) | TargetKind::Among(_) => None,
    }
}
