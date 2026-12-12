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
//! Refused by name: a stage with a greatest count, a level-up band, more than
//! one stage, a size without the animation (or the reverse), and a stage
//! ability that is neither a keyword nor a static (its triggered and activated
//! abilities carry the gate on their own rows, a later slice).
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::lanes::m1_l25::counter_id;
use super::{Refusal, args, kind, null, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::cda::{Cda, CdaChange};
use gx_ir::change::Change;
use gx_ir::effect::Counter;
use gx_ir::filter::{CardType, Filter};
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_ir::value::{Cmp, Value as Num};

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &["Ability::CounterStages"];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "stages/1";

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

fn stages(x: &Value) -> Result<Vec<Ability>, Refusal> {
    if !null(x.get("level_up")) {
        return Err(shape("counter stages level up"));
    }
    let [stage] = field(x, "stages").arr().unwrap_or(&[]) else {
        return Err(shape("counter stages count"));
    };
    if !null(stage.get("maximum")) {
        return Err(shape("counter stages maximum"));
    }
    let counter = match super::counter::kind(field(x, "counter"))? {
        Counter::Keyword(_) | Counter::Poison => return Err(shape("counter stages counter")),
        c => c,
    };
    let least = field(stage, "minimum")
        .int()
        .and_then(|n| i16::try_from(n).ok())
        .filter(|n| *n >= 1)
        .ok_or_else(|| shape("counter stages minimum"))?;
    let gate = StaticCond::SourceMatches(Box::new(Filter::Counters {
        kind: counter_id(counter),
        cmp: Cmp::Ge,
        value: Num::Fixed(i32::from(least)),
    }));
    let own = |changes| {
        Ability::Static(StaticAbility {
            scope: Scope::This,
            changes,
            cond: Some(gate.clone()),
        })
    };
    let mut out = Vec::new();
    // CR 722.2b: an artifact creature of the printed size.
    let size = field(stage, "power_toughness").arr();
    match (field(stage, "animates"), size) {
        (Value::Bool(true), Some([p, t])) => {
            let (Some(p), Some(t)) = (p.int(), t.int()) else {
                return Err(shape("counter stages size"));
            };
            let (Ok(p), Ok(t)) = (i16::try_from(p), i16::try_from(t)) else {
                return Err(shape("counter stages size"));
            };
            let cda = |change| Change::Cda(Box::new(Cda { change, cda: false }));
            out.push(own(vec![
                cda(CdaChange::AddTypes(vec![
                    CardType::Artifact,
                    CardType::Creature,
                ])),
                cda(CdaChange::SetBasePt(p, t)),
            ]));
        }
        (Value::Bool(false), None) => {}
        _ => return Err(shape("counter stages animation")),
    }
    for one in field(stage, "abilities").arr().unwrap_or(&[]) {
        out.push(member(one, &gate)?);
    }
    Ok(out)
}

/// One ability of a stage as a static of the source under `gate`.
fn member(one: &Value, gate: &StaticCond) -> Result<Ability, Refusal> {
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
        _ => Err(shape(&format!(
            "counter stage {}",
            kind(inner).unwrap_or("?")
        ))),
    }
}
