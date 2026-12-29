//! `gx-compile::routine::made`: a replacement or prevention effect a resolving spell or
//! ability makes ([`Effect::MakeReplacement`](gx_ir::effect::Effect::MakeReplacement);
//! CR 611.2, 614.1, 615.1), as one body shield row of the routine.
//!
//! The row keeps one object or player: the recipient the effect names, else the damage
//! source it names; the definition calls it [`filter::SELF`]. Everything the effect
//! describes is a filter row (side table `SHIELD_ROW`), read as the damage would be
//! dealt (CR 611.2c) with the row's own controller as "you" (CR 109.5). With nobody
//! named the row keeps no one, so that no departure ends it (CR 800.4a).

use super::m1p::dmgrepl_any;
use super::shield::{SHIELD_ALL, next_amount, to_each};
use super::{Compiled, Text};
use crate::filter::Refusal;
use crate::replace::{ProgFilters, ReplDef, filter, flags, routine};
use gx_ir::ability::{Ability, DamageClass, Repl};
use gx_ir::continuous::Duration;
use gx_ir::effect::{Recipient, SeatAbility};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::shield::{
    BodyAct, BodyOn, BodyStep, MadeChange, MadeEvent, MadePrinted, MadeReplacement, MadeTo,
    RedirectTo, RiderThen,
};
use gx_ir::statics::{Scope, StaticAbility};
use gx_prog::enter::DESIGNATE_LEAVES_EXILED;
use gx_prog::op::{SHIELD_BODY_COUNTED, SHIELD_BODY_ONCE, SHIELD_NO_RECIPIENT};
use gx_prog::repl::permanent;

/// Compiles `x`: its definition and the `SHIELD` op that stages the row.
pub(super) fn line(x: &MadeReplacement, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Some(of) = &x.chosen else {
        return row(x, c, t);
    };
    // The row keeps no property of the source to ask for again (CR 609.7b, 615.9).
    if *of != Filter::Any {
        return Err("engine:replacement chosen source".into());
    }
    super::shield::of_chosen(of, c, t, |o, c, t| {
        t.picked.push(o);
        let made = row(x, c, t);
        t.picked.pop();
        made
    })
}

/// [`line`] once the source it may choose is chosen.
fn row(x: &MadeReplacement, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let MadeEvent::Damage { kind, sources, to } = &x.event;
    let from = named_source(sources, t)?;
    let to_one = match to {
        MadeTo::Named(to) if object(to) != Some(ObjRef::Source) => Some(to),
        _ => None,
    };
    // The one the row keeps: where the damage goes, whom it was for, else what deals it. The
    // maker is a filter row and needs no place: the shield row keeps it as its source.
    let dest = match x.change {
        MadeChange::Redirect(RedirectTo::Target(i)) => Some(Recipient::Target(i)),
        MadeChange::Redirect(RedirectTo::Object(o)) => Some(Recipient::Objects(ObjSet::One(o))),
        _ => None,
    };
    let kept = dest.as_ref().or(to_one).or(from.as_ref());
    let is_kept = |r: &Recipient| kept.is_some_and(|k| same(k, r));
    let two = || Refusal::from("engine:replacement names two objects");
    let mut pf = c.made_filters(t.st);
    let source = match &from {
        // It may stand for an object that is gone (CR 609.7a).
        Some(o) if is_kept(o) && x.chosen.is_some() => filter::SHIELD_SOURCE,
        Some(o) if is_kept(o) => filter::SELF,
        Some(_) => return Err(two()),
        None => pf.made_source(sources, *kind == DamageClass::Combat)?,
    };
    let this = Filter::SameObject(ObjRef::Source);
    let affected = match to {
        MadeTo::Named(to) if is_kept(to) => filter::SELF,
        MadeTo::Named(to) if object(to) == Some(ObjRef::Source) && kept.is_some() => {
            pf.made_affected(&this)?
        }
        MadeTo::Named(_) if kept.is_some() => return Err(two()),
        MadeTo::Named(_) => filter::SELF,
        MadeTo::Described { objects, players } => {
            described(objects.as_ref(), players.as_ref(), &mut pf)?
        }
    };
    let keeps = match (kept, to) {
        (Some(k), _) => Some(k.clone()),
        (None, MadeTo::Named(to)) => Some(to.clone()),
        (None, MadeTo::Described { .. }) => None,
    };
    let idx = c.push_shield(ReplDef {
        affected,
        source,
        ..rewrite(x, *kind)?
    })?;
    let left = match &x.amount {
        Some(n) => next_amount(n, false, c, t)?,
        None => format!("#{SHIELD_ALL}"),
    };
    let mut form = u16::from(idx) | ends(&x.until)?;
    if x.once {
        form |= SHIELD_BODY_ONCE;
    }
    if x.amount.is_some() {
        form |= SHIELD_BODY_COUNTED;
    }
    if x.chosen.is_some() {
        form = gx_prog::op::with_body_chosen(form).ok_or("engine:replacement chosen source")?;
    }
    let op = |o: &str| format!("SHIELD {o}, {left}, #{form}");
    match keeps {
        Some(to) => to_each(&to, c, t, op),
        None => {
            t.lines.push(op(&format!("#{SHIELD_NO_RECIPIENT}")));
            Ok(())
        }
    }
}

/// Refuses an effect with one use for `all` the damage of one time. One prevention beside it may be used up by a
/// part of that damage, and then the player who orders the two orders them for all of it (CR 615.7, 616.1): the
/// batch keeps no such order.
fn of_one_time(all: bool) -> Result<(), Refusal> {
    match all {
        true => Err("engine:next damage of one time replaced".into()),
        false => Ok(()),
    }
}

/// Whether `r` has only what its controller does in place of damage: once that player has left nothing of it can
/// happen, and then the damage would have to be dealt (CR 614.6, 800.4b), which the row does not say.
fn idle_without_maker(r: &Repl) -> bool {
    let of_maker = |s: &BodyStep| match s.act {
        BodyAct::Mill(on) | BodyAct::ExileTop(on) => on == BodyOn::You,
        BodyAct::Put(..)
        | BodyAct::Remove(..)
        | BodyAct::Tokens(_)
        | BodyAct::Draw
        | BodyAct::GainLife
        | BodyAct::Run(_) => true,
        _ => false,
    };
    matches!(r, Repl::DamageBody(b) if !b.prevents && b.steps.iter().all(of_maker))
}

/// Compiles `x`: the rows a permanent with its words has, each a shield row until it ends. The code
/// `YOU` in them is the player the shield row keeps, the one the effect names; a filter row reads the row's own controller, and
/// everything else is looked at by a row that keeps no one, so that no departure ends it.
pub(super) fn printed(x: &MadePrinted, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    of_one_time(x.once && x.whole)?;
    if idle_without_maker(&x.repl) {
        return Err("engine:made replacement only its maker does".into());
    }
    let mut rows = Vec::new();
    let mut pf = c.made_filters(t.st);
    pf.keeps_one = x.it.is_some();
    // CR 614.11: the ability's effect table names the routine; `layout::granted` puts its number in the row.
    if crate::replace::drawn::run(&x.repl).is_some() {
        let part = crate::effects::next_part(t)? / crate::effects::SLOT;
        pf.run = Some(u8::try_from(part).map_err(|_| "engine:effect count")?);
        t.copies_given += 1;
    }
    crate::replace::row(&x.repl, &mut rows, &mut pf)?;
    let mut form = ends(&x.until)?;
    if x.once {
        form |= SHIELD_BODY_ONCE;
    }
    if x.once && rows.len() != 1 {
        return Err("engine:made replacement of several rows once".into());
    }
    for mut def in rows {
        // CR 611.2c: the one object the effect names is what the row keeps, and its own to the definition.
        if let Some(o) = x.it {
            let own = |c| c == filter::SELF;
            if own(def.affected) == own(def.source) || x.on.is_some() {
                return Err("engine:made replacement recipients".into());
            }
            let form = form | u16::from(c.push_shield(def)?);
            let op = |o: &str| format!("SHIELD {o}, #{SHIELD_ALL}, #{form}");
            to_each(&Recipient::Objects(ObjSet::One(o)), c, t, op)?;
            continue;
        }
        let seat = match (def.affected, &x.on) {
            (filter::YOU, None) => true,
            (filter::OPPONENT, Some(_)) => {
                def.affected = filter::YOU;
                true
            }
            (filter::ANY, None) => false,
            (code, None) if code >= filter::PROGRAM => false,
            _ => return Err("engine:made replacement recipients".into()),
        };
        if def.source != filter::ANY {
            return Err("engine:made replacement source".into());
        }
        let form = form | u16::from(c.push_shield(def)?);
        let op = |o: &str| format!("SHIELD {o}, #{SHIELD_ALL}, #{form}");
        if seat {
            // Wrong compile (scenario mutant `MadeForItsMaker`): the target is not looked at.
            let on = x.on.filter(|_| !crate::toggle::on("made-for-its-maker"));
            let you = PlayerSet::One(on.unwrap_or(PlayerRef::You));
            to_each(&Recipient::Players(you), c, t, op)?;
        } else {
            t.lines.push(op(&format!("#{SHIELD_NO_RECIPIENT}")));
        }
    }
    Ok(())
}

/// A permanent that is exiled instead of leaving in any other way: the mark an unearthed one
/// has, which says that and no more and ends as the permanent leaves (CR 614.1a, 702.84a).
pub(super) fn exile_if_leaves(
    s: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let alone = t.batched;
    super::each_obj(s, alone, false, t, c, |o| {
        format!("DESIGNATE {o}, #{DESIGNATE_LEAVES_EXILED}, #0")
    })
}

/// The one code of the objects and players an effect describes: one row, as one
/// amount may be shared by all of them (CR 615.7).
fn described(
    objects: Option<&Filter>,
    players: Option<&PlayerSet>,
    pf: &mut ProgFilters<'_>,
) -> Result<u16, Refusal> {
    // CR 607.2d: a made effect's row names its recipient, not the permanent that chose.
    if players == Some(&PlayerSet::One(PlayerRef::Chosen)) {
        return Err(crate::filter::CHOSEN_SITE.into());
    }
    let codes = dmgrepl_any::recipients(objects, players, |f| pf.made_affected(f))?;
    match codes[..] {
        [one] => Ok(one),
        _ => Err("engine:replacement recipients".into()),
    }
}

/// The one damage source the effect names, `None` for its maker and for sources a filter
/// row describes (CR 609.7).
fn named_source(sources: &Filter, t: &Text<'_>) -> Result<Option<Recipient>, Refusal> {
    let one = |o| Ok(Some(Recipient::Objects(ObjSet::One(o))));
    match sources {
        Filter::SameObject(
            o @ (ObjRef::Target(_) | ObjRef::EventSubject | ObjRef::Picked(u8::MAX)),
        ) => one(*o),
        Filter::SameObject(ObjRef::Source) => Ok(None),
        // The row keeps no property of a chosen source to check again (CR 609.7b, 615.9).
        Filter::SameObject(_) => Err("engine:replacement chosen source".into()),
        Filter::AllOf(parts) => match &parts[..] {
            [
                Filter::SameObject(o @ ObjRef::Target(i)),
                Filter::Zone(Zone::Stack),
            ] => {
                let target = t.targets.get(usize::from(*i)).map(|x| &x.filter);
                if !target.is_some_and(super::shield::no_permanent) {
                    return Err("engine:shield from a spell that may become a permanent".into());
                }
                one(*o)
            }
            _ => Ok(None),
        },
        _ => Ok(None),
    }
}

/// The one object `r` names.
fn object(r: &Recipient) -> Option<ObjRef> {
    match r {
        Recipient::Target(i) => Some(ObjRef::Target(*i)),
        Recipient::Objects(ObjSet::One(o)) => Some(*o),
        _ => None,
    }
}

/// Whether `a` and `b` name one thing.
fn same(a: &Recipient, b: &Recipient) -> bool {
    a == b || object(a).is_some_and(|o| object(b) == Some(o))
}

/// The definition for the change `x` makes to damage of class `dk`, its codes still 0.
fn rewrite(x: &MadeReplacement, dk: DamageClass) -> Result<ReplDef, Refusal> {
    of_one_time(x.once && x.whole)?;
    let then = match x.change {
        MadeChange::Prevent(then) => then,
        MadeChange::Edit(how) => {
            let def = dmgrepl_any::edit(dk, how)?;
            // A use that prevents part of the damage or counts it is a shield's own.
            if x.amount.is_some() || (x.once && def.flags & flags::PREVENTION != 0) {
                return Err("engine:replacement rewrite of some of the damage".into());
            }
            return Ok(def);
        }
        MadeChange::Redirect(to) => {
            let sub = match to {
                RedirectTo::Source => permanent::DAMAGE_TO_SOURCE,
                RedirectTo::Controller => permanent::DAMAGE_TO_CONTROLLER,
                RedirectTo::SourceController => permanent::DAMAGE_TO_DEALER,
                RedirectTo::Target(_) | RedirectTo::Object(_) => permanent::DAMAGE_TO_KEPT,
                RedirectTo::AttachedHost | RedirectTo::HostController => {
                    return Err("engine:redirect to the host".into());
                }
            };
            return Ok(dmgrepl_any::template(dk, 0, permanent::damage_to(sub)));
        }
    };
    let routine = match then {
        None => routine::code(routine::SHIELD, 0),
        Some(RiderThen::GainLife) => routine::code(routine::SHIELD_GAIN, 0),
        // The counters are put by the static rewrite, which spends no shield.
        Some(put @ (RiderThen::PutCounters | RiderThen::PutThatMany))
            if x.amount.is_none() && !x.once =>
        {
            let there = put == RiderThen::PutThatMany;
            let arg = [routine::ALL_PUT_COUNTERS, routine::ALL_PUT_THAT_MANY];
            routine::code(routine::PREVENT, arg[usize::from(there)])
        }
        Some(RiderThen::PutCounters | RiderThen::PutThatMany) => {
            return Err("engine:replacement rewrite counters for some of the damage".into());
        }
    };
    Ok(dmgrepl_any::template(dk, flags::PREVENTION, routine))
}

/// Compiles an ability that an effect gives a player: the events it bans as rows of their own, and the
/// rest as the part of the effect record (`crate::effects::seat::split`).
pub(super) fn seat_ability(
    x: &SeatAbility,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let (events, rest) = crate::effects::seat::split(x);
    if let Some(x) = events {
        event_ban(&x, c, t)?;
    }
    rest.map_or(Ok(()), |x| crate::effects::seat::line(&x, c, t))
}

/// Compiles a [`SeatAbility`] that says an event can't happen to some players (CR 101.2, 119.7): the rows a
/// permanent with its words has ([`crate::replace::cant::seat_event`]), for each of the players as the
/// effect is made. The opponents of a player are the same all game, and a row for each of them does not
/// end as its maker leaves (CR 800.4a).
fn event_ban(x: &SeatAbility, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Ability::Static(s) = &x.ability else {
        return Err("engine:seat ability".into());
    };
    let players = match (&s.scope, x.seat) {
        (Scope::Players(PlayerSet::One(PlayerRef::You)), seat) => PlayerSet::One(seat),
        (Scope::Players(who), PlayerRef::You) => *who,
        _ => return Err("engine:seat ability".into()),
    };
    // Wrong compile (scenario mutant `MadeBanForItsMaker`): the players are not read.
    let players = if crate::toggle::on("made-ban-for-its-maker") {
        PlayerSet::One(PlayerRef::You)
    } else {
        players
    };
    let mut rows = Vec::new();
    let own = StaticAbility {
        scope: Scope::Players(PlayerSet::One(PlayerRef::You)),
        ..s.clone()
    };
    crate::replace::cant::seat_event(&own, &mut rows)?;
    // Wrong compile (scenario mutant `MadeBanEndsWithTheTurn`): each ends at the cleanup.
    let ends = if crate::toggle::on("made-ban-ends-with-the-turn") {
        ends(&Duration::EndOfTurn)?
    } else if x.until == Duration::Indefinite {
        // CR 611.2a: for the rest of the game.
        gx_prog::op::with_body_ends(0, 2).ok_or("engine:replacement duration")?
    } else {
        ends(&x.until)?
    };
    for def in rows {
        // The row of a counter is for permanents too (`filter::PLAYER_YOU`).
        if def.affected != filter::YOU {
            return Err("engine:seat ability".into());
        }
        let form = ends | u16::from(c.push_shield(def)?);
        to_each(&Recipient::Players(players), c, t, |o| {
            format!("SHIELD {o}, #{SHIELD_ALL}, #{form}")
        })?;
    }
    Ok(())
}

/// The duration in the `SHIELD` form.
fn ends(until: &Duration) -> Result<u16, Refusal> {
    let code = match until {
        Duration::EndOfTurn => 0,
        Duration::UntilYourNextTurn => 1,
        // Wrong compile (scenario mutant `CombatEffectLastsTheTurn`): "this combat" is this turn.
        Duration::EndOfCombat if crate::toggle::on("next-time-outlasts-the-combat") => 0,
        Duration::EndOfCombat => 3,
        _ => return Err("engine:replacement duration".into()),
    };
    gx_prog::op::with_body_ends(0, code).ok_or_else(|| "engine:replacement duration".into())
}
