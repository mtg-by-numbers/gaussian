//! `gx-front::lower::gift`: the gift lowering family (CR 702.174).
//!
//! The parser gives a gift as an `Ability::Gift` inside its presentation
//! wrapper: the gift instructions, and for an instant or sorcery the promised
//! and unpromised spell branches. A permanent's gift is given by an enters
//! trigger with the leading intervening "if the gift was promised"
//! (CR 702.174b, 603.4); a one-shot runs the gift before its own effects and
//! picks the promised branch only when the promise was made (CR 702.174j).
//! A promised-only target is a `TargetKind::GiftOnly` slot after every plain
//! one (CR 702.174m). Where the unpromised targets do not begin the promised ones, those after the
//! shared ones are `TargetKind::UnkickedOnly` slots before them, as a kicker's are.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::ability::{announcement, instructions};
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::ability::{Ability, PlayerDeed, TriggerEvent};
use gx_ir::effect::{Body, Effect, KeywordAct, Target, TargetBase, TargetKind};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, Zone};
use gx_ir::flow::Cond;
use gx_ir::keyword::Keyword;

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

/// The gift's instructions, and that their controller gave it (CR 702.174c).
fn given(mut gift: Vec<Effect>) -> Vec<Effect> {
    let did = KeywordAct::Did(PlayerRef::You, PlayerDeed::GivesGift);
    gift.push(Effect::KeywordAct(Box::new(did)));
    gift
}

fn lower(a: &Value, one_shot: bool) -> Result<Vec<Ability>, Refusal> {
    let gift = programs(field(a, "gift"))?;
    let keyword = Ability::Keyword(Keyword::Gift);
    let mut out = vec![keyword];
    if one_shot {
        let (mut more, mut promised) = branch(field(a, "promised"), (0, 0))?;
        let (plain, unpromised) = branch(field(a, "unpromised"), (0, 0))?;
        let prefix = plain.iter().zip(&more).take_while(|(u, p)| u == p).count();
        let shift = plain.len() - prefix;
        if shift > 0 {
            (more, promised) = branch(field(a, "promised"), (prefix, shift))?;
        }
        let targets = super::kicker_branch::targets(&more, &plain, prefix, TargetKind::GiftOnly)?;
        // CR 702.174j: the gift is given first.
        let mut effects = vec![Effect::If {
            cond: Cond::GiftPromised,
            then: given(gift),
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
        effects.extend(given(gift));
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
/// ([`Effect::Kept`]), or with a rule for the turn, which one resolution makes once: the common part is
/// done once, whatever was promised (CR 608.2c, 702.174j).
fn kept_start(promised: &[Effect], unpromised: &[Effect]) -> bool {
    let Some(start) = promised.get(..unpromised.len()) else {
        return false;
    };
    let bare = |e: &Effect| match e {
        Effect::Kept(_, e) => (**e).clone(),
        e => e.clone(),
    };
    promised.len() > start.len()
        && (start.iter()).any(|e| matches!(e, Effect::Kept(..) | Effect::TurnRule(..)))
        && start.iter().zip(unpromised).all(|(a, b)| bare(a) == *b)
}

/// A branch's targets and its effects.
type Branch = (Vec<Target>, Vec<Effect>);

/// One `Spell` branch's targets and effects (CR 702.174a), spreading any
/// "up to N" or fixed multi-target word (CR 601.2c, 702.174m).
/// The slots from the first of the two numbers on are moved up by the second, past the unpromised
/// branch's own.
fn branch(v: &Value, (from, shift): (usize, usize)) -> Result<Branch, Refusal> {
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
    let moved = |v: &Value| super::kicker_branch::shift_from(v, from as i64, shift as i64);
    let mut spread = super::modeword::spread_mode(a, bd, None, false, false, false);
    if let Some(ms) = spread.as_mut().filter(|_| shift > 0) {
        (ms.ann, ms.body) = (moved(&ms.ann), moved(&ms.body));
    }
    let (targets, effects) = match &spread {
        Some(ms) => {
            let mut ts = announcement(Some(&ms.ann))?;
            super::lanes::m1_t4::mark(&mut ts, &ms.places)?;
            super::lanes::m1_t4::apply_distinct(&mut ts, &ms.distinct, shift as u8);
            let effects = program(&ms.body)?;
            // #3536: what lowering the spread copy read is the branch's, read.
            crate::fields::read_rewritten(since, a, &ms.ann);
            crate::fields::read_rewritten(since, bd, &ms.body);
            (ts, effects)
        }
        None if shift > 0 => {
            let (ann, body) = (moved(a), moved(bd));
            let lowered = (announcement(Some(&ann))?, program(&body)?);
            crate::fields::read_rewritten(since, a, &ann);
            crate::fields::read_rewritten(since, bd, &body);
            lowered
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
        TargetKind::Either(a, b) => Some(TargetBase::Either(a, b)),
        TargetKind::Among(_) => None,
    }
}
