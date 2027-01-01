//! `gx-front::lower::kicker_branch`: the `CostBranch` spell-branch lowering
//! family for Kicker (CR 702.33a, 702.33d, 702.33g), Bargain (CR 702.166a), Teamwork (CR 702.194a),
//! an optional additional cost no keyword names (CR 118.8b), Overload (CR 702.96a),
//! Cleave (CR 702.148a), Awaken (CR 702.113a), Entwine (CR 702.42a), and Madness (CR 702.35a,
//! 702.35b).
//!
//! A kicker spell whose kicked part differs is given by the parser as an
//! `Ability::CostBranch` with keyword `Kicker`, the kicker cost and a `paid`
//! and an `unpaid` spell branch, like gift's promised and unpromised ones. It
//! lowers to the kicker casting ability and one spell whose effects are
//! `If Kicked then paid else unpaid`. The unpaid targets are the always
//! targets; each extra paid target is a `TargetKind::KickedOnly` slot after
//! them, chosen only when the spell was kicked (CR 702.33g). Where the two branches name other
//! targets, those of the unpaid one are `TargetKind::UnkickedOnly` (CR 601.2b, 601.2c). A cost with
//! a part past mana lowers to [`Casting::KickerCost`] (CR 702.33a, 118.3), whatever the part is:
//! `gx-compile` refuses the parts that a cast can't pay yet. An "up to" word
//! among targets the branches do not share, a permanent, a Multikicker, a second kicker on the
//! face, a labelled presentation and any field the
//! lowering does not read are refused by name.
//!
//! "Was it paid" is one question whatever the cost is called ([`Cond::Kicked`]); "was it kicked",
//! asked of a spell or a permanent, asks for the kicker keyword too (CR 702.33d), which the others don't
//! have. "Choose one. If the cost was paid, choose both instead" is entwine's form ([`lower_entwine`]).
//!
//! An `Overload`, `Cleave` or `Awaken` `CostBranch` lowers to [`Casting::Overload`] or, the last
//! two, [`Casting::Cleave`] (mana-only alternative cost, CR 118.9, 702.96a,
//! 702.148a) and one spell whose effects are `If AltCostPaid then paid else
//! unpaid`. Any common prefix of `unpaid` and `paid` targets stays plain;
//! remaining unpaid targets become [`TargetKind::UnpaidAltOnly`] and remaining
//! paid targets follow as [`TargetKind::PaidAltOnly`], with paid-branch target
//! slots shifted past the unpaid-only ones.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::ability::{announcement, cost};
use super::gift::{base, program};
use super::{Refusal, args, kind, mech, null, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::casting::{AltCost, Casting, Pips};
use gx_ir::cost::CostPart;
use gx_ir::effect::{
    Body, Effect, Target, TargetBase, TargetCount, TargetForm, TargetKind, TargetRead,
};
use gx_ir::flow::Cond;
use gx_ir::value::Value as Num;

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The abilities a printed `CostBranch` `a` lowers to, or `None` when `a`
/// (through its presentation wrapper) is not a `CostBranch` with keyword
/// `Kicker`, `Bargain`, `Teamwork`, `AdditionalCost`, `Multikicker`, `Overload`, `Cleave`, `Awaken`, `Entwine`, or `Madness`.
/// `earlier` is the face's abilities so far.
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
        // Bargain is an optional additional cost read through the same bits (CR 702.166a, 702.166b);
        // `mech::kw3::bargain::check_face` refuses a face with both.
        Some("Kicker" | "Bargain") => Some(lower(x, one_shot, labelled, earlier)),
        // CR 702.194a, 118.8b, 700.2: the modes are chosen after the cost is announced.
        Some("Teamwork" | "AdditionalCost") if modal(field(x, "paid")) => {
            Some(lower_entwine(x, one_shot, labelled, earlier))
        }
        Some("Teamwork" | "AdditionalCost") => Some(lower(x, one_shot, labelled, earlier)),
        Some("Multikicker") => Some(Err(shape("kicker branch multikicker"))),
        Some("Overload") => Some(lower_alt(x, one_shot, labelled, earlier, "overload")),
        Some("Cleave") => Some(lower_alt(x, one_shot, labelled, earlier, "cleave")),
        Some("Awaken") => Some(lower_alt(x, one_shot, labelled, earlier, "awaken")),
        Some("Entwine") => Some(lower_entwine(x, one_shot, labelled, earlier)),
        Some("Madness") => Some(lower_madness(x, one_shot, labelled, earlier)),
        _ => None,
    }
}

/// Whether the `Spell` branch `v` has modes to choose (CR 700.2).
fn modal(v: &Value) -> bool {
    !null(field(args(v), "announcement").get("modes"))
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
    // CR 601.2b, 700.2: the same modes, and another count of them when the cost is paid.
    if let Some(text) = super::modal::counted(field(x, "paid"), field(x, "unpaid"), Cond::Kicked) {
        return Ok(vec![
            Ability::Casting(Box::new(casting)),
            Ability::Spell(text?),
        ]);
    }
    // CR 601.2d, 702.33d: a kicked branch that divides an amount over a run word.
    if let Some(body) = divided_kicked(field(x, "paid"), field(x, "unpaid"))? {
        return Ok(vec![
            Ability::Casting(Box::new(casting)),
            Ability::Spell(body),
        ]);
    }
    let max = super::total_word::MAX_TARGETS;
    let if_paid = |room, at| {
        let (v, other) = (field(x, "paid"), field(x, "unpaid"));
        let _payments = super::pay::number::enter_paid(other, v);
        branch(v, true, room, at)
    };
    let (paid_targets, paid) = if_paid(max, (0, 0))?;
    let (unpaid_targets, unpaid) = branch(field(x, "unpaid"), false, max, (0, 0))?;
    let continued = unpaid_targets.len() <= paid_targets.len()
        && paid_targets
            .iter()
            .zip(unpaid_targets.iter())
            .all(|(p, u)| same_prefix(p, u));
    // An "up to" slot is asked of an unkicked cast too, so it only continues a shared word.
    if !continued
        && paid_targets
            .iter()
            .any(|t| matches!(t.kind, TargetKind::UpTo(..)))
    {
        return Err(shape("kicker branch targets"));
    }
    let prefix = unpaid_targets
        .iter()
        .zip(paid_targets.iter())
        .take_while(|(u, p)| u == p)
        .count();
    let (targets, paid) =
        if prefix == unpaid_targets.len() || crate::toggle::on("kicked-any-number-min-one") {
            (
                targets(&paid_targets, &unpaid_targets, unpaid_targets.len(), KICKED)?,
                paid,
            )
        } else {
            let shift = unpaid_targets.len() - prefix;
            if shift >= max {
                return Err(shape("kicker branch targets"));
            }
            let (pt, pb) = if_paid(max - shift, (prefix, shift))?;
            (targets(&pt, &unpaid_targets, prefix, KICKED)?, pb)
        };
    // Wrong lowering: the spell does what it does unpaid (CR 118.8b, 608.2c).
    let paid = if crate::toggle::on("optional-cost-buys-nothing") {
        unpaid.clone()
    } else {
        paid
    };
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
/// [`Casting::KickerCost`] with the parts as they are printed (CR 702.33a, 118.3,
/// 601.2h). Mana alone that is no fixed count of symbols keeps the mana-only refusal.
pub(crate) fn kicker(x: &Value) -> Result<Casting, Refusal> {
    let refused = match mech::branch_kicker_cost(x) {
        Ok(pips) => return Ok(Casting::Kicker(pips)),
        Err(e) => e,
    };
    let c = cost(field(x, "cost"))?;
    if c.parts.iter().all(|p| matches!(p, CostPart::Mana(_))) {
        return Err(refused);
    }
    Ok(Casting::KickerCost(Box::new(c)))
}

/// One `Spell` branch's targets and body JSON, checking every key.
fn branch_parts<'a>(v: &'a Value, why: &str) -> Result<(Vec<Target>, &'a Value), Refusal> {
    if kind(v) != Some("Spell") || !only_keys(args(v), &["announcement", "body"]) {
        return Err(shape(why));
    }
    let a = field(args(v), "announcement");
    if !only_keys(a, &["modes", "targets"]) {
        return Err(shape(why));
    }
    let body = field(args(v), "body");
    if !only_keys(body, &["instructions"]) {
        return Err(shape(why));
    }
    let targets = announcement(args(v).get("announcement"))?;
    Ok((targets, body))
}

/// The body `b` with its targets and effects only, all that a branch has room for.
fn plain(b: &Body) -> Body {
    Body {
        targets: b.targets.clone(),
        effects: b.effects.clone(),
        ..Default::default()
    }
}

/// One `Spell` branch's targets and effects, spreading any "up to N",
/// fixed multi-target, or "any number of" target word (CR 702.33d, 601.2c).
fn branch(
    v: &Value,
    paid: bool,
    max_room: usize,
    (from, shift): (usize, usize),
) -> Result<(Vec<Target>, Vec<Effect>), Refusal> {
    let (a, bd) = (field(args(v), "announcement"), field(args(v), "body"));
    let room = if paid && crate::toggle::on("kicked-any-number-keeps-one") {
        1
    } else {
        max_room
    };
    let ok = kind(v) == Some("Spell")
        && only_keys(args(v), &["announcement", "body"])
        && only_keys(a, &["modes", "targets"])
        && only_keys(bd, &["instructions"]);
    if let Some(mut ms) = ok
        .then(|| super::modeword::spread_mode(a, bd, paid.then_some(room), true, true, false))
        .flatten()
    {
        if shift > 0 {
            ms.ann = shift_from(&ms.ann, from as i64, shift as i64);
            ms.body = shift_from(&ms.body, from as i64, shift as i64);
        }
        let since = crate::fields::mark();
        let mut ts = announcement(Some(&ms.ann))?;
        super::total_word::mark(&mut ts, &ms.places)?;
        super::total_word::apply_opps(&mut ts, &ms.opps);
        super::total_word::apply_distinct(&mut ts, &ms.distinct, shift as u8);
        let effects = program(&ms.body)?;
        // #3536: the copy with the word's targets spread and shifted lowered in the
        // branch's place (CR 601.2c, 702.33d): what it read is the branch's, read.
        crate::fields::read_rewritten(since, a, &ms.ann);
        crate::fields::read_rewritten(since, field(args(v), "body"), &ms.body);
        return Ok((ts, effects));
    }
    let delayed = super::lanes::m1p_delayed::branch(v)?;
    let v = delayed.as_ref().unwrap_or(v);
    let (ts, bd) = branch_parts(v, "kicker branch fields")?;
    if shift == 0 {
        let out = program(bd);
        // A branch is a spell's text: what only the readers of a whole ability take, they take here.
        if out.is_err()
            && let Ok(Ability::Spell(b)) = super::ability::ability(v)
            && b == plain(&b)
        {
            return Ok((b.targets, b.effects));
        }
        return Ok((ts, out?));
    }
    let shifted = shift_from(bd, from as i64, shift as i64);
    let since = crate::fields::mark();
    let effects = program(&shifted)?;
    // #3536: the body with its slots moved past the unpaid branch's own (CR 702.33d).
    crate::fields::read_rewritten(since, bd, &shifted);
    Ok((ts, effects))
}

/// Lowers an `Overload` (CR 702.96a), `Cleave` (CR 702.148a) or `Awaken` (CR 702.113a) `CostBranch`
/// to its alternative mana cost and one spell `If AltCostPaid then paid else
/// unpaid`, gating branch-only targets and shifting paid-branch target slots.
fn lower_alt(
    x: &Value,
    one_shot: bool,
    labelled: bool,
    earlier: &[Ability],
    name: &str,
) -> Result<Vec<Ability>, Refusal> {
    if !only_keys(x, &["keyword", "cost", "paid", "unpaid"]) || labelled {
        return Err(shape("cost branch fields"));
    }
    if !one_shot {
        return Err(shape("cost branch on a permanent"));
    }
    if earlier.iter().any(|a| matches!(a, Ability::Spell(_))) {
        return Err(shape("two spell abilities"));
    }
    if earlier.iter().any(|a| {
        matches!(
            a,
            Ability::Casting(c)
                if matches!(**c, Casting::Overload(_) | Casting::Cleave(_) | Casting::AlternativeCost(_))
        )
    }) {
        return Err(shape("cost branch with another alternative cost"));
    }
    let pips = alt_pips(x, name)?;
    let (casting, which) = if name == "overload" {
        (Casting::Overload(pips), AltCost::Overload)
    } else {
        (Casting::Cleave(pips), AltCost::Cleave)
    };
    let (paid_targets, printed) = branch_parts(field(x, "paid"), "cost branch fields")?;
    let (unpaid_targets, unpaid_body) = branch_parts(field(x, "unpaid"), "cost branch fields")?;
    let (targets, prefix, shift) = alt_targets(&paid_targets, &unpaid_targets)?;
    // CR 608.2c, 702.96a: "each [object] ... those" reads the group of the text that is used.
    let marked = super::result_set::body(printed)?;
    let paid_body = marked.as_ref().unwrap_or(printed);
    let paid_shifted = (shift > 0).then(|| shift_from(paid_body, prefix as i64, shift as i64));
    let since = crate::fields::mark();
    let mut paid = program(paid_shifted.as_ref().unwrap_or(paid_body))?;
    // #3536: the paid body with its slots moved past the unpaid branch's own.
    if let Some(c) = &paid_shifted {
        crate::fields::read_rewritten(since, paid_body, c);
    }
    if let Some(m) = &marked {
        crate::fields::read_rewritten(since, printed, m);
    }
    let since = crate::fields::mark();
    let single = super::result_set::body(unpaid_body)?;
    let unpaid = program(single.as_ref().unwrap_or(unpaid_body))?;
    if let Some(m) = &single {
        crate::fields::read_rewritten(since, unpaid_body, m);
    }
    // Scoped wrong lowering (CR 702.148): the cleaved spell keeps its text.
    if name == "cleave" && crate::toggle::on("cleave-keeps-text") {
        paid = unpaid.clone();
    }
    Ok(vec![
        Ability::Casting(Box::new(casting)),
        Ability::Spell(Body {
            targets,
            effects: vec![Effect::If {
                cond: Cond::AltCostPaid(which),
                then: paid,
                otherwise: unpaid,
            }],
            ..Default::default()
        }),
    ])
}

/// Fixed-pip mana-only cost for Overload, Cleave or Awaken (CR 702.96a, 702.113a, 702.148a).
fn alt_pips(x: &Value, name: &str) -> Result<Pips, Refusal> {
    let c = cost(field(x, "cost"))?;
    match c.parts.as_slice() {
        [CostPart::Mana(m)] if m.x == 0 && m.flex.is_empty() && m.snow == 0 => {
            // Scoped wrong lowering (CR 702.148a): the cleave cost is {0}.
            if name == "cleave" && crate::toggle::on("cleave-cost-free") {
                return Ok(mech::pips(&[0; 6], 0));
            }
            Ok(mech::pips(&m.pips, m.generic))
        }
        _ => Err(shape(&format!("{name} cost"))),
    }
}

/// Plain (non-`UpTo`, non-`Either`, non-conditional) base of a target kind.
fn plain_base(k: TargetKind) -> Option<TargetBase> {
    match k {
        TargetKind::Player => Some(TargetBase::Player),
        TargetKind::Object(z) => Some(TargetBase::Object(z)),
        TargetKind::Any => Some(TargetBase::Any),
        _ => None,
    }
}

/// Combines `unpaid` and `paid` targets for an Overload or Cleave branch:
/// their common prefix stays plain, remaining unpaid targets become
/// [`TargetKind::UnpaidAltOnly`], and remaining paid targets follow as
/// [`TargetKind::PaidAltOnly`]. Returns `(targets, prefix_len, paid_shift)`.
fn alt_targets(paid: &[Target], unpaid: &[Target]) -> Result<(Vec<Target>, usize, usize), Refusal> {
    let prefix = unpaid
        .iter()
        .zip(paid.iter())
        .take_while(|(u, p)| u == p)
        .count();
    let total = unpaid.len() + (paid.len() - prefix);
    if prefix < unpaid.len().max(paid.len()) && total > 8 {
        return Err(shape("cost branch targets"));
    }
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&unpaid[..prefix]);
    for t in &unpaid[prefix..] {
        let b = plain_base(t.kind).ok_or_else(|| shape("cost branch targets"))?;
        out.push(Target {
            kind: TargetKind::UnpaidAltOnly(b),
            ..t.clone()
        });
    }
    for t in &paid[prefix..] {
        let b = plain_base(t.kind).ok_or_else(|| shape("cost branch targets"))?;
        out.push(Target {
            kind: TargetKind::PaidAltOnly(b),
            ..t.clone()
        });
    }
    Ok((out, prefix, unpaid.len() - prefix))
}

/// `v` with every target slot `>= from` moved up by `by` (`Target { slot }`
/// and `Targets(slot)`), but for an ability in it with targets of its own.
pub(super) fn shift_from(v: &Value, from: i64, by: i64) -> Value {
    if super::modal::own_targets(v) {
        return v.clone();
    }
    match v {
        Value::Arr(a) => Value::Arr(a.iter().map(|x| shift_from(x, from, by)).collect()),
        Value::Obj(m) => {
            let k = kind(v);
            Value::Obj(
                m.iter()
                    .map(|(n, x)| {
                        let moved = match (n.as_str(), k) {
                            ("args", Some("Target")) | ("Target", _) => shift_slot(x, from, by),
                            ("args", Some("Targets")) => match x.int() {
                                Some(s) if s >= from => Value::Int(s + by),
                                _ => x.clone(),
                            },
                            _ => shift_from(x, from, by),
                        };
                        (n.clone(), moved)
                    })
                    .collect(),
            )
        }
        other => other.clone(),
    }
}

/// A `Target`'s arguments with `slot >= from` moved up by `by`.
fn shift_slot(a: &Value, from: i64, by: i64) -> Value {
    match a {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(n, x)| match (n.as_str(), x.int()) {
                    ("slot", Some(s)) if s >= from => (n.clone(), Value::Int(s + by)),
                    _ => (n.clone(), shift_from(x, from, by)),
                })
                .collect(),
        ),
        other => shift_from(other, from, by),
    }
}

/// Whether `paid` matches `unpaid`, including when `paid` begins an optional
/// word (`UpTo(_, 0)`) of the same base, filter and players as a required
/// `unpaid` target (CR 702.33d, 601.2c).
fn same_prefix(paid: &Target, unpaid: &Target) -> bool {
    paid == unpaid
        || matches!(
            paid.kind,
            TargetKind::UpTo(b, 0)
                if !matches!(unpaid.kind, TargetKind::UpTo(..))
                    && base(unpaid.kind) == Some(b)
        ) && paid.filter == unpaid.filter
            && paid.players == unpaid.players
}

/// The kind of a target chosen only when the spell was kicked.
const KICKED: fn(TargetBase) -> TargetKind = TargetKind::KickedOnly;

/// The announced targets: the `prefix` both branches share, the unpaid ones
/// after it as [`TargetKind::UnkickedOnly`] slots, then the paid-only extras as
/// `only` ([`TargetKind::KickedOnly`], or [`TargetKind::GiftOnly`] of a promised gift), or as
/// [`TargetKind::UpTo`] slots when continuing an optional word (promoted by `gx-compile` while
/// keeping their up-to mask, CR 702.33g, 702.174m, 601.2c).
pub(super) fn targets(
    paid: &[Target],
    unpaid: &[Target],
    prefix: usize,
    only: fn(TargetBase) -> TargetKind,
) -> Result<Vec<Target>, Refusal> {
    let total = unpaid.len() + paid.len().saturating_sub(prefix);
    if prefix < unpaid.len() && total > super::total_word::MAX_TARGETS {
        return Err(shape("kicker branch targets"));
    }
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&unpaid[..prefix]);
    for t in &unpaid[prefix..] {
        let b = plain_base(t.kind).ok_or_else(|| shape("kicker branch targets"))?;
        out.push(Target {
            kind: TargetKind::UnkickedOnly(b),
            ..t.clone()
        });
    }
    for t in &paid[prefix..] {
        if matches!(t.kind, TargetKind::UpTo(..)) {
            out.push(t.clone());
            continue;
        }
        let b = base(t.kind).ok_or_else(|| shape("kicker branch targets"))?;
        // Wrong lowering (scenario mutant): the slot is asked of an unpaid cast too.
        if crate::toggle::on("bargained-target-always-chosen") {
            out.push(t.clone());
            continue;
        }
        out.push(Target {
            kind: only(b),
            ..t.clone()
        });
    }
    Ok(out)
}

/// Lowers an `Entwine` `CostBranch` (CR 702.42a) on an instant or sorcery to
/// [`Casting::Entwine`] and the modal spell of its `unpaid` branch, checking
/// that `paid` selects all modes with identical options and rules.
fn lower_entwine(
    x: &Value,
    one_shot: bool,
    labelled: bool,
    earlier: &[Ability],
) -> Result<Vec<Ability>, Refusal> {
    if !only_keys(x, &["keyword", "cost", "paid", "unpaid"]) || labelled {
        return Err(shape("entwine branch fields"));
    }
    if !one_shot {
        return Err(shape("entwine branch on a permanent"));
    }
    if earlier.iter().any(|a| matches!(a, Ability::Spell(_))) {
        return Err(shape("two spell abilities"));
    }
    if earlier.iter().any(has_addl_cost) {
        return Err(shape("entwine branch with another additional cost"));
    }
    let casting = entwine_cost(x)?;
    let (paid, unpaid) = (field(x, "paid"), field(x, "unpaid"));
    entwine_branches_ok(paid, unpaid)?;
    // The paid branch is the unpaid one with every mode chosen, checked equal member by member
    // above, so the unpaid lowering is the paid one's too: a member of `paid` is read where
    // that lowering read its equal in `unpaid` (#3536).
    let since = crate::fields::mark();
    let rewritten = super::lanes::paid_reads::copy_branch(unpaid);
    let spell = super::modal::spell(args(rewritten.as_ref().unwrap_or(unpaid)))
        .ok_or_else(|| shape("entwine modes"))??;
    if let Some(copy) = &rewritten {
        crate::fields::read_rewritten(since, unpaid, copy);
    }
    crate::fields::read_rewritten(since, paid, unpaid);
    Ok(vec![Ability::Casting(Box::new(casting)), spell])
}

fn has_addl_cost(a: &Ability) -> bool {
    matches!(
        a,
        Ability::Casting(c)
            if matches!(
                **c,
                Casting::Kicker(_)
                    | Casting::Multikicker(_)
                    | Casting::KickerCost(_)
                    | Casting::Entwine(_)
                    | Casting::BuybackRider
            )
    )
}

fn entwine_branches_ok(paid: &Value, unpaid: &Value) -> Result<(), Refusal> {
    for b in [paid, unpaid] {
        if kind(b) != Some("Spell")
            || !only_keys(args(b), &["announcement", "body"])
            || !only_keys(field(args(b), "announcement"), &["modes", "targets"])
            || !only_keys(field(args(b), "body"), &["instructions"])
        {
            return Err(shape("entwine branch fields"));
        }
    }
    let (pa, ua) = (
        field(args(paid), "announcement"),
        field(args(unpaid), "announcement"),
    );
    let (pm, um) = (field(pa, "modes"), field(ua, "modes"));
    let keys = ["budget", "count", "mechanism", "options", "rules"];
    if pm.is_null() || um.is_null() || !only_keys(pm, &keys) || !only_keys(um, &keys) {
        return Err(shape("entwine modes"));
    }
    let n = i64::try_from(field(um, "options").arr().map_or(0, <[Value]>::len)).unwrap_or(0);
    let cnt = |m: &Value, k: &str| {
        let c = field(field(m, "count"), k);
        (kind(c) == Some("Constant"))
            .then(|| args(c).int())
            .flatten()
    };
    let same = field(pm, "options") == field(um, "options")
        && field(pm, "rules") == field(um, "rules")
        && field(pm, "mechanism") == field(um, "mechanism")
        && field(pm, "budget") == field(um, "budget")
        && field(pa, "targets") == field(ua, "targets")
        && field(args(paid), "body") == field(args(unpaid), "body");
    let valid = n >= 2
        && cnt(pm, "minimum") == Some(n)
        && cnt(pm, "maximum") == Some(n)
        && cnt(um, "maximum").is_some_and(|u| u < n)
        && null(field(um, "rules").get("surcharge"));
    if !same || !valid {
        return Err(shape("entwine modes"));
    }
    Ok(())
}

/// Optional additional cost of an Entwine branch (CR 702.42a, 118.8), its parts as they are printed.
fn entwine_cost(x: &Value) -> Result<Casting, Refusal> {
    let c = cost(field(x, "cost"))?;
    if c.parts.is_empty() {
        return Err(shape("entwine cost"));
    }
    Ok(Casting::Entwine(Box::new(c)))
}

/// Lowers a `Madness` `CostBranch` (CR 702.35a, 702.35b, 107.3a) on an instant
/// or sorcery whose `paid` and `unpaid` branches share identical targets to
/// [`gx_ir::keyword::Keyword::Madness`] (allowing `{X}`) and one spell
/// `If AltCostPaid then paid else unpaid`.
fn lower_madness(
    x: &Value,
    one_shot: bool,
    labelled: bool,
    earlier: &[Ability],
) -> Result<Vec<Ability>, Refusal> {
    use gx_ir::keyword::Keyword;
    if !only_keys(x, &["keyword", "cost", "paid", "unpaid"]) || labelled {
        return Err(shape("madness branch fields"));
    }
    if !one_shot {
        return Err(shape("madness branch on a permanent"));
    }
    if earlier.iter().any(|a| matches!(a, Ability::Spell(_))) {
        return Err(shape("two spell abilities"));
    }
    if earlier
        .iter()
        .any(|a| matches!(a, Ability::Keyword(Keyword::Madness(_))))
    {
        return Err(shape("madness twice"));
    }
    if earlier.iter().any(|a| {
        matches!(
            a,
            Ability::Casting(c)
                if matches!(**c, Casting::Overload(_) | Casting::Cleave(_) | Casting::AlternativeCost(_))
        )
    }) {
        return Err(shape("cost branch with another alternative cost"));
    }
    let c = cost(field(x, "cost"))?;
    let m = match c.parts.as_slice() {
        [CostPart::Mana(m)] if m.flex.is_empty() && m.snow == 0 => *m,
        _ => return Err(shape("madness cost")),
    };
    // CR 601.2d, 702.35a: both branches divide an amount over the same run word, differing by Madness.
    if let Some(body) = divided_both(
        field(x, "paid"),
        field(x, "unpaid"),
        Cond::AltCostPaid(AltCost::Madness),
    ) {
        return Ok(vec![
            Ability::Keyword(Keyword::Madness(m)),
            Ability::Spell(body),
        ]);
    }
    let (paid_targets, paid_body) = branch_parts(field(x, "paid"), "madness branch fields")?;
    let (unpaid_targets, unpaid_body) = branch_parts(field(x, "unpaid"), "madness branch fields")?;
    if paid_targets != unpaid_targets {
        return Err(shape("madness branch targets"));
    }
    Ok(vec![
        Ability::Keyword(Keyword::Madness(m)),
        Ability::Spell(Body {
            targets: unpaid_targets,
            effects: vec![Effect::If {
                cond: Cond::AltCostPaid(AltCost::Madness),
                then: program(paid_body)?,
                otherwise: program(unpaid_body)?,
            }],
            ..Default::default()
        }),
    ])
}

/// Two branches (`paid`, `unpaid`) that both divide an amount over the same single-place run word
/// (`xrun::divided_run`), differing only in the total (`paid` when `cond` holds, `unpaid` otherwise;
/// CR 601.2c, 601.2d, 702.35a). `None` for any other shape.
fn divided_both(paid: &Value, unpaid: &Value, cond: Cond) -> Option<Body> {
    let (pb, p_tot) = super::xrun::divided_run(paid)?;
    let (ub, u_tot) = super::xrun::divided_run(unpaid)?;
    if pb.targets.len() != 1
        || pb.targets != ub.targets
        || pb.effects != ub.effects
        || !pb.totals.is_empty()
        || !ub.totals.is_empty()
    {
        return None;
    }
    let spec = ub.targets[0].clone();
    let max = Num::Expr(Box::new(Expr::Add(
        Num::When(Box::new(cond.clone()), Box::new(p_tot)),
        Num::When(Box::new(Cond::Not(Box::new(cond))), Box::new(u_tot)),
    )));
    Some(Body {
        targets: ub.targets,
        effects: ub.effects,
        counts: vec![TargetCount {
            start: 0,
            places: 1,
            min_x: false,
            max_x: false,
        }],
        read: Some(TargetRead {
            start: 0,
            places: 1,
            max: max.clone(),
        }),
        divided: Some(TargetForm::Divided {
            spec,
            up_to: max.clone(),
            total: max,
        }),
        ..Default::default()
    })
}

/// A kicker `CostBranch` whose `paid` branch divides an amount over a single-place run word
/// (`xrun::divided_run`) while its `unpaid` branch has plain fixed targets (CR 601.2d, 702.33d,
/// 702.33g): the unpaid targets become `UnkickedOnly` at `0..k`, and the run word sits at place `k`
/// with `TargetRead { max: When(Kicked, p_tot) }`. `Ok(None)` for any other shape.
fn divided_kicked(paid: &Value, unpaid: &Value) -> Result<Option<Body>, Refusal> {
    let Some((mut pb, p_tot)) = super::xrun::divided_run(paid) else {
        return Ok(None);
    };
    if pb.targets.len() != 1 || !pb.totals.is_empty() {
        return Ok(None);
    }
    let max_room = super::total_word::MAX_TARGETS;
    let (unpaid_targets, unpaid_effects) = branch(unpaid, false, max_room, (0, 0))?;
    if unpaid_targets.len() + 1 > max_room
        || unpaid_targets
            .iter()
            .any(|t| matches!(t.kind, TargetKind::UpTo(..)))
    {
        return Ok(None);
    }
    let k = u8::try_from(unpaid_targets.len()).map_err(|_| shape("kicker branch targets"))?;
    let mut out_targets = Vec::with_capacity(unpaid_targets.len() + 1);
    for t in unpaid_targets {
        let b = base(t.kind).ok_or_else(|| shape("kicker branch targets"))?;
        out_targets.push(Target {
            kind: TargetKind::UnkickedOnly(b),
            ..t
        });
    }
    let spec = pb.targets.remove(0);
    out_targets.push(spec.clone());
    for e in &mut pb.effects {
        if let Effect::Damage {
            amount: Num::Share(i),
            ..
        } = e
            && *i == 0
        {
            *i = k;
        }
    }
    let max = Num::When(Box::new(Cond::Kicked), Box::new(p_tot));
    let then = if crate::toggle::on("optional-cost-buys-nothing") {
        unpaid_effects.clone()
    } else {
        pb.effects
    };
    Ok(Some(Body {
        targets: out_targets,
        effects: vec![Effect::If {
            cond: Cond::Kicked,
            then,
            otherwise: unpaid_effects,
        }],
        counts: vec![TargetCount {
            start: k,
            places: 1,
            min_x: false,
            max_x: false,
        }],
        read: Some(TargetRead {
            start: k,
            places: 1,
            max: max.clone(),
        }),
        divided: Some(TargetForm::Divided {
            spec,
            up_to: max.clone(),
            total: max,
        }),
        ..Default::default()
    }))
}
