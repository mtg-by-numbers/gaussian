//! `gx-front::lower::kicker_branch`: the kicker spell-branch lowering family
//! (CR 702.33a, 702.33d, 702.33g).
//!
//! A kicker spell whose kicked part differs is given by the parser as an
//! `Ability::CostBranch` with keyword `Kicker`, the kicker cost and a `paid`
//! and an `unpaid` spell branch, like gift's promised and unpromised ones. It
//! lowers to the kicker casting ability and one spell whose effects are
//! `If Kicked then paid else unpaid`. The unpaid targets are the always
//! targets; each extra paid target is a `TargetKind::KickedOnly` slot after
//! them, chosen only when the spell was kicked (CR 702.33g). A kicker cost
//! that is a sacrifice, with an optional mana part before it, lowers to
//! [`Casting::KickerCost`] (CR 702.33a, 118.3). Unpaid targets that are not a
//! prefix of the paid ones, a permanent, a Multikicker, a second kicker on the
//! face, any other non-mana cost, a labelled presentation and any field the
//! lowering does not read are refused by name.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::ability::{announcement, cost};
use super::gift::{base, program};
use super::{Refusal, args, kind, mech, null, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::cost::CostPart;
use gx_ir::effect::{Body, Effect, Target, TargetKind};
use gx_ir::filter::{ObjSet, Zone};
use gx_ir::flow::Cond;

/// The parser kinds this family lowers: none of its own, `Ability::CostBranch`
/// belongs to the casting family, which refuses every branch this one leaves.
pub const KINDS: &[&str] = &[];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "kicker_branch/2";

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The abilities a printed kicker branch `a` lowers to, or `None` when `a`
/// (through its presentation wrapper) is not a `CostBranch` with keyword
/// `Kicker` or `Multikicker`. `earlier` is the face's abilities so far.
pub fn abilities(
    a: &Value,
    one_shot: bool,
    earlier: &[Ability],
) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    let mut labelled = false;
    while kind(a) == Some("WithPresentation") {
        labelled |= !null(args(a).get("label"));
        a = field(args(a), "ability");
    }
    if kind(a) != Some("CostBranch") {
        return None;
    }
    let x = args(a);
    match field(x, "keyword").str() {
        Some("Kicker") => Some(lower(x, one_shot, labelled, earlier)),
        Some("Multikicker") => Some(Err(shape("kicker branch multikicker"))),
        _ => None,
    }
}

/// Whether `v` is an object with no key outside `known`.
fn only_keys(v: &Value, known: &[&str]) -> bool {
    v.obj()
        .is_some_and(|o| o.iter().all(|(k, _)| known.contains(&k.as_str())))
}

fn lower(
    x: &Value,
    one_shot: bool,
    labelled: bool,
    earlier: &[Ability],
) -> Result<Vec<Ability>, Refusal> {
    if !only_keys(x, &["keyword", "cost", "paid", "unpaid"]) || labelled {
        return Err(shape("kicker branch fields"));
    }
    if !one_shot {
        return Err(shape("kicker branch on a permanent"));
    }
    // CR 702.33b: with another kicker the face's `Kicked` is ambiguous.
    if earlier.iter().any(
        |a| matches!(a, Ability::Casting(c) if matches!(**c, Casting::Kicker(_) | Casting::Multikicker(_))),
    ) {
        return Err(shape("kicker branch with another kicker"));
    }
    let casting = kicker(x)?;
    let (paid_targets, paid) = branch(field(x, "paid"))?;
    let (unpaid_targets, unpaid) = branch(field(x, "unpaid"))?;
    let targets = targets(&paid_targets, &unpaid_targets)?;
    Ok(vec![
        Ability::Casting(Box::new(casting)),
        Ability::Spell(Body {
            targets,
            effects: vec![Effect::If {
                cond: Cond::Kicked,
                then: paid,
                otherwise: unpaid,
            }],
            ..Default::default()
        }),
    ])
}

/// The kicker casting of the branch's cost: the mana-only `Kicker`, else a
/// [`Casting::KickerCost`] for an optional mana part and then one sacrifice of
/// permanents (CR 702.33a, 118.3). The caster's own control is implied by the
/// sacrifice (CR 701.21a), so the set is the shared battlefield. Any other
/// cost keeps the mana-only refusal.
pub(crate) fn kicker(x: &Value) -> Result<Casting, Refusal> {
    let refused = match mech::branch_kicker_cost(x) {
        Ok(pips) => return Ok(Casting::Kicker(pips)),
        Err(e) => e,
    };
    let c = cost(field(x, "cost")).map_err(|_| refused.clone())?;
    let ok = match c.parts.as_slice() {
        [sac] => sacrifice(sac),
        [CostPart::Mana(m), sac] => m.x == 0 && m.flex.is_empty() && sacrifice(sac),
        _ => false,
    };
    if ok {
        Ok(Casting::KickerCost(Box::new(c)))
    } else {
        Err(refused)
    }
}

/// Whether `p` sacrifices a constant, non-zero number of permanents of the
/// shared battlefield.
fn sacrifice(p: &CostPart) -> bool {
    matches!(
        p,
        CostPart::Sacrifice {
            set: ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                ..
            },
            count: 1..,
        }
    )
}

/// One `Spell` branch's targets and effects.
fn branch(v: &Value) -> Result<(Vec<Target>, Vec<Effect>), Refusal> {
    if kind(v) != Some("Spell") || !only_keys(args(v), &["announcement", "body"]) {
        return Err(shape("kicker branch fields"));
    }
    let a = field(args(v), "announcement");
    if !only_keys(a, &["modes", "targets"]) {
        return Err(shape("kicker branch fields"));
    }
    let body = field(args(v), "body");
    if !only_keys(body, &["instructions"]) {
        return Err(shape("kicker branch fields"));
    }
    let targets = announcement(args(v).get("announcement"))?;
    let effects = program(body)?;
    Ok((targets, effects))
}

/// The announced targets: the unpaid ones, then the paid-only extras as
/// [`TargetKind::KickedOnly`] slots (CR 702.33g).
fn targets(paid: &[Target], unpaid: &[Target]) -> Result<Vec<Target>, Refusal> {
    if unpaid.len() > paid.len() || paid[..unpaid.len()] != *unpaid {
        return Err(shape("kicker branch targets"));
    }
    let mut out = unpaid.to_vec();
    for t in &paid[unpaid.len()..] {
        let b = base(t.kind).ok_or_else(|| shape("kicker branch targets"))?;
        out.push(Target {
            kind: TargetKind::KickedOnly(b),
            ..t.clone()
        });
    }
    Ok(out)
}
