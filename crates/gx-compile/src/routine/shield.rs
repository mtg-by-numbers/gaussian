//! `gx-compile::routine::shield`: a damage-prevention shield for the turn
//! (CR 615.1, 615.3).
//!
//! A created shield is one body shield row (07 "Body shield rows",
//! D-M1S-3): `SHIELD recipient, remaining` stages a `ShieldAdd` whose
//! `rider` is this routine's id, and the program serves the row's definition
//! by that id ([`crate::replace::created`]) — kind, combat qualifier, and the
//! source clause. The row names no recipient ([`SHIELD_NO_RECIPIENT`]): the definition's
//! affected filter says every recipient, and the shield is "all", so
//! `remaining` is [`SHIELD_ALL`]. CR 615.3: it prevents the damage dealt after
//! it resolves, and the cleanup ends it at end of turn (CR 514.2).

use super::guards::resolve_obj;
use super::{
    Compiled, Text, each_obj, each_seat, emit_choose_objs_word, filter_ref, one_obj, sacrifice,
    seats,
};
use crate::filter::Refusal;
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerSet, Zone};
use gx_ir::shield::{CreatedShield, NextSource, NextThen, NextTime, RedirectTo};
use gx_ir::value::Value;
use gx_prog::op::{
    SHIELD_ALL_SOURCE, SHIELD_ALL_SOURCE_ANY, SHIELD_NO_RECIPIENT, SHIELD_ONCE_SOURCE,
    SHIELD_ONCE_SOURCE_ANY, SHIELD_ONCE_SOURCE_ANY_BACK, SHIELD_ONCE_SOURCE_ANY_EXILE,
    SHIELD_ONCE_SOURCE_ANY_GAIN, SHIELD_ONCE_SOURCE_ANY_YOU, SHIELD_ONCE_SOURCE_BACK,
    SHIELD_ONCE_SOURCE_EXILE, SHIELD_ONCE_SOURCE_GAIN, SHIELD_ONCE_SOURCE_YOU, SHIELD_PLAIN,
    SHIELD_PROP_ARTIFACT, SHIELD_PROP_CHOSEN, SHIELD_PROP_LAND, SHIELD_PROPS_SHIFT,
    SHIELD_REDIRECT_DEST, SHIELD_REDIRECT_THIS, SHIELD_REDIRECT_YOU, choose_objs,
};

/// `remaining` of a shield that prevents all of an amount (07-shield.toml).
pub const SHIELD_ALL: u16 = 0xFFFF;

/// Compiles the shield `x` into `t`: the `SHIELD` op that stages its row.
/// The definition the row is served by is [`crate::replace::created`]'s;
/// `x`'s source clause and combat qualifier live there, not in the routine.
pub(super) fn line(x: &CreatedShield, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    // A shield's recipient is its definition's affected filter's, and
    // its amount is all of the event's. A shield from one target's damage
    // records that target as the row's object (CR 611.2c): the op makes no
    // row when it no longer resolves (CR 608.2b).
    let spell = of_target_spell(x, t)?;
    let x = spell.as_ref().unwrap_or(x);
    if let Filter::AnyOf(parts) = &x.sources
        && !parts.is_empty()
        && parts
            .iter()
            .all(|p| matches!(p, Filter::SameObject(ObjRef::Target(_) | ObjRef::Source)))
    {
        let one = CreatedShield {
            sources: Filter::SameObject(ObjRef::Source),
            ..x.clone()
        };
        let def = crate::replace::created(&one, &mut c.made_filters(t.st))?;
        let idx = c.push_shield(def)?;
        for p in parts {
            if let Filter::SameObject(o) = p {
                let recipient = resolve_obj(*o, t)?;
                t.lines
                    .push(format!("SHIELD {recipient}, #{SHIELD_ALL}, #{idx}"));
            }
        }
        return Ok(());
    }
    let def = crate::replace::created(x, &mut c.made_filters(t.st))?;
    let idx = c.push_shield(def)?;
    if x.sources == Filter::SameObject(ObjRef::EventSubject) {
        // CR 603.2, 608.2h: the object the trigger is about.
        return super::evmember::each(c, t, |_, t, m| {
            t.lines.push(format!("SHIELD {m}, #{SHIELD_ALL}, #{idx}"));
            Ok(())
        });
    }
    let recipient = match &x.sources {
        Filter::SameObject(o) => resolve_obj(*o, t)?,
        _ => format!("#{SHIELD_NO_RECIPIENT}"),
    };
    super::if_there(&recipient, t, |t| {
        t.lines
            .push(format!("SHIELD {recipient}, #{SHIELD_ALL}, #{idx}"));
        Ok(())
    })
}

/// The shield of "damage target instant or sorcery spell would deal", its source
/// the target itself; `None` for sources that are no target on the stack. A
/// target that may become a permanent is refused by name: the shield would have
/// to go on with that permanent (CR 400.7b).
fn of_target_spell(x: &CreatedShield, t: &Text<'_>) -> Result<Option<CreatedShield>, Refusal> {
    let Filter::AllOf(parts) = &x.sources else {
        return Ok(None);
    };
    let [
        one @ Filter::SameObject(ObjRef::Target(i)),
        Filter::Zone(Zone::Stack),
    ] = &parts[..]
    else {
        return Ok(None);
    };
    let target = t.targets.get(usize::from(*i)).map(|x| &x.filter);
    if !target.is_some_and(no_permanent) {
        return Err("engine:shield from a spell that may become a permanent".into());
    }
    Ok(Some(CreatedShield {
        sources: one.clone(),
        ..x.clone()
    }))
}

/// Whether every object `f` passes is an instant or a sorcery.
pub(super) fn no_permanent(f: &Filter) -> bool {
    match f {
        Filter::Type(CardType::Instant | CardType::Sorcery) => true,
        Filter::AnyOf(parts) => !parts.is_empty() && parts.iter().all(no_permanent),
        Filter::AllOf(parts) => parts.iter().any(no_permanent),
        _ => false,
    }
}

/// Compiles `Effect::PreventNext { to, amount }` (CR 615.1, 615.7): stages one
/// plain prevention shield row (`SHIELD recipient, #n, #128`) per recipient.
/// Served by `gx-view`'s `shield_def()`, so no created definition is written
/// and it works in spells, activated abilities and triggered abilities alike.
pub(super) fn prevent_next(
    to: &Recipient,
    amount: &Value,
    dest: Option<RedirectTo>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let n = next_amount(amount, dest.is_some(), c, t)?;
    let form = match dest {
        None => SHIELD_PLAIN,
        Some(RedirectTo::Source) => SHIELD_REDIRECT_THIS,
        Some(RedirectTo::Controller) => SHIELD_REDIRECT_YOU,
        Some(RedirectTo::Target(i)) => {
            let reg = t.copy(i);
            if usize::from(reg) >= usize::from(gx_prog::op::REGS) {
                return Err("engine:redirect target register".into());
            }
            SHIELD_REDIRECT_DEST | (u16::from(reg) << SHIELD_PROPS_SHIFT)
        }
        Some(RedirectTo::AttachedHost | RedirectTo::HostController) => {
            return Err("engine:redirect to the host".into());
        }
        Some(RedirectTo::SourceController | RedirectTo::Object(_)) => {
            return Err("engine:redirect shield form".into());
        }
    };
    to_each(to, c, t, |o| format!("SHIELD {o}, {n}, #{form}"))
}

/// One `SHIELD` op for each object and player `to` names as the effect is made (CR 611.2c).
pub(super) fn to_each(
    to: &Recipient,
    c: &mut Compiled,
    t: &mut Text<'_>,
    op: impl Fn(&str) -> String,
) -> Result<(), Refusal> {
    let alone = t.batched;
    match to {
        Recipient::Target(i) if alone => seats::target_arm(*i, t, op)?,
        Recipient::Target(i) => one_obj(ObjRef::Target(*i), alone, false, t, op)?,
        Recipient::Objects(ObjSet::One(ObjRef::EventSubject)) if t.trigger && !alone => {
            super::evmember::each(c, t, |_, t, m| {
                t.lines.push(op(m));
                Ok(())
            })?;
        }
        Recipient::Objects(s) => each_obj(s, alone, false, t, c, op)?,
        Recipient::Players(p) => each_seat(p, alone, t, op)?,
        Recipient::Live(_) | Recipient::AttackedBy(_) | Recipient::PlayerOrPlaneswalker(_) => {
            return Err("engine:prevent next recipient".into());
        }
    }
    Ok(())
}

/// The operand of a shield's damage total: a constant from 1, or a number read as
/// the effect resolves (CR 608.2h), for which a 0 makes no shield (CR 615.7).
pub(super) fn next_amount(
    amount: &Value,
    redirect: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let Value::Fixed(n) = *amount else {
        // Wrong compile (scenario mutant `PreventNextNumberAsOne`): the number
        // is not read (CR 615.7).
        if crate::toggle::on("prevent-next-number-as-one") {
            return Ok("#1".into());
        }
        return super::value::amount(amount, c, t);
    };
    if n <= 0 {
        return Err("engine:prevent next zero".into());
    }
    // A redirect of all the damage this turn names `u16::MAX` (CR 614.9).
    u16::try_from(n)
        .ok()
        .filter(|&v| v < SHIELD_ALL || redirect)
        .map(|n| format!("#{n}"))
        .ok_or_else(|| "engine:prevent next amount".into())
}

/// Compiles `Effect::PreventNextFromChosenSource { sources, to }` (CR 120.7,
/// 608.2d, 609.7a, 615.1, 615.6, 615.7, 615.8): the shield of [`from_chosen`]
/// that prevents, or gives the damage to `dest`.
pub(super) fn prevent_next_from_chosen_source(
    sources: &Filter,
    to: Option<&Recipient>,
    dest: Option<RedirectTo>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // The row keeps the chosen source, so a redirect goes to its controller only.
    let forms = match dest {
        None => (SHIELD_ONCE_SOURCE, SHIELD_ONCE_SOURCE_ANY),
        Some(RedirectTo::Controller) => (SHIELD_ONCE_SOURCE_YOU, SHIELD_ONCE_SOURCE_ANY_YOU),
        Some(_) => return Err("engine:redirect from a chosen source to this".into()),
    };
    from_chosen(sources, to, forms, c, t)
}

/// Compiles `Effect::NextTimeFrom` (CR 614.9, 615.5, 615.8): one `ONCE` row for the
/// source, chosen as the effect resolves or named.
pub(super) fn next_time(x: &NextTime, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let forms = match x.then {
        NextThen::Prevented => (SHIELD_ONCE_SOURCE, SHIELD_ONCE_SOURCE_ANY),
        // Wrong compile (scenario mutant `NextTimeForgetsRider`): only prevented.
        NextThen::GainLife if crate::toggle::on("next-time-forgets-rider") => {
            (SHIELD_ONCE_SOURCE, SHIELD_ONCE_SOURCE_ANY)
        }
        NextThen::GainLife => (SHIELD_ONCE_SOURCE_GAIN, SHIELD_ONCE_SOURCE_ANY_GAIN),
        NextThen::ExileTop => (SHIELD_ONCE_SOURCE_EXILE, SHIELD_ONCE_SOURCE_ANY_EXILE),
        NextThen::ToItsController => (SHIELD_ONCE_SOURCE_BACK, SHIELD_ONCE_SOURCE_ANY_BACK),
        NextThen::AllThisTurn => (SHIELD_ALL_SOURCE, SHIELD_ALL_SOURCE_ANY),
    };
    match &x.from {
        NextSource::Chosen(sources) => from_chosen(sources, x.to.as_ref(), forms, c, t),
        NextSource::Object(o @ (ObjRef::Target(_) | ObjRef::Source)) if !t.batched => {
            let from = resolve_obj(*o, t)?;
            from_source(&from, x.to.as_ref(), forms, t)
        }
        NextSource::Object(_) => Err("engine:next time from this source".into()),
    }
}

/// Stages the row of [`from_source`] for a chosen source ([`of_chosen`]: a single-pick `CHOOSE_OBJS` with
/// `SOURCE_WORD` across battlefield, stack, and command zone, into `s0`) with the properties it is asked for
/// again.
fn from_chosen(
    sources: &Filter,
    to: Option<&Recipient>,
    (fixed, any): (u16, u16),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let props = u16::from(source_props(sources)?) << SHIELD_PROPS_SHIFT;
    of_chosen(sources, c, t, |o, _, t| {
        from_source(&format!("r{o}"), to, (fixed | props, any | props), t)
    })
}

/// Poses the choice of one damage source among `sources` (CR 609.7a), then has `then` compile what is done
/// with the one in the register it is given.
pub(super) fn of_chosen(
    sources: &Filter,
    c: &mut Compiled,
    t: &mut Text<'_>,
    then: impl FnOnce(u8, &mut Compiled, &mut Text<'_>) -> Result<(), Refusal>,
) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:prevent next from chosen source in a mana ability".into());
    }
    if t.batched {
        return Err("engine:prevent next from chosen source in a batch".into());
    }
    if sacrifice::free_set(t, "prevent next from chosen source")? != 0 {
        return Err("engine:prevent next from chosen source beside a set register".into());
    }
    let f = filter_ref(c, sources, t)?;
    let k = t.reg()?;
    let mask = t.reg()?;
    let o = t.reg()?;
    emit_choose_objs_word(k, "ctx.controller", 1, 1, choose_objs::SOURCE, c, t);
    t.lines.push(format!("CHOOSE_OBJS r{mask}, {f}, r{k}"));
    let head = t.pc();
    t.lines.push(String::new());
    then(o, c, t)?;
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s0, #{end}");
    }
    Ok(())
}

/// Stages one `ONCE` plain shield row for the damage source in operand `from`: of form
/// `fixed` for a fixed recipient, `any` for any recipient.
fn from_source(
    from: &str,
    to: Option<&Recipient>,
    (fixed, any): (u16, u16),
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let op = |rec: &str| format!("SHIELD {rec}, {from}, #{fixed}");
    match to {
        None => {
            t.lines.push(format!("SHIELD #0, {from}, #{any}"));
            Ok(())
        }
        Some(Recipient::Target(i)) => one_obj(ObjRef::Target(*i), false, false, t, op),
        Some(Recipient::Objects(ObjSet::One(oref))) => one_obj(*oref, false, false, t, op),
        Some(Recipient::Players(PlayerSet::One(p))) => each_seat(&PlayerSet::One(*p), false, t, op),
        Some(_) => Err("engine:prevent next from chosen source recipient".into()),
    }
}

/// The properties of a chosen source the shield rechecks as it would deal
/// damage (CR 615.9, 609.7b), as `SHIELD`'s property bits: any one of them
/// passes, and none set means `sources` asks for nothing.
fn source_props(sources: &Filter) -> Result<u8, Refusal> {
    Ok(match sources {
        Filter::Any => 0,
        Filter::Colour(c) => 1 << crate::replace::colour_index(*c),
        Filter::Type(CardType::Artifact) => SHIELD_PROP_ARTIFACT,
        Filter::Type(CardType::Land) => SHIELD_PROP_LAND,
        Filter::ChosenColour => SHIELD_PROP_CHOSEN,
        Filter::AnyOf(parts) => parts
            .iter()
            .try_fold(0, |bits, p| source_props(p).map(|b| bits | b))?,
        _ => return Err("engine:prevent next from chosen source filter".into()),
    })
}

/// Compiles `Effect::RedirectNext` (CR 614.9, 615.7): its shield, whose rows
/// deal the damage they cover to `dest` instead.
pub(super) fn redirect_next(
    shield: &Effect,
    dest: RedirectTo,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    match shield {
        Effect::PreventNext { to, amount } => prevent_next(to, amount, Some(dest), c, t),
        Effect::PreventNextFromChosenSource { sources, to } => {
            prevent_next_from_chosen_source(sources, to.as_ref(), Some(dest), c, t)
        }
        _ => Err("engine:redirect shield".into()),
    }
}
