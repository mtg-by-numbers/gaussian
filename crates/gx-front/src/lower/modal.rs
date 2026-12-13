//! `gx-front::lower::modal`: the modal lowering family: a modal spell or
//! "choose one" triggered ability, its mode(s) chosen as it is cast or put on
//! the stack (CR 700.2, 700.2a, 700.2d, 702.120a, 601.2b, 603.3c), and each
//! mode's own targets (CR 700.2c, 601.2c, 603.3d).
//!
//! A spell or triggered ability whose `modes` asks exactly one (minimum and
//! maximum both constant 1, no surcharge), its chooser the controller,
//! availability any, repetition once each, acceptance required, lowers to a
//! body of one [`Effect::Modal`]. A spell with constant `1 <= min <= max <=
//! modes` where `max > 1` or `min != 1`, repetition once each, lowers to one
//! [`Effect::ModalPick`], carrying an optional single-mana-part per-extra-mode
//! surcharge (CR 702.120a escalate, when `min == 1`). The modes' targets are
//! concatenated in mode order into the body's one target list, and each mode's
//! `Target(i)` is renumbered by the number of targets before it, so the
//! compiled routine reads a mode's targets from the same registers whichever
//! modes are chosen. A mode's targets are its announcement, not its body, so
//! they lower outside the trigger's body: `EventAmount` in a mode target filter
//! refuses by its kind (`Expr::EventAmount`) while a mode body still reads it
//! (CR 603.2, 700.2c).
//!
//! Refused by name: invalid or non-constant counts (`shape:modes count`:
//! `min < 1`, `min > max`, `max > modes`, conditional count, or triggered
//! count other than 1), an unsupported surcharge (`shape:modes surcharge`:
//! non-mana or multi-part surcharge, `{X}`/flex pips, or surcharge with
//! `min != 1`), another shape (`shape:modes rules`, `shape:modes budget`: not a constant, or a mode that fits no copy,
//! `shape:modes outer`, `shape:mode requires`), more than [`MAX_MODES`] modes
//! (`engine:modes`) and more than [`MAX_TARGETS`] targets in all
//! (`engine:mode targets`). A mode's "up to N target" (`1 <= N <= 4`) and fixed
//! multi-target (`2 <= N <= 8`) words spread as in [`lanes::m1_t4`] (CR 601.2c).
//! A pick with a budget (CR 107.18, 700.2i; `min` may be 0) or with repetition
//! `MayRepeat` (CR 700.2d; `max > 1`) lowers to one [`Effect::ModalWeighted`]: each
//! mode is written as copies next to each other (as many as its weight fits in the
//! budget, else `max`), every copy with its own targets and marked as the same as
//! the one before; more than [`MAX_MODES`] copies refuse by name. A weight other
//! than 1 needs a budget.
//! An activated ability whose cost is paid first and whose modes are chosen as it is activated lowers like a triggered one (CR 602.2b, 700.2).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md) "Modes and their targets"; module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::ability::{announcement, body, mana_cost};
use super::lanes;
use super::{Refusal, args, empty, kind, null, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Effect};
use gx_ir::modal::{MAX_MODES, MAX_TARGETS, Modal, ModalPick, ModalWeighted};

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "ModeChooser::Controller",
    "ModeMechanism::Announced",
    "ModeAvailability::Any",
    "ModePicking::PlayerChoice",
    "ModeRepetition::OnceEach",
    "ModeRepetition::MayRepeat",
    "ModeAcceptance::Required",
    "ModeTargetPolicy::MayShare",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "modal/10";

/// The ability a `Spell` ability's arguments `x` whose announcement has
/// modes lower to, or `None` for today's `ModeSelection` refusal
/// (`super::ability::ability`): a spell with modes lowers here, and `None`
/// is for arguments that have none.
pub fn spell(x: &Value) -> Option<Result<Ability, Refusal>> {
    let modes = x.get("announcement")?.get("modes")?;
    if modes.is_null() {
        return None;
    }
    Some(lower(x, modes, true).map(Ability::Spell))
}

/// The body a `Triggered` or `Activated` ability's arguments `x` whose announcement has
/// "choose one" modes lower to (CR 603.3c), or `None` when the announcement
/// has no modes (`super::ability::triggered`).
pub fn trigger(x: &Value) -> Option<Result<Body, Refusal>> {
    let modes = x.get("announcement")?.get("modes")?;
    if modes.is_null() {
        return None;
    }
    Some(lower(x, modes, false))
}

/// The constant `v` names, if it is one.
fn constant(v: Option<&Value>) -> Option<i64> {
    let v = v?;
    if kind(v) != Some("Constant") {
        return None;
    }
    args(v).int()
}

/// The budget `v` names (CR 107.18, 700.2i), 0 for none; a budget that is not a
/// constant of 1 to 255 refuses by shape.
fn budget(v: Option<&Value>) -> Result<u8, Refusal> {
    if null(v) {
        return Ok(0);
    }
    constant(v)
        .and_then(|n| u8::try_from(n).ok())
        .filter(|&n| n > 0)
        .ok_or_else(|| shape("modes budget"))
}

/// Whether member `k` of `v` is the string `want`.
fn is(v: &Value, k: &str, want: &str) -> bool {
    v.get(k).and_then(Value::str) == Some(want)
}

/// A per-extra-mode surcharge of one plain mana part (CR 702.120a escalate);
/// any other cost part, `{X}`, or hybrid/Phyrexian pip refuses by shape.
fn surcharge(v: Option<&Value>) -> Result<Option<ManaCost>, Refusal> {
    let Some(v) = v.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let Some([part]) = v.get("parts").and_then(Value::arr) else {
        return Err(shape("modes surcharge"));
    };
    let Some(syms) = part.get("Mana") else {
        return Err(shape("modes surcharge"));
    };
    let m = mana_cost(syms)?;
    if m.x > 0 || !m.flex.is_empty() {
        return Err(shape("modes surcharge"));
    }
    Ok(Some(m))
}

/// One modal spell (`allow_pick: true`) or "choose one" triggered ability
/// (`allow_pick: false`): its `modes` checked and each mode lowered.
fn lower(x: &Value, modes: &Value, allow_pick: bool) -> Result<Body, Refusal> {
    let count = modes.get("count");
    let (Some(min), Some(max)) = (
        constant(count.and_then(|c| c.get("minimum"))).and_then(|n| u8::try_from(n).ok()),
        constant(count.and_then(|c| c.get("maximum"))).and_then(|n| u8::try_from(n).ok()),
    ) else {
        return Err(shape("modes count"));
    };
    let budget = budget(modes.get("budget"))?;
    if (min < 1 && budget == 0) || min > max || (!allow_pick && (min != 1 || max != 1)) {
        return Err(shape("modes count"));
    }
    if let Some(body) = lanes::m1p_implied::lower(x, modes, min, max, allow_pick) {
        return body;
    }
    let announced = modes
        .get("mechanism")
        .and_then(|m| m.get("Announced"))
        .is_some_and(|a| is(a, "chooser", "Controller") && is(a, "method", "PlayerChoice"));
    let rules = modes.get("rules");
    let rule = |k: &str, want: &str| rules.is_some_and(|r| is(r, k, want));
    if !announced
        || !rule("acceptance", "Required")
        || !rule("availability", "Any")
        || !(rule("repetition", "OnceEach")
            || (allow_pick && max > 1 && rule("repetition", "MayRepeat")))
        || !rule("targets", "MayShare")
    {
        return Err(shape("modes rules"));
    }
    let repeat = rule("repetition", "MayRepeat");
    if budget > 0 && !allow_pick {
        return Err(shape("modes rules"));
    }
    let surcharge = surcharge(rules.and_then(|r| r.get("surcharge")))?;
    if surcharge.is_some() && (!allow_pick || min != 1 || max == 1 || budget > 0 || repeat) {
        return Err(shape("modes surcharge"));
    }
    // The ability's own targets and instructions are the modes' alone.
    let outer = x
        .get("body")
        .and_then(|b| b.get("instructions"))
        .is_some_and(|i| !empty(Some(i)));
    let own = x
        .get("announcement")
        .and_then(|a| a.get("targets"))
        .is_some_and(|t| !empty(Some(t)));
    if outer || own {
        return Err(shape("modes outer"));
    }
    let options = modes.get("options").and_then(Value::arr).unwrap_or(&[]);
    if options.len() > MAX_MODES {
        return Err("engine:modes".into());
    }
    let (mut targets, mut list) = (Vec::new(), Vec::new());
    let (mut weights, mut same) = (Vec::new(), Vec::new());
    let shape_of = Copies {
        budget,
        repeat,
        max,
    };
    for o in options {
        shape_of.add(o, (&mut targets, &mut list), (&mut weights, &mut same))?;
    }
    if list.len() < 2 || usize::from(max) > list.len() {
        return Err(shape("modes count"));
    }
    let modal = Modal { modes: list };
    let effect = if budget > 0 || repeat {
        Effect::ModalWeighted(Box::new(ModalWeighted {
            pick: ModalPick {
                modal,
                min,
                max,
                surcharge: Default::default(),
            },
            budget,
            weights: if budget > 0 { weights } else { Vec::new() },
            same,
            costs: Vec::new(),
        }))
    } else if min == 1 && max == 1 {
        Effect::Modal(Box::new(modal))
    } else {
        Effect::ModalPick(Box::new(ModalPick {
            modal,
            min,
            max,
            surcharge: surcharge.unwrap_or_default(),
        }))
    };
    Ok(Body {
        targets,
        effects: vec![effect],
        ..Default::default()
    })
}

/// How a mode's copies are counted (CR 700.2d, 107.18, 700.2i): the budget (0:
/// none), whether a mode may repeat, and the most modes chosen.
struct Copies {
    budget: u8,
    repeat: bool,
    max: u8,
}

impl Copies {
    /// Lowers option `o` as its copies, each with its own targets, onto
    /// `(targets, list)`, with each copy's weight and same-as-before mark.
    fn add(
        &self,
        o: &Value,
        (targets, list): (&mut Vec<gx_ir::effect::Target>, &mut Vec<(u8, Vec<Effect>)>),
        (weights, same): (&mut Vec<u8>, &mut Vec<bool>),
    ) -> Result<(), Refusal> {
        let weight = o
            .get("weight")
            .and_then(Value::int)
            .and_then(|w| u8::try_from(w).ok());
        let w = weight.filter(|&w| w == 1 || (self.budget > 0 && w > 1));
        if !null(o.get("requires")) || w.is_none() {
            return Err(shape("mode requires"));
        }
        let w = w.unwrap_or(1);
        let copies = match (self.repeat, self.budget) {
            (false, _) => 1,
            (true, 0) => self.max,
            (true, b) => (b / w).min(self.max),
        };
        if copies == 0 || (self.budget > 0 && w > self.budget) {
            return Err(shape("modes budget"));
        }
        for c in 0..copies {
            list.push(one_mode(o.get("announcement"), o.get("body"), targets)?);
            weights.push(w);
            same.push(c > 0);
        }
        if list.len() > MAX_MODES {
            return Err("engine:modes".into());
        }
        Ok(())
    }
}

/// One mode (CR 700.2c): its targets join `targets`; its effects, shifted past
/// the earlier modes' targets, come back with its first target's index.
pub(super) fn one_mode(
    ann: Option<&Value>,
    mode_body: Option<&Value>,
    targets: &mut Vec<gx_ir::effect::Target>,
) -> Result<(u8, Vec<Effect>), Refusal> {
    let spread = ann
        .zip(mode_body)
        .and_then(|(a, b)| lanes::m1_t4::spread_mode(a, b));
    let (ann, mode_body, places, distinct) = match &spread {
        Some((a, b, p, d)) => (Some(a), Some(b), Some(p), Some(d)),
        None => (ann, mode_body, None, None),
    };
    let first = u8::try_from(targets.len()).map_err(|_| "engine:mode targets".to_owned())?;
    let shifted_ann = (first > 0).then(|| ann.map(|a| shift_ann(a, i64::from(first))));
    let ann = shifted_ann.as_ref().map_or(ann, Option::as_ref);
    let mut own = super::dmgtrig::outside(|| announcement(ann))?;
    if let Some(p) = places {
        lanes::m1_t4::mark(&mut own, p)?;
    }
    if targets.len() + own.len() > MAX_TARGETS {
        return Err("engine:mode targets".into());
    }
    if let Some(d) = distinct {
        lanes::m1_t4::apply_distinct(&mut own, d, first);
    }
    let shifted = mode_body.map(|b| shift(b, i64::from(first)));
    let effects = body(shifted.as_ref(), Vec::new())?.effects;
    targets.extend(own);
    Ok((first, effects))
}

/// Shifts target references inside each target spec's `filter` of a mode
/// announcement `ann` by `by`, leaving each spec's own `slot` mode-local.
fn shift_ann(ann: &Value, by: i64) -> Value {
    let mut out = ann.clone();
    if let Value::Obj(m) = &mut out
        && let Some((_, Value::Arr(ts))) = m.iter_mut().find(|(n, _)| n == "targets")
    {
        for t in ts {
            if let Value::Obj(tm) = t
                && let Some((_, f)) = tm.iter_mut().find(|(k, _)| k == "filter")
            {
                *f = shift(f, by);
            }
        }
    }
    out
}

/// `v` with every target slot it names moved up by `by`: a mode's body is
/// written for its own targets from 0, and the body's list holds the modes'
/// in order (`Target { slot, index }` and `Targets(slot)`, both adjacently
/// tagged and externally tagged as in `DamageRecipients`).
fn shift(v: &Value, by: i64) -> Value {
    // Wrong lowering (scenario mutant `ModalShiftSkipsExternalTarget`): skips
    // externally-tagged `DamageRecipients::Target` / `Targets` when shifting a
    // mode's target slots, leaving mode 2+ prevention shields on slot 0
    // (CR 601.2b, 601.2c, 615.7, 700.2a).
    let skip_ext = crate::toggle::on("modal-shift-skips-external-target");
    match v {
        Value::Arr(a) => Value::Arr(a.iter().map(|x| shift(x, by)).collect()),
        Value::Obj(m) => {
            let k = kind(v);
            Value::Obj(
                m.iter()
                    .map(|(n, x)| {
                        let moved = match (n.as_str(), k) {
                            ("args", Some("Target")) => slot(x, by),
                            ("Target", _) if !skip_ext => slot(x, by),
                            ("args", Some("Targets")) => match x.int() {
                                Some(s) => Value::Int(s + by),
                                None => shift(x, by),
                            },
                            ("Targets", _) if !skip_ext => match x.int() {
                                Some(s) => Value::Int(s + by),
                                None => shift(x, by),
                            },
                            _ => shift(x, by),
                        };
                        (n.clone(), moved)
                    })
                    .collect(),
            )
        }
        other => other.clone(),
    }
}

/// A `Target`'s arguments with `slot` moved up by `by`.
fn slot(a: &Value, by: i64) -> Value {
    match a {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(n, x)| match (n.as_str(), x.int()) {
                    ("slot", Some(s)) => (n.clone(), Value::Int(s + by)),
                    _ => (n.clone(), shift(x, by)),
                })
                .collect(),
        ),
        other => shift(other, by),
    }
}
