//! `gx-compile::routine::choose_type`: "choose a creature type" and "choose a card name" as the
//! ability resolves (CR 608.2d, 205.3m, 201.4; `Effect::ChooseCreatureType`, `ChooseCardName`).
//!
//! | Effect | Ops | CR |
//! |---|---|---|
//! | `ChooseCreatureType` | `CHOOSE_VALUE rD, #CHOICE_TYPE, ctx.controller` | 608.2d, 205.3m, 607.2 |
//! | `ChooseCardName` | `CHOOSE_VALUE rD, #name_choice(rule), ctx.controller` | 608.2d, 201.4, 201.4a |
//!
//! The engine poses one decision listing every creature type of the program
//! and keeps the answer on the resolving spell or ability as its chosen type
//! (`gx-core::control::choose::chosen`), so every later filter of the routine
//! with the `CHOSEN_TYPE` atom (`Filter::ChosenType`) reads it. `rD` receives
//! the subtype id, found again by [`reg`] for the effect that makes the
//! type the one a permanent becomes (`effects::emit_pump`).

use super::Text;
use crate::filter::Refusal;
use gx_ir::effect::Effect;
use gx_ir::enter::CardNames;
use gx_ir::filter::CardType;

/// Emits the choice (module docs).
pub(super) fn line(t: &mut Text<'_>) -> Result<(), Refusal> {
    let d = t.reg()?;
    t.lines.push(format!(
        "CHOOSE_VALUE r{d}, #{}, ctx.controller",
        gx_prog::op::CHOICE_TYPE
    ));
    Ok(())
}

/// Emits the choice of a card name, one of `of`: the resolving object keeps it, and every later
/// filter with `Filter::ChosenName` reads it there.
pub(super) fn name(of: CardNames, t: &mut Text<'_>) -> Result<(), Refusal> {
    let imm = gx_prog::op::choose::name_choice(name_rule(of).ok_or("engine:card name rule")?);
    let d = t.reg()?;
    t.lines
        .push(format!("CHOOSE_VALUE r{d}, #{imm}, ctx.controller"));
    Ok(())
}

/// The register the latest choice of a card name wrote the name to, as [`reg`] for a creature type.
pub(super) fn name_reg(t: &Text<'_>) -> Option<u8> {
    t.lines.iter().rev().find_map(|l| {
        let (r, of) = l.strip_prefix("CHOOSE_VALUE r")?.split_once(", #")?;
        let imm = of.strip_suffix(", ctx.controller")?.parse().ok()?;
        gx_prog::op::choose::name_rule(imm)?;
        r.parse().ok()
    })
}

/// The number of the rule `of` in `gx_prog::chosen::NAME_RULES` (CR 201.4a), if it has one.
pub(crate) fn name_rule(of: CardNames) -> Option<u8> {
    // Wrong compile (CR 201.4a): the words before "card name" are not read.
    if crate::toggle::on("card-name-words-unread") {
        return Some(0);
    }
    let bit = |t: CardType| 1u16 << crate::filter::type_bit(t);
    let not = of.is_not.into_iter().flatten().fold(0, |m, t| m | bit(t));
    gx_prog::chosen::NameRule {
        every: of.is.map_or(0, bit),
        none: not,
        no_basic_land: of.no_basic_land,
    }
    .code()
}

/// The register the latest creature-type choice of the routine wrote its subtype id to, read from
/// the lines emitted so far (module docs); `None` before a choice.
pub(crate) fn reg(t: &Text<'_>) -> Option<u8> {
    let tag = format!(", #{}, ctx.controller", gx_prog::op::CHOICE_TYPE);
    t.lines.iter().rev().find_map(|l| {
        l.strip_prefix("CHOOSE_VALUE r")?
            .strip_suffix(tag.as_str())?
            .parse()
            .ok()
    })
}

/// The register of [`reg`] while an effect of the body sets a creature type from it: the effect
/// reads it after it finds its object or set, so no register taken for those may be this one
/// (CR 608.2d). `None` for a body that only filters by the type, which the resolving object keeps.
pub(super) fn kept(t: &Text<'_>) -> Option<u8> {
    // Wrong compile (CR 608.2d): the choice is given up, and the next register taken writes over it.
    if crate::toggle::on("chosen-type-register-reused") {
        return None;
    }
    let sets =
        |e: &&Effect| matches!(e, Effect::Continuous(x) if crate::effects::sets_chosen_type(x));
    let r = reg(t)?;
    crate::walk::all(t.effects).iter().any(sets).then_some(r)
}
