//! `gx-compile::routine::pay_object`: "unless that player sacrifices it" and "you may exile it" as a payment (CR 118.12, 608.2d, 701.21a).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Pay` or `PayBy` (not `must`) of one `Sacrifice` of `One(Target(i))` or of the event's one object (`One(EventSubject)`, lowered as `EventGroup`) | `CHOOSE_OBJS rM, #f, rK` with `rK` the payer's seat and the word "up to one" and `f` the permanents that are that one object; `MOVE_SET s0, #3, #2`; `COUNT_SET rP, s0, #0` | 118.12, 608.2d, 701.21a |
//! | `Pay` or `PayBy` (not `must`) of one `Move { One(SourceBecame), 1, Exile }` where the source became a card in a graveyard ("when this dies, you may exile it. If you do") | the card, if it is still there, in a set register (`follow::gathered`); `COUNT_SET rP, sN, #0`; `JUMP_IF_NOT rP, #end`; `CHOOSE_MAY rP, seat`; `JUMP_IF_NOT rP, #end`; `MOVE_SET sN, #5, #3`; `COUNT_SET rP, sN, #0` | 400.7e, 608.2c, 608.2d |
//! | `Cond::Paid(n)`, `n` this payment's number | a copy of `rP` (`pay::cond`) | 608.2c |
//!
//! The object is named by the ability, so a cost-only frame (which holds
//! neither the ability's targets nor its event) cannot read it (CR 601.2c): the
//! payment has no `PAY_COST` op, and what is paid is the pick, which the payer
//! may decline. The payer may be another player (`PayBy`, CR 118.12: "unless
//! its controller ...") or the ability's controller. A count other than one, a
//! mandatory payment, and a cost with other parts keep their refusals.
//!
//! The card the source became is in its owner's graveyard, whoever controls the
//! ability (CR 404.1), so it is no graveyard leg of a cost, which offers the
//! payer's own cards. With the card gone nobody is asked and nothing is paid.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text, emit_choose_objs_word, filter_ref, player, sacrifice};
use crate::filter::Refusal;
use gx_ir::cost::CostPart;
use gx_ir::effect::{Destination, Effect, Recipient};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::pay::Pay;
use gx_prog::op::choose_objs;

/// The one object `x`'s sacrifice names, as a filter, when `x` is exactly one
/// such optional sacrifice; `None` for any other payment.
fn named(x: &Pay) -> Option<Filter> {
    let [CostPart::Sacrifice { set, count: 1 }] = x.cost.parts.as_slice() else {
        return None;
    };
    Some(match set {
        ObjSet::One(o @ ObjRef::Target(_)) => Filter::SameObject(*o),
        ObjSet::One(ObjRef::EventSubject) | ObjSet::EventGroup => {
            Filter::SameObject(ObjRef::EventSubject)
        }
        _ => return None,
    })
}

/// Whether `effects` (or a branch of one) deal damage to the source's
/// controller: after another player's payment that is "that player" read as the
/// wrong one (the Oracle reading names the payer's seat, CR 118.12), so the
/// payment is not compiled until the reading is fixed.
fn hits_source_controller(effects: &[Effect]) -> bool {
    effects.iter().any(|e| match e {
        Effect::Damage {
            to: Recipient::Players(PlayerSet::One(PlayerRef::ControllerOf(ObjRef::Source))),
            ..
        } => true,
        Effect::If {
            then, otherwise, ..
        } => hits_source_controller(then) || hits_source_controller(otherwise),
        _ => false,
    })
}

/// Compiles `x` paid by `payer` (the ability's controller when `None`) when it
/// is a sacrifice of the object the ability names; `None` for any other payment.
pub(super) fn line(
    x: &Pay,
    payer: Option<&PlayerRef>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Option<Result<(), Refusal>> {
    if t.batched || c.in_mana_ability() {
        return None;
    }
    let exiled = exiles_became(x) && t.became == Zone::Graveyard;
    let top = exiles_top(x);
    let f = named(x);
    if f.is_none() && !exiled && top.is_none() {
        return None;
    }
    if payer.is_some() && hits_source_controller(t.effects) {
        return Some(Err(
            "engine:pay consequence hits the source's controller".into()
        ));
    }
    let payer = payer.unwrap_or(&PlayerRef::You);
    Some(match (f, top) {
        (Some(f), _) => emit(&f, payer, c, t),
        (_, Some(top)) => exile_top(top, payer, c, t),
        _ => exile_became(payer, c, t),
    })
}

/// Whether `x` is "exile the top/bottom (filtered) card of a library/graveyard" and nothing else.
fn exiles_top(x: &Pay) -> Option<&gx_ir::filter::Top> {
    let [
        CostPart::Move {
            set: ObjSet::Top(top),
            count: 1,
            to: Destination::Exile,
        },
    ] = x.cost.parts.as_slice()
    else {
        return None;
    };
    Some(top)
}

/// Optional/unless payment exiling one card taken from an end of a zone (CR 404.2, 608.2d).
fn exile_top(
    top: &gx_ir::filter::Top,
    payer: &PlayerRef,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let n = super::pay::ordinal(t);
    let paid = t.reg()?;
    let mark = t.next;
    let s = sacrifice::free_set(t, "pay exile")?;
    super::each_obj::take_from_end(top, s, c, t)?;
    t.release(mark, c);
    t.lines.push(format!("COUNT_SET r{paid}, s{s}, #0"));
    let gone = super::flow::hole(t);
    let seat = player(payer, t)?;
    t.lines.push(format!("CHOOSE_MAY r{paid}, {seat}"));
    t.release(mark, c);
    let no = super::flow::hole(t);
    t.lines.push(format!("MOVE_SET s{s}, #5, #3"));
    t.lines.push(format!("COUNT_SET r{paid}, s{s}, #0"));
    let end = t.pc();
    super::flow::fill(t, gone, format!("JUMP_IF_NOT r{paid}, #{end}"));
    super::flow::fill(t, no, format!("JUMP_IF_NOT r{paid}, #{end}"));
    t.chosen_pays.push((n, paid));
    Ok(())
}

/// Whether `x` is "exile it" of the card the ability's source became and nothing else.
fn exiles_became(x: &Pay) -> bool {
    matches!(
        x.cost.parts.as_slice(),
        [CostPart::Move {
            set: ObjSet::One(ObjRef::SourceBecame),
            count: 1,
            to: Destination::Exile,
        }]
    )
}

/// The yes or no about the card the source became, its exile and the register that says it was
/// exiled, which each way past the exile leaves 0 (CR 400.7e, 608.2c, 608.2d).
fn exile_became(payer: &PlayerRef, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let n = super::pay::ordinal(t);
    let paid = t.reg()?;
    let mark = t.next;
    let mut card = super::follow::source_became(t.became)?;
    // Test-only wrong compile (CR 404.1): it is looked for in the payer's own graveyard.
    if crate::toggle::on("became-exiled-from-own-graveyard")
        && let ObjSet::Zone { players, .. } = &mut card
    {
        *players = Some(PlayerSet::One(*payer));
    }
    let s = super::follow::gathered(&card, "pay exile", c, t)?;
    t.release(mark, c);
    t.lines.push(format!("COUNT_SET r{paid}, s{s}, #0"));
    let gone = super::flow::hole(t);
    let seat = player(payer, t)?;
    t.lines.push(format!("CHOOSE_MAY r{paid}, {seat}"));
    t.release(mark, c);
    let no = super::flow::hole(t);
    t.lines.push(format!("MOVE_SET s{s}, #5, #3"));
    t.lines.push(format!("COUNT_SET r{paid}, s{s}, #0"));
    super::linked::moved_paid(s, 5, t)?;
    let end = t.pc();
    // Test-only wrong compile (CR 608.2d): the question is asked with no card there.
    let ask = if crate::toggle::on("may-became-asks") {
        gone + 1
    } else {
        end
    };
    super::flow::fill(t, gone, format!("JUMP_IF_NOT r{paid}, #{ask}"));
    super::flow::fill(t, no, format!("JUMP_IF_NOT r{paid}, #{end}"));
    // Test-only wrong compile (CR 608.2c): a no is paid too.
    if crate::toggle::on("became-exile-always-paid") {
        t.lines.push(format!("LOAD r{paid}, #1"));
    }
    t.chosen_pays.push((n, paid));
    Ok(())
}

/// The pick of the named permanent, its move and the register that says it moved.
fn emit(f: &Filter, payer: &PlayerRef, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if sacrifice::free_set(t, "move")? != 0 {
        return Err("engine:move beside a set register".into());
    }
    let n = super::pay::ordinal(t);
    let paid = t.reg()?;
    let mark = t.next;
    // Test-only wrong compiles (CR 118.12, 701.21a): the controller is asked,
    // or any permanent is offered.
    let any = Filter::AllOf(Vec::new());
    let f = if crate::toggle::on("pay-object-offers-any") {
        &any
    } else {
        f
    };
    let f = filter_ref(c, f, t)?;
    let payer = if crate::toggle::on("pay-object-asks-controller") {
        &PlayerRef::You
    } else {
        payer
    };
    let seat = player(payer, t)?;
    let k = t.reg()?;
    let mask = t.reg()?;
    emit_choose_objs_word(k, &seat, 0, 1, choose_objs::PAY_MAY, c, t);
    t.lines.push(format!("CHOOSE_OBJS r{mask}, {f}, r{k}"));
    t.next = mark;
    t.lines.push("MOVE_SET s0, #3, #2".into());
    t.lines.push(format!("COUNT_SET r{paid}, s0, #0"));
    t.chosen_pays.push((n, paid));
    Ok(())
}

/// Upgrades a fixed-object payment (`pay_object::emit`) whose result register
/// is `paid` from [`choose_objs::PAY_MAY`] to [`choose_objs::PAY_UNLESS`] when
/// a later `Not(Paid)` or `otherwise` arm makes declining consequential
/// (CR 118.12). Non-`pay_object` entries in `chosen_pays` are left unchanged.
pub(super) fn mark_unless(paid: u8, c: &mut Compiled, t: &Text<'_>) {
    let want = format!("COUNT_SET r{paid}, s0, #0");
    let Some(i) = t.lines.iter().rposition(|l| l == &want) else {
        return;
    };
    let Some(off) = i
        .checked_sub(3)
        .and_then(|j| t.lines.get(j))
        .and_then(|l| l.rsplit_once("k@F"))
        .and_then(|(_, s)| s.parse::<usize>().ok())
    else {
        return;
    };
    if let Some(w) = c.words.get_mut(off)
        && *w == choose_objs::pack(0, 1, choose_objs::PAY_MAY)
    {
        *w = choose_objs::pack(0, 1, choose_objs::PAY_UNLESS);
    }
}
