//! `gx-compile::routine::choose_type`: "choose a creature type" and "choose a card name" as the
//! ability resolves (CR 608.2d, 205.3m, 201.4; `Effect::ChooseCreatureType`, `ChooseCardName`).
//!
//! | Effect | Ops | CR |
//! |---|---|---|
//! | `ChooseCreatureType(None)` | `CHOOSE_VALUE rD, #CHOICE_TYPE, ctx.controller` | 608.2d, 205.3m, 607.2 |
//! | `ChooseCreatureType(Some(t))` | `LOAD rD, #t`, `CHOOSE_VALUE rD, #CHOICE_TYPE_EXCEPT, ctx.controller` | 608.2d, 205.3m |
//! | `BindValue(k, PickNumber(lo, hi))` | `LOAD rD, #number_range(lo, hi)`, `CHOOSE_VALUE rD, #CHOICE_NUMBER, ctx.controller`; `Expr::ChosenNumber` reads `rD` | 608.2d, 107.1 |
//! | `ChooseCardName(who, of)` | `CHOOSE_VALUE rD, #name_choice(rule), who` | 608.2d, 201.4, 201.4a |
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
use gx_ir::filter::{CardType, PlayerRef};

/// Emits the choice of a creature type, `except` not offered (module docs).
pub(super) fn line(except: Option<&str>, t: &mut Text<'_>) -> Result<(), Refusal> {
    let d = t.reg()?;
    // Wrong compile (CR 608.2d): "other than" is not read.
    let except = except.filter(|_| !crate::toggle::on("excepted-type-offered"));
    let imm = match except {
        Some(of) => {
            t.lines.push(format!("LOAD r{d}, #{}", t.st.id(of)?));
            gx_prog::op::CHOICE_TYPE_EXCEPT
        }
        None => gx_prog::op::CHOICE_TYPE,
    };
    t.lines
        .push(format!("CHOOSE_VALUE r{d}, #{imm}, ctx.controller"));
    Ok(())
}

/// The lowest and the highest number a choice from `lo` to `hi` offers.
pub(crate) fn ends(lo: u8, hi: u8) -> (u8, u8) {
    // Wrong compile (CR 608.2d, 614.12): the lowest number is not read.
    let from_zero = crate::toggle::on("chosen-number-from-zero");
    // Wrong compile (CR 608.2d, 614.12): the highest number is not offered.
    let short = crate::toggle::on("chosen-number-below-the-highest");
    (if from_zero { 0 } else { lo }, hi - u8::from(short))
}

/// What was chosen that `x` names: a number ([`chosen_number`]) or a colour ([`of_source`]).
pub(super) fn chosen(x: &gx_ir::arith::Expr, t: &mut Text<'_>) -> Result<String, Refusal> {
    match x {
        gx_ir::arith::Expr::ChosenColour => of_source(gx_prog::chosen::kind::COLOUR, t),
        _ => chosen_number(t),
    }
}

/// "The chosen number": the register of the answer in the ability that chose it as it resolves, else the number
/// its source chose as it entered ([`of_source`]).
fn chosen_number(t: &mut Text<'_>) -> Result<String, Refusal> {
    let id = gx_ir::arith::CHOSEN_NUMBER;
    let kept = t.bound_values.iter().rev().find(|b| b.0 == id);
    match kept {
        Some(b) => Ok(format!("r{}", b.1)),
        None => of_source(gx_prog::chosen::kind::NUMBER, t),
    }
}

/// The `GET` code of the value of `kind` ([`gx_prog::chosen::kind`]) that an object keeps.
pub(crate) const fn kept_code(kind: u8) -> u16 {
    gx_prog::filter::prop::CHOSEN as u16 | (kind as u16) << 8
}

/// Emits the read of the value of `kind` that the source of the ability chose, here or as it last existed
/// (CR 607.2d, 608.2h); the operand that holds it, with no value when it chose none.
fn of_source(kind: u8, t: &mut Text<'_>) -> Result<String, Refusal> {
    let d = t.reg()?;
    let code = kept_code(kind);
    t.lines.push(format!("GET r{d}, ctx.self, #{code}"));
    Ok(format!("r{d}"))
}

/// Emits the controller's choice of a number from `lo` to `hi`; the operand that holds it.
pub(super) fn number(lo: u8, hi: u8, t: &mut Text<'_>) -> Result<String, Refusal> {
    let (lo, hi) = ends(lo, hi);
    let range = gx_prog::op::number_range(lo, hi).ok_or("engine:range of a chosen number")?;
    let d = t.reg()?;
    t.lines.push(format!("LOAD r{d}, #{range}"));
    let imm = gx_prog::op::CHOICE_NUMBER;
    t.lines
        .push(format!("CHOOSE_VALUE r{d}, #{imm}, ctx.controller"));
    // Wrong compile (CR 608.2d): the number is the greatest of the range, whatever was chosen.
    let most = || format!("LOAD r{d}, #{hi}");
    t.lines
        .extend(crate::toggle::on("number-range-always-most").then(most));
    Ok(format!("r{d}"))
}

/// Emits the choice by `who` of a card name, one of `of`: the resolving object keeps it, and every later
/// filter with `Filter::ChosenName` reads it there.
pub(super) fn name(who: PlayerRef, of: CardNames, t: &mut Text<'_>) -> Result<(), Refusal> {
    let imm = gx_prog::op::choose::name_choice(name_rule(of).ok_or("engine:card name rule")?);
    // Wrong compile (CR 608.2d): the controller chooses for the player named.
    let you = crate::toggle::on("card-name-chosen-by-controller");
    let seat = super::player(if you { &PlayerRef::You } else { &who }, t)?;
    let d = t.reg()?;
    t.lines.push(format!("CHOOSE_VALUE r{d}, #{imm}, {seat}"));
    Ok(())
}

/// The register the latest `CHOOSE_VALUE` of an immediate `is` holds for wrote its answer to.
fn latest(t: &Text<'_>, is: impl Fn(u16) -> bool) -> Option<u8> {
    t.lines.iter().rev().find_map(|l| {
        let mut args = l.strip_prefix("CHOOSE_VALUE r")?.split(", ");
        let (r, imm) = (args.next()?, args.next()?.strip_prefix('#')?);
        is(imm.parse().ok()?).then(|| r.parse().ok())?
    })
}

/// The register the latest choice of a card name wrote the name to, as [`reg`] for a creature type.
pub(crate) fn name_reg(t: &Text<'_>) -> Option<u8> {
    latest(t, |imm| gx_prog::op::choose::name_rule(imm).is_some())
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
    use gx_prog::op::{CHOICE_TYPE, CHOICE_TYPE_EXCEPT};
    latest(t, |imm| matches!(imm, CHOICE_TYPE | CHOICE_TYPE_EXCEPT))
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
