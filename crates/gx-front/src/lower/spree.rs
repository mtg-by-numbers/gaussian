//! `gx-front::lower::spree`: spree (CR 702.172a) and tiered (CR 702.183a), a spell whose
//! modes each have a cost of their own, as one [`Effect::ModalWeighted`].
//!
//! `Spree { modes }` lists the modes, each one spell and the mana it adds to
//! the total (CR 700.2h, 601.2f). The caster chooses one or more (CR 702.172a),
//! for `Tiered { modes }`, the same list, exactly one (CR 702.183a),
//! so the spell is a pick of `1..=n` modes (tiered `1..=1`) with no surcharge, budget or
//! repeat, and the mode costs beside the modes; targets and effects lower as
//! any modal spell's (`lower::modal::one_mode`; a tiered mode may have a word of any
//! number, `one_mode_any`); a mode that reads what its own
//! choice or move made is lowered from a copy with those reads marked (`m1_l19::branch`). Refused by name: a cost that
//! is not one plain mana part without `{X}` or flex pips (`shape:spree cost`),
//! a mode that is modal or another shape (`shape:spree mode`), fewer than two
//! or more than `MAX_MODES` modes (`shape:spree count`).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md) "Modes and their targets"; module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, kind, null, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::effect::{Body, Effect};
use gx_ir::modal::{MAX_MODES, Modal, ModalPick, ModalWeighted};

/// A mode's `Spell` (CR 702.172a), a body of its own whose effects count from 0,
/// with its reads of the mode's own earlier instructions marked as a spell's
/// are (CR 608.2c); `None` when it reads none.
fn branch(spell: &Value) -> Result<Option<Value>, Refusal> {
    use super::lanes::m1_thisway::{body_map_with, refers, shifted};
    if !refers(spell) {
        return Ok(None);
    }
    let marked = body_map_with(spell, &|ins, lead| shifted(ins, lead))?;
    // Wrong lowering (scenario mutant): the mode's read keeps no card filter.
    if crate::toggle::on("pay-by-doing-spree-reads-all") {
        return Ok(marked.as_ref().map(unfiltered));
    }
    Ok(marked)
}

/// `v` with every `Matching` around a `Transition` replaced by the `Transition`.
fn unfiltered(v: &Value) -> Value {
    match v {
        Value::Obj(_) if kind(v) == Some("Matching") => {
            let t = args(v).get("objects").unwrap_or(&Value::Null);
            if kind(t) == Some("Transition") {
                return t.clone();
            }
            v.clone()
        }
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), unfiltered(x))).collect()),
        Value::Arr(xs) => Value::Arr(xs.iter().map(unfiltered).collect()),
        _ => v.clone(),
    }
}

/// The additional cost of mode `o`: plain mana (CR 702.172a, 702.183a).
fn cost(o: &Value) -> Result<gx_ir::cost::ManaCost, Refusal> {
    let parts = o.get("cost").and_then(|c| c.get("parts"));
    let Some([part]) = parts.and_then(Value::arr) else {
        return Err(shape("spree cost"));
    };
    part.get("Mana")
        .map(super::ability::mana_cost)
        .transpose()?
        .filter(|m| m.x == 0 && m.flex.is_empty())
        .ok_or_else(|| shape("spree cost"))
}

/// How many targets the modes `options` have together, a word of any number not counted.
fn fixed_targets(options: &[Value]) -> usize {
    (options.iter())
        .filter_map(|o| args(o.get("ability")?).get("announcement"))
        .map(|a| super::modeword::mode_places(a, true))
        .sum()
}

/// The spell ability the arguments `x` of a `Spree`, or of a `Tiered` (`one`), lower to.
pub fn ability(x: &Value, one: bool) -> Result<Ability, Refusal> {
    let options = x.get("modes").and_then(Value::arr).unwrap_or(&[]);
    if options.len() < 2 || options.len() > MAX_MODES {
        return Err(shape("spree count"));
    }
    let (mut targets, mut list, mut costs) = (Vec::new(), Vec::new(), Vec::new());
    let (mut counts, mut totals) = (Vec::new(), Vec::new());
    let all = fixed_targets(options);
    for o in options {
        let orig = o.get("ability").filter(|a| kind(a) == Some("Spell"));
        // CR 608.2c, 603.7c: a mode that reads what its own choice or move made
        // (including in a delayed trigger) has the reads rewritten, as a spell's are.
        let marked = orig
            .map(super::lanes::m1_l19::branch)
            .transpose()?
            .flatten();
        let then = marked.as_ref().or(orig).map(branch).transpose()?.flatten();
        let cur = then.as_ref().or(marked.as_ref()).or(orig);
        let delayed = cur
            .map(super::lanes::m1p_delayed::branch)
            .transpose()?
            .flatten();
        let Some(spell) = delayed
            .as_ref()
            .or(cur)
            .map(args)
            .filter(|s| null(s.get("announcement").and_then(|a| a.get("modes"))))
        else {
            return Err(shape("spree mode"));
        };
        costs.push(cost(o)?);
        let since = crate::fields::mark();
        let parts = (spell.get("announcement"), spell.get("body"));
        list.push(if one {
            let rows = (&mut counts, &mut totals);
            super::modal::one_mode_any(parts, all, &mut targets, rows)?
        } else {
            super::modal::one_mode(parts.0, parts.1, &mut targets)?
        });
        // #3536: what lowering a rewritten copy read is the original's, the
        // innermost copy first.
        let copies = [
            (cur, delayed.as_ref()),
            (marked.as_ref().or(orig), then.as_ref()),
            (orig, marked.as_ref()),
        ];
        for (o, c) in copies {
            if let (Some(o), Some(c)) = (o, c) {
                crate::fields::read_rewritten(since, o, c);
            }
        }
    }
    let n = u8::try_from(list.len()).map_err(|_| "engine:modes".to_owned())?;
    // Wrong lowering (scenario mutant): tiered takes as many modes as spree.
    let one = one && !crate::toggle::on("tiered-takes-several");
    let weighted = ModalWeighted {
        pick: ModalPick {
            modal: Modal { modes: list },
            min: 1,
            max: if one { 1 } else { n },
            by: Default::default(),
            surcharge: Default::default(),
            when: None,
        },
        budget: 0,
        weights: Vec::new(),
        same: Vec::new(),
        costs,
    };
    Ok(Ability::Spell(Body {
        targets,
        effects: vec![Effect::ModalWeighted(Box::new(weighted))],
        counts,
        totals,
        ..Default::default()
    }))
}
