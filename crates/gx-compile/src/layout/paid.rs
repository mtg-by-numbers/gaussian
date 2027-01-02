//! `gx-compile::layout::paid`: the object an activated ability's cost
//! sacrificed becomes the ability's X (CR 400.7j, 608.2h, 107.3c).
//!
//! "{B}, {T}, sacrifice another creature: create X 2/2 black Zombie tokens,
//! where X is the sacrificed creature's power" reads the cost part's object at
//! resolution. The engine leg [`leg::SACRIFICE_OTHER_POWER`] writes that
//! object's last-known power into the ability's X (M1D-4a); this module marks
//! the leg so a routine reading `ctx.x` is fed, and refuses every other use of
//! a paid object. "Sacrifice a creature: ... equal to the sacrificed
//! creature's toughness" (or power, or an artifact's mana value) where the
//! sacrifice may be the source itself takes the recording leg of that number
//! that may take the source (`gx_prog::spell_legs`: `SACRIFICE_POWER`,
//! `SACRIFICE_TOUGHNESS`, `SACRIFICE_MANA_VALUE`), and "another" toughness
//! or mana value (`SACRIFICE_OTHER_TOUGHNESS`, `SACRIFICE_OTHER_MANA_VALUE`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Prop};
use gx_prog::spell::{self, leg};

use crate::filter::Refusal;
use crate::routine::targets::{
    paid_attacked_mask, paid_cond, paid_held_mask, paid_mask, paid_other, paid_prop, paid_second,
};

/// Whether `f` excludes the ability's source at any depth (CR 109.2).
fn excludes_source(f: &Filter) -> bool {
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    match f {
        x if *x == other => true,
        Filter::AllOf(v) => v.iter().any(excludes_source),
        _ => false,
    }
}

/// Whether the sacrifice at part `k` is "another creature" (CR 109.2).
fn another(set: &ObjSet) -> bool {
    let ObjSet::Zone { filter, .. } = set else {
        return false;
    };
    excludes_source(filter)
}

/// Marks the sacrifice leg `body` reads as the paid object's power, toughness
/// or mana value, returning whether it did (CR 400.7j, 608.2h). Refuses
/// unless every read is `Expr::Of(p, ObjRef::Paid(k))` for one `p` and one
/// `k`, part `k` is a sacrifice of count 1, and no mana part has `X`
/// (CR 107.3c).
pub(super) fn mark(
    cost: &Cost,
    body: &Body,
    legs: &mut Vec<spell::Leg>,
    st: &crate::filter::Subtypes,
) -> Result<bool, Refusal> {
    reads_departed_source(cost, body)?;
    if let Some((k, tests)) = paid_cond(body) {
        return mark_tests(cost, body, legs, (k, &tests), st);
    }
    let (held_trig, held_copy) = paid_held_mask(body);
    let held = held_trig | held_copy;
    if held == 0 {
        return mark_read(cost, body, legs);
    }
    let reads = paid_mask(body) | paid_attacked_mask(body) != 0
        || paid_other(body)
        || crate::routine::targets::share_mask(&body.effects) != 0;
    if reads || (held_trig != 0 && held_copy != 0) || held.count_ones() != 1 {
        return Err("compile:paid object two reads".into());
    }
    mark_held(cost, held.trailing_zeros(), legs, held_copy != 0)
}

/// [`mark`] for a body that reads a number of the paid object.
fn mark_read(cost: &Cost, body: &Body, legs: &mut Vec<spell::Leg>) -> Result<bool, Refusal> {
    let mask = paid_mask(body);
    let attacked = paid_attacked_mask(body);
    if mask == 0 && attacked == 0 {
        return Ok(false);
    }
    if attacked != 0 {
        if mask != 0 || paid_other(body) || attacked.count_ones() != 1 {
            return Err("compile:paid object two reads".into());
        }
        return mark_attacked(cost, attacked.trailing_zeros(), legs);
    }
    if mask.count_ones() != 1 || paid_other(body) {
        return Err("compile:paid object two reads".into());
    }
    let k = mask.trailing_zeros();
    let part = cost.parts.get(k as usize);
    let sacrifice = match part {
        Some(CostPart::Sacrifice { count: 1, set }) => Some(set),
        Some(
            CostPart::Discard { count: 1, .. }
            | CostPart::TapUntapped { count: 1, .. }
            | CostPart::Move { count: 1, .. },
        ) => None,
        _ => return Err("compile:paid object non-sacrifice".into()),
    };
    // CR 107.3c: an `{X}` in the cost is chosen on announcement, so it can
    // never be the sacrificed object's power.
    if cost
        .parts
        .iter()
        .any(|p| matches!(p, CostPart::Mana(m) if m.x > 0))
    {
        return Err("compile:paid object with x".into());
    }
    // `ability_row` pushes one leg per flex pip on a mana part (already checked
    // `m.x == 0`), none for `{T}`, and one for every other part.
    let before: usize = cost.parts[..k as usize]
        .iter()
        .map(|p| match p {
            CostPart::Mana(m) => crate::mech::flex_pips(m).len(),
            CostPart::Tap => 0,
            _ => 1,
        })
        .sum();
    let Some(l) = legs.get_mut(before) else {
        return Err("compile:paid object leg".into());
    };
    let Some(set) = sacrifice else {
        // CR 602.2b: a second number has a record only beside a sacrifice.
        if paid_second(body).is_some() {
            return Err("compile:paid object two reads".into());
        }
        return record(paid_prop(body), before, legs);
    };
    // The release nests "another" in the set's card-kind conjunction
    // (`AllOf([Permanent, AllOf([Type, Not(SameObject(Source))]))]`), which
    // `parts::leg` reads as a plain sacrifice; the compiled filter still
    // excludes the source, so it is "another" all the same (CR 109.2).
    let other = match l.kind {
        leg::SACRIFICE_OTHER => true,
        leg::SACRIFICE => another(set),
        _ => return Err("compile:paid object leg kind".into()),
    };
    l.kind = match (paid_prop(body), other) {
        (Some(Prop::Power), true) => leg::SACRIFICE_OTHER_POWER,
        (Some(Prop::Power), false) => gx_prog::spell_legs::SACRIFICE_POWER,
        (Some(Prop::Toughness), true) => gx_prog::spell_legs::SACRIFICE_OTHER_TOUGHNESS,
        (Some(Prop::Toughness), false) => gx_prog::spell_legs::SACRIFICE_TOUGHNESS,
        (Some(Prop::ManaValue), false) => gx_prog::spell_legs::SACRIFICE_MANA_VALUE,
        (Some(Prop::ManaValue), true) => gx_prog::spell_legs::SACRIFICE_OTHER_MANA_VALUE,
        (None, _) => return Err("compile:paid object two reads".into()),
        _ => return Err("compile:paid object prop".into()),
    };
    if let Some(p) = paid_second(body) {
        // CR 400.7j, 602.2b: "another" only, so the one leg that pays the
        // object is the one the record names.
        if !other {
            return Err("compile:paid object two reads".into());
        }
        let kind = l.kind;
        if legs.iter().filter(|l| l.kind == kind).count() != 1 {
            return Err("compile:paid object leg kind".into());
        }
        legs.push(spell::Leg {
            kind: gx_prog::spell_legs::RECORD_PAID,
            n: u16::from(kind) << 8 | u16::from(gx_prog::spell_legs::SECOND | code_of(p)?),
            filter: gx_prog::filter::Filter::ANY,
        });
    }
    Ok(true)
}

/// Records whether the object paid for cost part `k` passes each of `tests`, a
/// `RECORD_PAID` leg with the code `MATCHES` for each: the engine writes one
/// bit of X for each, as the object is paid (CR 400.7j, 608.2h). The paying leg
/// keeps its kind, the cost's only one of it.
fn mark_tests(
    cost: &Cost,
    body: &Body,
    legs: &mut Vec<spell::Leg>,
    (k, tests): (u8, &[Filter]),
    st: &crate::filter::Subtypes,
) -> Result<bool, Refusal> {
    let (trig, copy) = paid_held_mask(body);
    let second = beside_tests(body, k)?;
    if paid_attacked_mask(body) | trig | copy != 0
        || paid_other(body)
        || crate::routine::targets::share_mask(&body.effects) != 0
        || tests.len() > 2
    {
        return Err("compile:paid object two reads".into());
    }
    let kinds: &[u8] = match cost.parts.get(usize::from(k)) {
        Some(CostPart::Sacrifice { count: 1, set }) if !matches!(set, ObjSet::One(_)) => {
            &[leg::SACRIFICE, leg::SACRIFICE_OTHER]
        }
        Some(CostPart::Discard { count: 1, .. }) => &[leg::DISCARD, leg::DISCARD_RANDOM],
        _ => return Err("compile:paid object non-sacrifice".into()),
    };
    // CR 107.3c: an `{X}` in the cost is chosen on announcement.
    if (cost.parts.iter()).any(|p| matches!(p, CostPart::Mana(m) if m.x > 0)) {
        return Err("compile:paid object with x".into());
    }
    let mut of = legs.iter().filter(|l| kinds.contains(&l.kind));
    let (Some(l), None) = (of.next(), of.next()) else {
        return Err("compile:paid object leg kind".into());
    };
    if l.n != 1 {
        return Err("compile:paid object leg kind".into());
    }
    let n = u16::from(l.kind) << 8 | u16::from(gx_prog::spell_legs::MATCHES);
    for f in tests {
        let filter = crate::filter::compile(f, crate::filter::Site::Other, st)?;
        legs.push(spell::Leg {
            kind: gx_prog::spell_legs::RECORD_PAID,
            n,
            filter,
        });
    }
    if let Some(p) = second {
        legs.push(spell::Leg {
            kind: gx_prog::spell_legs::RECORD_PAID,
            n: n & 0xFF00 | u16::from(gx_prog::spell_legs::SECOND | code_of(p)?),
            filter: gx_prog::filter::Filter::ANY,
        });
    }
    Ok(true)
}

/// The one number the body reads of the object paid for cost part `k`, whose tests take X.
fn beside_tests(body: &Body, k: u8) -> Result<Option<Prop>, Refusal> {
    let (mask, p) = (paid_mask(body), paid_second(body));
    if mask != 0 && (mask != 1 << k || p != paid_prop(body)) {
        return Err("compile:paid object two reads".into());
    }
    Ok(p)
}

/// CR 605.3b: a mana ability has no stack object to hold a second number.
pub(in crate::layout) fn second_off_stack(legs: &[spell::Leg], mana: bool) -> Result<(), Refusal> {
    let second = |l: &spell::Leg| {
        l.kind == gx_prog::spell_legs::RECORD_PAID
            && l.n & u16::from(gx_prog::spell_legs::SECOND | gx_prog::spell_legs::BECAME) != 0
    };
    if mana && legs.iter().any(second) {
        return Err("compile:paid object two reads".into());
    }
    Ok(())
}

/// The `prop` code of a number a paid object may hand the effect.
fn code_of(p: Prop) -> Result<u8, Refusal> {
    use gx_prog::filter::prop;
    match p {
        Prop::Power => Ok(prop::POWER),
        Prop::Toughness => Ok(prop::TOUGHNESS),
        Prop::ManaValue => Ok(prop::MANA_VALUE),
        Prop::StationPower => Ok(prop::STATION_POWER),
        _ => Err("compile:paid object prop".into()),
    }
}

/// A discarded or exiled card's number, or a tapped creature's power (CR 400.7j,
/// 602.2b): the paying leg at `at` stays as it is and a `RECORD_PAID` leg
/// beside it makes the engine write the number as the object is paid. The
/// leg's kind must be the cost's only one of that kind, since the record names
/// the leg by kind. Any other leg or number refuses by name.
fn record(p: Option<Prop>, at: usize, legs: &mut Vec<spell::Leg>) -> Result<bool, Refusal> {
    use gx_prog::filter::prop;
    let Some(l) = legs.get(at) else {
        return Err("compile:paid object leg".into());
    };
    let (kind, n) = (l.kind, l.n);
    let code = match (kind, p) {
        (leg::DISCARD | leg::DISCARD_RANDOM, Some(Prop::ManaValue)) => prop::MANA_VALUE,
        (gx_prog::spell_legs::EXILE_FROM_GRAVEYARD, Some(Prop::ManaValue)) => prop::MANA_VALUE,
        (leg::TAP_UNTAPPED | gx_prog::spell_legs::EXILE_FROM_GRAVEYARD, Some(Prop::Power)) => {
            prop::POWER
        }
        (leg::TAP_UNTAPPED, Some(Prop::StationPower)) => prop::STATION_POWER,
        _ => return Err("compile:paid object prop".into()),
    };
    if n != 1 || legs.iter().filter(|l| l.kind == kind).count() != 1 {
        return Err("compile:paid object leg kind".into());
    }
    legs.push(spell::Leg {
        kind: gx_prog::spell_legs::RECORD_PAID,
        n: u16::from(kind) << 8 | u16::from(code),
        filter: gx_prog::filter::Filter::ANY,
    });
    Ok(true)
}

/// Records the defender of the attacker returned by cost part `k` via
/// `RECORD_PAID` (`leg::MOVE << 8 | prop::ATTACKED`, CR 702.49c, 400.7j).
fn mark_attacked(cost: &Cost, k: u32, legs: &mut Vec<spell::Leg>) -> Result<bool, Refusal> {
    if !matches!(
        cost.parts.get(k as usize),
        Some(CostPart::Move { count: 1, .. })
    ) {
        return Err("compile:paid object non-move".into());
    }
    if cost
        .parts
        .iter()
        .any(|p| matches!(p, CostPart::Mana(m) if m.x > 0))
    {
        return Err("compile:paid object with x".into());
    }
    let at: usize = cost.parts[..k as usize]
        .iter()
        .map(|p| match p {
            CostPart::Mana(m) => crate::mech::flex_pips(m).len(),
            CostPart::Tap => 0,
            _ => 1,
        })
        .sum();
    if legs.get(at).is_none_or(|l| l.kind != leg::MOVE || l.n != 1)
        || legs.iter().filter(|l| l.kind == leg::MOVE).count() != 1
    {
        return Err("compile:paid object leg kind".into());
    }
    legs.push(spell::Leg {
        kind: gx_prog::spell_legs::RECORD_PAID,
        n: u16::from(leg::MOVE) << 8 | u16::from(gx_prog::filter::prop::ATTACKED),
        filter: gx_prog::filter::Filter::ANY,
    });
    Ok(false)
}

/// Records what the sacrifice (`!copy`) or exile from a hand or a graveyard (`copy`) at cost
/// part `k` made of the object, for the delayed trigger or copy that
/// holds it (`RECORD_PAID` with `BECAME`; CR 400.7j, 603.7c, 707.2). A copy of a
/// sacrificed object is of the permanent as it last existed, so it holds that one
/// (`OBJECT`; CR 608.2h), whose power takes X. The leg keeps its kind, the cost's only one of it.
fn mark_held(cost: &Cost, k: u32, legs: &mut Vec<spell::Leg>, copy: bool) -> Result<bool, Refusal> {
    use gx_ir::effect::Destination;
    use gx_ir::filter::Zone;
    let part = cost.parts.get(k as usize);
    let left = copy && matches!(part, Some(CostPart::Sacrifice { .. }));
    if left && (cost.parts.iter()).any(|p| matches!(p, CostPart::Mana(m) if m.x > 0)) {
        return Err("compile:paid object with x".into());
    }
    let match_kind: fn(u8) -> bool = match (copy, part) {
        (_, Some(CostPart::Sacrifice { count: 1, .. })) => {
            |kind| matches!(kind, leg::SACRIFICE | leg::SACRIFICE_OTHER)
        }
        (
            true,
            Some(CostPart::Move {
                count: 1,
                to: Destination::Exile,
                set:
                    ObjSet::Zone {
                        zone: Zone::Graveyard,
                        ..
                    },
            }),
        ) => |kind| kind == gx_prog::spell_legs::EXILE_FROM_GRAVEYARD,
        (
            true,
            Some(CostPart::Move {
                count: 1,
                to: Destination::Exile,
                set: ObjSet::Zone {
                    zone: Zone::Hand, ..
                },
            }),
        ) => |kind| kind == gx_prog::spell_legs::EXILE_FROM_HAND,
        (
            true,
            Some(CostPart::Move {
                count: 1,
                to: Destination::Exile,
                set:
                    ObjSet::Zone {
                        zone: Zone::Battlefield,
                        ..
                    },
            }),
        ) => |kind| kind == gx_prog::part::MOVE_EXILE,
        _ => return Err("compile:paid object non-sacrifice".into()),
    };
    let mut of = legs.iter().filter(|l| match_kind(l.kind));
    let (Some(l), None) = (of.next(), of.next()) else {
        return Err("compile:paid object leg kind".into());
    };
    if l.n != 1 {
        return Err("compile:paid object leg kind".into());
    }
    let code = if left {
        gx_prog::spell_legs::OBJECT | gx_prog::filter::prop::POWER
    } else {
        gx_prog::spell_legs::BECAME
    };
    legs.push(spell::Leg {
        kind: gx_prog::spell_legs::RECORD_PAID,
        n: u16::from(l.kind) << 8 | u16::from(code),
        filter: gx_prog::filter::Filter::ANY,
    });
    Ok(false)
}

/// Whether additional cost leg `rec` supports a spell `RECORD_PAID` read.
fn spell_paid_leg_ok(pay_kind: u8, n: u16, obj_only: bool) -> bool {
    let base = matches!(
        pay_kind,
        leg::SACRIFICE | leg::DISCARD | gx_prog::spell_legs::EXILE_FROM_GRAVEYARD
    ) || gx_prog::part::of(pay_kind).picks_to_show();
    let public = matches!(
        pay_kind,
        leg::SACRIFICE | gx_prog::spell_legs::EXILE_FROM_GRAVEYARD
    );
    base && n == 1 && (!obj_only || public)
}

/// Resolves the `(code, filter)` for a spell's primary `RECORD_PAID` record.
fn spell_paid_code(
    obj_only: bool,
    cond: Option<(u8, Vec<Filter>)>,
    mask: u8,
    body: &Body,
    st: &crate::filter::Subtypes,
) -> Result<(u8, gx_prog::filter::Filter), Refusal> {
    if obj_only {
        return Ok((gx_prog::spell_legs::OBJECT, gx_prog::filter::Filter::ANY));
    }
    match cond {
        Some((0, fs)) if fs.len() == 1 => Ok((
            gx_prog::spell_legs::MATCHES,
            crate::filter::compile(&fs[0], crate::filter::Site::Other, st)?,
        )),
        Some((0, _)) => Err("compile:paid object two reads".into()),
        Some(_) => Err("compile:paid object leg".into()),
        None if mask != 1 => Err("compile:paid object leg".into()),
        None => {
            let p = paid_prop(body).ok_or_else(|| "compile:paid object two reads".to_owned())?;
            Ok((code_of(p)?, gx_prog::filter::Filter::ANY))
        }
    }
}

/// Validates a spell's additional cost of picking an object that stays against the read `code` (CR 608.2h):
/// mana value is read from X; power is read from the live object where it was picked (falling back to X).
fn check_reveal_spell(
    pay_kind: u8,
    code: u8,
    (modal, divided, second): (bool, bool, bool),
) -> Result<(), Refusal> {
    if !gx_prog::part::of(pay_kind).picks_to_show() {
        return Ok(());
    }
    let live_hand = code == gx_prog::filter::prop::POWER && !modal && !divided && !second;
    let beheld = pay_kind != gx_prog::part::REVEAL;
    if !live_hand && (beheld || code != gx_prog::filter::prop::MANA_VALUE || second) {
        return Err("compile:a number of a shown card that can change".into());
    }
    Ok(())
}

/// Pushes one `RECORD_PAID` casting record onto `row`.
fn push_spell_record(
    row: &mut super::Row,
    pay_kind: u8,
    code: u8,
    filter: gx_prog::filter::Filter,
) -> Result<(), Refusal> {
    if row.casting.records.len() >= crate::casting::MAX_PER_FACE {
        return Err("engine:casting records".into());
    }
    row.casting.records.push(gx_prog::casting::Casting {
        flags: 0,
        alt: spell::Leg {
            kind: gx_prog::spell_legs::RECORD_PAID,
            n: u16::from(pay_kind) << 8 | u16::from(code),
            filter,
        },
        ..Default::default()
    });
    Ok(())
}

/// Marks a spell reading a pre-move property or filter test of its required
/// additional sacrifice/discard (`RECORD_PAID` casting record, CR 400.7j, 608.2h).
pub(super) fn mark_spell(
    row: &mut super::Row,
    body: &Body,
    st: &crate::filter::Subtypes,
) -> Result<bool, Refusal> {
    let (mask, cond) = (paid_mask(body), paid_cond(body));
    let (ht, hc) = paid_held_mask(body);
    let extra = paid_attacked_mask(body) | ht | hc;
    if mask == 0 && cond.is_none() && extra == 0 && !paid_other(body) {
        return Ok(false);
    }
    let mut addl = row
        .casting
        .records
        .iter()
        .filter(|r| r.flags & gx_prog::casting::flag::ADDITIONAL != 0 && r.alt.kind != 0);
    let (Some(rec), None) = (addl.next(), addl.next()) else {
        return Err("compile:paid object outside activation".into());
    };
    let second = paid_second(body);
    let modal = body
        .effects
        .iter()
        .any(|e| matches!(e, Effect::Modal(_) | Effect::ModalPick(_)));
    let obj_only = hc == 1 && mask == 0 && cond.is_none() && (extra ^ hc) == 0 && second.is_none();
    let taken = (second.is_some() || obj_only) && (modal || body.divided.is_some());
    if (!obj_only && extra != 0) || paid_other(body) || taken || (mask != 0 && cond.is_some()) {
        return Err("compile:paid object two reads".into());
    }
    if row.x != 0 {
        return Err("compile:paid object with x".into());
    }
    let pay_kind = rec.alt.kind;
    if !spell_paid_leg_ok(pay_kind, rec.alt.n, obj_only) {
        return Err("compile:paid object leg kind".into());
    }
    let (code, filter) = spell_paid_code(obj_only, cond, mask, body, st)?;
    check_reveal_spell(
        pay_kind,
        code,
        (modal, body.divided.is_some(), second.is_some()),
    )?;
    push_spell_record(row, pay_kind, code, filter)?;
    if let Some(p) = second {
        push_spell_record(
            row,
            pay_kind,
            gx_prog::spell_legs::SECOND | code_of(p)?,
            gx_prog::filter::Filter::ANY,
        )?;
    }
    Ok(true)
}

/// Records the mana value of the permanent that a cost of the spell returned, as X of it, when the permanent it
/// becomes enters with so many counters (CR 400.7j, 608.2h, 614.1c).
pub(super) fn mark_entry(row: &mut super::Row, e: &gx_ir::enter::Entry) -> Result<(), Refusal> {
    use gx_ir::value::Value;
    let of = |n: &Value| match n {
        Value::When(_, n) => crate::enter::of_paid(n),
        n => crate::enter::of_paid(n),
    };
    if !e.counters.iter().any(|(_, n)| of(n)) {
        return Ok(());
    }
    if row.x != 0 {
        return Err("compile:paid object with x".into());
    }
    if row.casting.records.len() >= crate::casting::MAX_PER_FACE {
        return Err("engine:casting records".into());
    }
    // Wrong compile (scenario mutant `ReturnedCreatureUnrecorded`): the number is not written.
    if !crate::toggle::on("returned-creature-unrecorded") {
        row.casting.records.push(gx_prog::casting::Casting {
            flags: 0,
            alt: spell::Leg {
                kind: gx_prog::spell_legs::RECORD_PAID,
                n: u16::from(leg::MOVE) << 8 | u16::from(gx_prog::filter::prop::MANA_VALUE),
                filter: gx_prog::filter::Filter::ANY,
            },
            ..Default::default()
        });
    }
    Ok(())
}

/// Refuses `compile:paid object outside activation` when a body outside an
/// activated ability reads a paid object: only an activation has cost parts
/// (CR 400.7j).
pub(crate) fn none(body: &Body) -> Result<(), Refusal> {
    let (ht, hc) = paid_held_mask(body);
    if paid_mask(body) | paid_attacked_mask(body) | ht | hc != 0
        || paid_cond(body).is_some()
        || paid_other(body)
    {
        return Err("compile:paid object outside activation".into());
    }
    Ok(())
}

/// CR 608.2h, 605.3b: a mana ability whose cost sacrifices its source and
/// whose amount is read from that source (its counters or its power) would
/// read the source after it left. A mana ability does not use the stack, so no
/// last-known row is held for it and the read would answer 0: refused by name
/// (`engine:counters as it last existed`), never a wrong number.
fn reads_departed_source(cost: &gx_ir::cost::Cost, body: &Body) -> Result<(), Refusal> {
    use gx_ir::arith::Expr;
    use gx_ir::filter::{ObjRef, ObjSet};
    use gx_ir::value::Value;
    let leaves = cost.parts.iter().any(|p| {
        matches!(
            p,
            CostPart::Sacrifice {
                set: ObjSet::One(ObjRef::Source),
                ..
            }
        )
    });
    let reads = crate::walk::all(&body.effects).iter().any(|e| {
        matches!(
            e,
            Effect::AddManaCounted {
                count: Value::Expr(x),
                ..
            } if matches!(
                &**x,
                Expr::CountersOn(_, ObjRef::Source) | Expr::Of(_, ObjRef::Source)
            )
        )
    });
    if leaves && reads {
        return Err("engine:counters as it last existed".into());
    }
    Ok(())
}

/// Turns the `RECORD_PAID` leg of a tapped creature's power into one that
/// writes the creature itself, so the effect reads its power as it resolves
/// (CR 608.2h, 400.7j); whether there was one. A mana ability keeps the number
/// (CR 605.3b: it has no stack object to hold the creature).
pub(super) fn object_leg(legs: &mut [spell::Leg]) -> bool {
    let base = u16::from(leg::TAP_UNTAPPED) << 8;
    let wants = [
        base | u16::from(gx_prog::filter::prop::POWER),
        base | u16::from(gx_prog::filter::prop::STATION_POWER),
    ];
    legs.iter_mut()
        .find(|l| l.kind == gx_prog::spell_legs::RECORD_PAID && wants.contains(&l.n))
        .map(|l| l.n |= u16::from(gx_prog::spell_legs::OBJECT))
        .is_some()
}

/// `c`, or the routine recompiled to read the tapped creature's power as the
/// ability resolves when `on` and the cost has that leg (CR 608.2h).
pub(super) fn object_read(
    c: crate::routine::Compiled,
    on: bool,
    (legs, cost, body, st): (&mut [spell::Leg], &Cost, &Body, &crate::filter::Subtypes),
) -> Result<crate::routine::Compiled, Refusal> {
    if on && object_leg(legs) {
        return crate::routine::compile_paid_object(body, cost, st);
    }
    Ok(c)
}
