//! `gx-front::lower::stages`: a counter band's abilities (CR 722.2a, 722.2b,
//! 611.3a).
//!
//! The parser gives a Station card's printed bands as one `CounterStages`
//! ability: the counter kind and the stages, each with a least count, the
//! abilities the permanent has while it has that many counters, and whether
//! it is a creature of a stated size then. Each stage lowers to statics over
//! the permanent itself, every one gated on [`StaticCond::SourceMatches`] with
//! the counters filter (a keyword is a granted keyword; a printed static
//! keeps its own scope and changes): while the permanent has at least the
//! stage's least count of counters it has them, and the animation is "is an
//! artifact creature" (layer 4) with base power and toughness (layer 7b)
//! under the same gate. Nothing shows below the least count or in another
//! zone (CR 722.2c).
//!
//! Level bands (CR 702.87a, 711.2): the counter is the level counter, the cost is
//! level up (an activated ability, a level counter as a sorcery) and each band
//! has a least level and a greatest or none; its printed size is base power and
//! toughness (layer 7b) under the band's gate, and the card's own size is the
//! one printed (CR 711.4, 711.6).
//!
//! Refused by name: a Station band with a greatest count, more than
//! one Station stage, a size without the animation (or the reverse), and a stage
//! ability that is none of a keyword, a static, a triggered or an activated
//! ability. A triggered one leads with an event-time condition that the
//! source has the counters (CR 603.2, 603.6), an activated one limits itself
//! to the same (CR 602.5b); one that has a condition of its own refuses.
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::lanes::m1_l25::counter_id;
use super::{Refusal, args, kind, null, shape};
use crate::json::Value;
use gx_ir::ability::{Ability, ActCond, Limits, Repl};
use gx_ir::cda::{Cda, CdaChange};
use gx_ir::change::Change;
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet};
use gx_ir::flow::Cond;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_ir::value::{Cmp, Value as Num};

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &["Ability::CounterStages", "CounterName::LevelCounter"];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "stages/3";

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The statics a `CounterStages` ability `a` (through any presentation
/// wrapper) lowers to; `None` when `a` is another ability.
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    (kind(a) == Some("CounterStages")).then(|| stages(args(a)))
}

/// Whether `a` (through any presentation wrapper) is a `CounterStages` ability
/// that [`abilities`] lowers (`super::judge_as` exempts
/// `ReplacementActive::Battlefield` for stages holding a replacement).
pub(crate) fn lowers_battlefield(a: &Value) -> bool {
    matches!(abilities(a), Some(Ok(_)))
}

fn stages(x: &Value) -> Result<Vec<Ability>, Refusal> {
    let counter = match super::counter::kind(field(x, "counter"))? {
        Counter::Keyword(_) | Counter::Poison | Counter::Rad => {
            return Err(shape("counter stages counter"));
        }
        c => c,
    };
    // CR 702.87a, 711.1: a level-up band comes with its cost; a Station band
    // has none.
    let leveler = counter == Counter::Level;
    if leveler == null(x.get("level_up")) {
        return Err(shape("counter stages level up"));
    }
    let list = field(x, "stages").arr().unwrap_or(&[]);
    if list.is_empty() || (!leveler && list.len() != 1) {
        return Err(shape("counter stages count"));
    }
    let mut out = Vec::new();
    if leveler {
        out.push(level_up(field(x, "level_up"))?);
    }
    for stage in list {
        band(stage, counter, leveler, &mut out)?;
    }
    Ok(out)
}

/// Level up (CR 702.87a): pay the cost for a level counter on this permanent,
/// at sorcery speed.
fn level_up(cost: &Value) -> Result<Ability, Refusal> {
    Ok(Ability::Activated {
        cost: super::ability::cost(cost)?,
        limits: Limits {
            sorcery: true,
            ..Limits::default()
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::AddCounters {
                on: ObjSet::One(ObjRef::Source),
                counter: Counter::Level,
                count: Num::Fixed(1),
            }],
            ..Default::default()
        },
    })
}

/// One band's statics, appended to `out`.
fn band(
    stage: &Value,
    counter: Counter,
    leveler: bool,
    out: &mut Vec<Ability>,
) -> Result<(), Refusal> {
    let count = |k: &str| {
        field(stage, k)
            .int()
            .and_then(|n| i16::try_from(n).ok())
            .filter(|n| *n >= 1)
    };
    let least = count("minimum").ok_or_else(|| shape("counter stages minimum"))?;
    // CR 711.2a: a level band has a greatest level, or none (CR 711.2b); a
    // Station band never has one.
    let most = match (null(stage.get("maximum")), leveler) {
        (true, _) => None,
        (false, true) => Some(
            count("maximum")
                .filter(|m| *m >= least)
                .ok_or_else(|| shape("counter stages maximum"))?,
        ),
        (false, false) => return Err(shape("counter stages maximum")),
    };
    let kind = counter_id(counter);
    let at = |cmp, n: i16| Filter::Counters {
        kind,
        cmp,
        value: Num::Fixed(i32::from(n)),
    };
    // Wrong compile (`cr_711_real`): the greatest level is dropped, so a band
    // never ends.
    let upper = most.filter(|_| !crate::toggle::on("level-band-upper-dropped"));
    let held = match upper {
        Some(m) => Filter::AllOf(vec![at(Cmp::Ge, least), at(Cmp::Le, m)]),
        None => at(Cmp::Ge, least),
    };
    let gate = StaticCond::SourceMatches(Box::new(held.clone()));
    let own = |changes| {
        Ability::Static(StaticAbility {
            scope: Scope::This,
            changes,
            cond: Some(gate.clone()),
        })
    };
    let cda = |change| Change::Cda(Box::new(Cda { change, cda: false }));
    let size = match field(stage, "power_toughness").arr() {
        Some([p, t]) => {
            let (Some(p), Some(t)) = (p.int(), t.int()) else {
                return Err(shape("counter stages size"));
            };
            let (Ok(p), Ok(t)) = (i16::try_from(p), i16::try_from(t)) else {
                return Err(shape("counter stages size"));
            };
            Some((p, t))
        }
        None => None,
        Some(_) => return Err(shape("counter stages size")),
    };
    match (field(stage, "animates"), size) {
        // CR 722.2b: an artifact creature of the printed size.
        (Value::Bool(true), Some((p, t))) if !leveler => out.push(own(vec![
            cda(CdaChange::AddTypes(vec![
                CardType::Artifact,
                CardType::Creature,
            ])),
            cda(CdaChange::SetBasePt(p, t)),
        ])),
        // CR 711.2a: a level band's size is the creature's base (layer 7b).
        (Value::Bool(false), Some((p, t))) if leveler => {
            out.push(own(vec![cda(CdaChange::SetBasePt(p, t))]));
        }
        (Value::Bool(false), None) => {}
        _ => return Err(shape("counter stages animation")),
    }
    for one in field(stage, "abilities").arr().unwrap_or(&[]) {
        out.push(member(one, &gate, &held)?);
    }
    Ok(())
}

/// One ability of a stage as a static of the source under `gate`.
///
/// A triggered ability exists only while the band holds at the event (CR
/// 603.2, 603.6): a leading event-time condition on the source. An activated
/// one is offered only while it holds as it is begun (CR 602.5b); one already
/// on the stack is not undone by counters lost later (CR 113.7a).
fn member(one: &Value, gate: &StaticCond, held: &Filter) -> Result<Ability, Refusal> {
    let mut inner = one;
    while kind(inner) == Some("WithPresentation") {
        inner = field(args(inner), "ability");
    }
    match super::ability::ability(one)? {
        Ability::Keyword(k) => Ok(Ability::Static(StaticAbility {
            scope: Scope::This,
            changes: vec![Change::GrantKeyword(k)],
            cond: Some(gate.clone()),
        })),
        Ability::Static(mut s) if s.cond.is_none() => {
            s.cond = Some(gate.clone());
            Ok(Ability::Static(s))
        }
        Ability::Activated {
            cost,
            mut limits,
            body,
        } if limits.cond.is_none() => {
            // Wrong compile (`cr_711_real`): an activated ability of a band is
            // offered at any level.
            if !crate::toggle::on("level-band-activation-ungated") {
                limits.cond = Some(ActCond::SourceMatches(held.clone()));
            }
            Ok(Ability::Activated { cost, limits, body })
        }
        Ability::Triggered { event, mut body }
            if !matches!(body.effects.first(), Some(Effect::Intervening(_))) =>
        {
            let at_event = Cond::OnEvent(Box::new(Cond::Is(ObjRef::Source, held.clone())));
            body.effects.insert(0, Effect::Intervening(at_event));
            super::flow::check_event(&event, &body.effects)?;
            Ok(Ability::Triggered { event, body })
        }
        Ability::Replacement(r)
            if !matches!(
                r,
                Repl::SelfToLibraryShuffled { .. } | Repl::When { .. } | Repl::OnYourTurn(_)
            ) =>
        {
            Ok(Ability::Replacement(Repl::When {
                cond: Box::new(Cond::Is(ObjRef::Source, held.clone())),
                repl: Box::new(r),
            }))
        }
        _ => Err(shape(&format!(
            "counter stage {}",
            kind(inner).unwrap_or("?")
        ))),
    }
}
