//! `gx-compile::routine::delayed_trigger`: a delayed triggered ability made as
//! the routine resolves (CR 603.7a, 603.7b, 603.7c).
//!
//! The trigger's event and body compile as one of the card's trigger rows that
//! is not printed (`layout::granted`), and the routine's effect table names it
//! by a `GrantTrigger` part ([`crate::effects::table_with`]), numbered with the
//! routine's `ADD_EFFECT` parts. The routine writes:
//!
//! | Trigger | Ops |
//! |---|---|
//! | its event names target `i` ("when that creature dies") | `LINK rSrc, #LINK`, then `DELAY #part, #PROGRAM, #key` with `NAMED` |
//! | its body holds `Created(_)` or `Moved(k)` | `DELAY #part, #PROGRAM, #(key \| held(reg))` over the existing set register |
//! | its body holds `One(Target(i))` | `SET_OP sR, sR, #0`; `SET_ADD sR, rSrc, #0`; `DELAY #part, #PROGRAM, #(key \| held(R))` |
//! | its body holds a `Union` of targets, the source and the event's object | the same, one `SET_ADD` each |
//! | its body holds `One(TargetBecame(i))` of an exile of target `i` in this body | `DELAY` over the set register the exile's `COLLECT_NEXT` filled, or that of its return in this body (CR 713.8c) |
//! | its body holds `One(TargetBecame(i))`, `One(Returned(k))` or `One(EventDestination)` | the same, over the register the move left (`FOLLOW` for the event's new object) |
//! | its body holds `One(Paid(k))` | the same, over `ctx.event_a`, where the cost's `RECORD_PAID` leg wrote what the payment made (`layout::paid`; CR 400.7j) |
//! | it keeps a player (`d.player`) | the player into a register `rP` (`ADD #0`), then `DELAY #part, #PROGRAM, #(key \| player(rP))` |
//! | it keeps a number (`d.number`) | the number into a register `rN` (`ADD #0`), then `DELAY #part, #PROGRAM, #(key \| number(rN))` |
//! | it waits for one turn (`d.waits`) | `DELAY #part, #PROGRAM, #(key \| TURN)`, its row on the condition `ITS_TURN`; the `ADD_TURN` before it gets `#1` for the extra turn (CR 603.7a) |
//! | it ends with the combat (`d.until`) | `THIS_COMBAT` beside `PROGRAM`, and no `THIS_TURN` |
//! | it follows what the damage is dealt to | `DEALT_TO` beside `PROGRAM` |
//! | any other | `DELAY #part, #PROGRAM, #key` |
//!
//! The key (`gx_prog::delayed`) sets `UNTIL_TURN` for `d.next` without `d.once` and, beside `THIS_TURN`, for the end of
//! your next turn (`d.until`; CR 611.2a), `THIS_TURN` when `!d.next`, `NAMED` when
//! `d.subject.is_some()`, `HELD` when `d.hold.is_some()`, `PLAYER` (with the seat's
//! register) when `d.player.is_some()`, and `KEEP` when the body copies the event object it holds (CR 608.2h), and `ONCE` when `d.once`. The record
//! stores the seat; the trigger's pending row names it as its event player, which
//! `PlayerRef::Held` reads as `ctx.event_a` (CR 603.7c). An illegal target writes no link (or an empty held set), so the
//! delayed trigger cannot affect it (CR 608.2b).

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::ability::{DelayedTrigger, Followed, TriggerEvent, Waits};
use gx_ir::continuous::Duration;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};
use gx_prog::delayed;

/// Whether `ev` is a regular event a delayed record can watch (CR 603.7):
/// state triggers, Saga chapters, Class levels, mana triggers, per-turn
/// wrappers and unbuilt layout triggers are refused.
fn supported_event(ev: &TriggerEvent) -> bool {
    match ev {
        TriggerEvent::Batch(inner) => supported_event(inner),
        TriggerEvent::State(_)
        | TriggerEvent::Chapter(_)
        | TriggerEvent::ClassLevel { .. }
        | TriggerEvent::TappedForMana { .. }
        | TriggerEvent::OnceEachTurn(_)
        | TriggerEvent::OnceEver(_)
        | TriggerEvent::NthEachTurn(..)
        | TriggerEvent::FromNthEachTurn(..)
        | TriggerEvent::NthOfTurn(..)
        | TriggerEvent::UnlocksThisDoor
        | TriggerEvent::FullyUnlocks(_)
        | TriggerEvent::Mutates(_) => false,
        _ => true,
    }
}

/// Compiles the creation of delayed trigger `d` into `t`.
/// The set holding the creating trigger's event object (one member of its group).
fn event_subject_held(c: &mut Compiled, t: &mut Text<'_>) -> Result<u8, Refusal> {
    let reg = super::sacrifice::free_set(t, "delay")?;
    t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
    // Wrong engine (scenario mutant): the trigger holds its own source, not the event's object.
    if crate::toggle::on("held-event-subject-is-source") {
        t.lines.push(format!("SET_ADD s{reg}, ctx.self, #0"));
        return Ok(reg);
    }
    super::evmember::each(c, t, |_, t, m| {
        t.lines.push(format!("SET_ADD s{reg}, {m}, #0"));
        Ok(())
    })?;
    Ok(reg)
}

/// Set register for a delayed trigger's moved set (CR 603.7c, 400.7).
fn held_moved(r: super::results::Read<'_>, t: &mut Text<'_>) -> Result<u8, Refusal> {
    if let Some(card) = r.card(t) {
        if t.batched {
            return Err("engine:held set".into());
        }
        let reg = super::sacrifice::free_set(t, "delay")?;
        t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
        if !crate::toggle::on("held-search-put-empty") {
            t.lines.push(format!("SET_ADD s{reg}, r{card}, #0"));
        }
        return Ok(reg);
    }
    if crate::toggle::on("held-moved-empty") {
        let reg = r.set(t)?;
        t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
        return Ok(reg);
    }
    r.set(t)
}

/// The targets `i` whose `One(TargetBecame(i))` a delayed trigger of `list` holds, as a bit mask.
pub(super) fn held_targets(list: &[Effect]) -> u8 {
    crate::walk::all(list).iter().fold(0, |m, e| match e {
        Effect::DelayedTrigger(d) => match d.hold {
            Some(ObjSet::One(ObjRef::TargetBecame(i))) => {
                m | 1u8.checked_shl(u32::from(i)).unwrap_or(0)
            }
            _ => m,
        },
        _ => m,
    })
}

/// Fills set register `reg` with `cards`.
fn hold(reg: u8, cards: &[String], t: &mut Text<'_>) {
    t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
    let add = |card| format!("SET_ADD s{reg}, {card}, #0");
    t.lines.extend(cards.iter().map(add));
}

/// Holds `TargetBecame`, `EventDestination`, `Returned` or the source's host in a delayed-trigger set register.
fn hold_followed(o: ObjRef, c: &mut Compiled, t: &mut Text<'_>) -> Result<u8, Refusal> {
    if t.batched {
        return Err("engine:held set".into());
    }
    if let ObjRef::TargetBecame(i) = o {
        c.targets = c.targets.max(i + 1);
        if let Some(set) = t.this_way.became(i) {
            return Ok(set);
        }
    }
    if let ObjRef::Returned(k) = o
        && let Some(set) = t.returned_set(k)
    {
        return Ok(set);
    }
    let reg = super::sacrifice::free_set(t, "delay")?;
    // Wrong compile (scenario mutant, CR 603.7c): the trigger does not know the source's host.
    if o == ObjRef::AttachedToSourceLki && crate::toggle::on("held-host-empty") {
        hold(reg, &[], t);
        return Ok(reg);
    }
    if let Some(cards) = super::follow::both_cards(&ObjSet::One(o), t)? {
        hold(reg, &[], t);
        hold_all(reg, &cards, t);
        return Ok(reg);
    }
    let src =
        if matches!(o, ObjRef::Returned(_)) && crate::toggle::on("held-returned-is-the-source") {
            "ctx.self".to_owned()
        } else {
            super::guards::resolve_obj(o, t)?
        };
    hold(reg, &[src], t);
    Ok(reg)
}

/// Puts all the cards of a permanent of several into set register `reg` (CR 713.8c, 731.3c).
fn hold_all(reg: u8, cards: &[String; 2], t: &mut Text<'_>) {
    super::follow::each_card(cards, t, |card, lines| {
        lines.push(format!("SET_ADD s{reg}, {card}, #0"));
    });
}

/// Holds in `reg` the card(s) the source became, but one that is not there. An activated
/// ability finds what its cost moved in the public zone it went to, which a replacement may have made
/// exile in place of the graveyard (CR 400.7j, 614.6).
fn hold_source_cards(reg: u8, t: &mut Text<'_>) -> Result<(), Refusal> {
    let named = t.became;
    // Wrong compile (scenario mutant, CR 400.7j): only the zone the cost names is looked in.
    let elsewhere = !t.trigger
        && named == Zone::Graveyard
        && !crate::toggle::on("held-cost-card-in-the-graveyard-only");
    hold(reg, &[], t);
    for zone in [Some(named), elsewhere.then_some(Zone::Exile)]
        .into_iter()
        .flatten()
    {
        t.became = zone;
        match super::follow::both_cards(&ObjSet::One(ObjRef::SourceBecame), t)? {
            Some(all) => hold_all(reg, &all, t),
            None => {
                let card = super::follow::source_destination(t)?;
                t.lines.push(format!("SET_ADD s{reg}, {card}, #0"));
            }
        }
    }
    t.became = named;
    Ok(())
}

/// The register of the set a delayed trigger holds (CR 603.7c), if it holds one.
fn held_set(d: &DelayedTrigger, c: &mut Compiled, t: &mut Text<'_>) -> Result<Option<u8>, Refusal> {
    if let Some(r) = d.hold.as_ref().and_then(super::results::plain) {
        return Ok(Some(held_moved(r, t)?));
    }
    Ok(match &d.hold {
        None => None,
        // Wrong engine (scenario mutant): the trigger holds no token.
        Some(ObjSet::Created(_)) if crate::toggle::on("held-created-empty") => {
            let reg = super::sacrifice::free_set(t, "delay")?;
            t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
            Some(reg)
        }
        Some(ObjSet::Created(_)) => {
            super::created::ready(t)?;
            Some(0)
        }
        Some(ObjSet::One(ObjRef::Target(i))) => {
            if t.batched {
                return Err("engine:held set".into());
            }
            c.targets = c.targets.max(*i + 1);
            let reg = super::sacrifice::free_set(t, "delay")?;
            let src = t.copy(*i);
            hold(reg, &[format!("r{src}")], t);
            Some(reg)
        }
        // CR 603.7c, 611.2c: the group an earlier effect of the body acted on.
        Some(ObjSet::Affected(k)) => {
            let reg = super::affected::reg(*k, c, t)?;
            // Wrong compile (scenario mutant, CR 603.7c): the trigger holds none of them.
            if crate::toggle::on("held-group-empty") {
                t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
            }
            Some(reg)
        }
        // CR 603.7c, 400.7, 713.8c: the object(s) a move made.
        Some(ObjSet::One(
            o @ (ObjRef::TargetBecame(_)
            | ObjRef::EventDestination
            | ObjRef::EventOther
            | ObjRef::Returned(_)
            | ObjRef::AttachedToSourceLki),
        )) => Some(hold_followed(*o, c, t)?),
        // CR 400.7, 603.7c, 713.8c: the card(s) the source became, kept as they are now.
        Some(ObjSet::One(ObjRef::SourceBecame)) if !t.batched => {
            let reg = super::sacrifice::free_set(t, "delay")?;
            // Wrong engine (scenario mutant): the trigger holds no card.
            if crate::toggle::on("held-source-card-empty") {
                t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
                return Ok(Some(reg));
            }
            hold_source_cards(reg, t)?;
            Some(reg)
        }
        // CR 400.7j, 603.7c: what the payment made of the object it moved; an
        // activated ability has no event subject, so the word is free.
        Some(ObjSet::One(ObjRef::Paid(_))) if !t.batched && !t.trigger => {
            let reg = super::sacrifice::free_set(t, "delay")?;
            t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
            t.lines.push(format!("SET_ADD s{reg}, ctx.event_a, #0"));
            Some(reg)
        }
        // CR 603.7c, 608.2h: the creating trigger's event object, read as it is
        // now (the one member of the event group).
        Some(ObjSet::One(ObjRef::EventSubject)) if t.trigger && !t.batched => {
            Some(event_subject_held(c, t)?)
        }
        Some(ObjSet::Union(xs)) if !t.batched => Some(union_held(xs, c, t)?),
        Some(_) => return Err("engine:held set".into()),
    })
}

/// The set of several single objects a delayed trigger holds (CR 603.7c): the
/// source, targets and the event's object, each as it is now. A target not
/// chosen or gone adds nothing (CR 608.2b).
fn union_held(xs: &[ObjSet], c: &mut Compiled, t: &mut Text<'_>) -> Result<u8, Refusal> {
    let reg = super::sacrifice::free_set(t, "delay")?;
    t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
    // Wrong engine (scenario mutant): the trigger holds the first object only.
    let n = if crate::toggle::on("held-union-first-only") {
        1
    } else {
        xs.len()
    };
    for x in xs.iter().take(n) {
        match x {
            ObjSet::One(ObjRef::Source) => {
                t.lines.push(format!("SET_ADD s{reg}, ctx.self, #0"));
            }
            ObjSet::One(ObjRef::Target(i)) => {
                c.targets = c.targets.max(*i + 1);
                let src = t.copy(*i);
                t.lines.push(format!("SET_ADD s{reg}, r{src}, #0"));
            }
            ObjSet::One(ObjRef::EventSubject) if t.trigger => {
                super::evmember::each(c, t, |_, t, m| {
                    t.lines.push(format!("SET_ADD s{reg}, {m}, #0"));
                    Ok(())
                })?;
            }
            _ => return Err("engine:held set".into()),
        }
    }
    Ok(reg)
}

/// Whether the body `list` makes a token copy of the object its trigger holds, which it reads as its
/// event's object.
fn copies_event_object(list: &[Effect]) -> bool {
    list.iter().any(|e| match e {
        Effect::CreateTokenCopies(x) => x.of == ObjRef::EventSubject,
        Effect::TokensEnter(x) => copies_event_object(std::slice::from_ref(&x.make)),
        Effect::CreateTokenCopiesEach(_) => true,
        Effect::May(v) => copies_event_object(v),
        Effect::If {
            then, otherwise, ..
        } => copies_event_object(then) || copies_event_object(otherwise),
        _ => false,
    })
}

/// Whether delayed trigger `d` keeps the card name chosen before it as its number (CR 603.7c, 201.4):
/// one on damage by a source of that name, whose body does not read the amount the number replaces.
pub(crate) fn keeps_name(d: &DelayedTrigger) -> bool {
    let named = |f: &Filter| match f {
        Filter::ChosenName => true,
        Filter::AllOf(v) => v.contains(&Filter::ChosenName),
        _ => false,
    };
    let kept = d.hold.is_some() || d.subject.is_some() || d.player.is_some() || d.number.is_some();
    matches!(&d.event, TriggerEvent::Damage(x) if named(&x.sources))
        && !kept
        && !d.first
        && !super::targets::reads_event_amount(&d.body)
}

/// The register of the number trigger `d` keeps, read as the routine runs (CR 608.2h). Only a
/// trigger on a step keeps one: another event has an amount of its own.
fn kept_number(
    n: &gx_ir::value::Value,
    d: &DelayedTrigger,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<u8, Refusal> {
    let step = matches!(d.event, TriggerEvent::Step { .. });
    if !step || d.subject.is_some() || d.player.is_some() || t.batched {
        return Err("engine:held number".into());
    }
    let n = super::value::amount(n, c, t)?;
    let r = t.reg()?;
    t.lines.push(format!("ADD r{r}, {n}, #0"));
    // The key has room for the first eight registers.
    if r < 8 {
        Ok(r)
    } else {
        Err("engine:held number".into())
    }
}

/// The key bit of how long a repeated trigger lasts. `next` without `once` is "until your next turn":
/// it repeats until the controller's next turn begins (CR 611.2a, 603.7), so it cannot follow an object
/// or keep a player (their key bits are the link id's). A `first` one lasts for the rest of the game
/// and keeps nothing but its card (CR 702.192a).
fn lasts(d: &DelayedTrigger, batched: bool) -> Result<u16, Refusal> {
    if !d.first {
        return Ok(
            if d.next && !d.once || d.until == Some(Duration::EndOfYourNextTurn) {
                delayed::UNTIL_TURN
            } else {
                0
            },
        );
    }
    let kept = d.hold.is_some() || d.subject.is_some() || d.player.is_some() || d.number.is_some();
    if !d.next || d.once || kept || batched {
        return Err("engine:delayed trigger first time".into());
    }
    Ok(delayed::FIRST)
}

/// The one turn that `d` waits for (CR 603.7a).
pub(crate) fn waits(d: &DelayedTrigger) -> Option<Waits> {
    // Wrong compile (scenario mutant, CR 603.7b): it waits for no turn, and fires in every one.
    d.waits
        .filter(|&w| w != Waits::Haunt && !crate::toggle::on("delayed-fires-every-time"))
}

/// The key bit of a trigger that waits for one turn ([`waits`]; CR 603.7a). The record keeps that turn
/// where it would keep a number, and the key names it with a bit of an object's link.
/// The extra turn is the one that the line before this one adds: it gets a tag there.
fn its_turn(d: &DelayedTrigger, t: &mut Text<'_>) -> Result<u16, Refusal> {
    let Some(w) = waits(d) else {
        return Ok(0);
    };
    let kept = d.subject.is_some() || d.number.is_some() || keeps_name(d);
    if kept || d.first || !d.next || !d.once {
        return Err("engine:delayed trigger turn and number".into());
    }
    if w == Waits::ExtraTurn {
        let turn = t.lines.last_mut().filter(|l| l.starts_with("ADD_TURN "));
        turn.ok_or("engine:delayed trigger extra turn")?
            .push_str(", #1");
    }
    Ok(delayed::TURN)
}

/// The filter operand of `d`: the program's row, with when the trigger ends (CR 603.7b) and whether what
/// it follows is dealt the damage (CR 120.3).
fn filter(d: &DelayedTrigger) -> Result<u16, Refusal> {
    use gx_ir::dmgtrig::Recipients;
    use gx_ir::filter::{PlayerRef, PlayerSet};
    let combat = d.until == Some(Duration::EndOfCombat);
    let known = combat || d.until == Some(Duration::EndOfYourNextTurn);
    if d.until.is_some() && (!known || d.next || d.first || d.waits.is_some()) {
        return Err("engine:delayed trigger duration".into());
    }
    let ends = if combat { delayed::THIS_COMBAT } else { 0 };
    let held = Recipients::Players(PlayerSet::One(PlayerRef::Held));
    let to = matches!(d.subject, Some(Followed::Damaged(_)))
        || matches!(&d.event, TriggerEvent::Damage(x) if x.recipients == held);
    let haunt = if d.waits == Some(Waits::Haunt) {
        delayed::SOURCE_HELD
    } else {
        0
    };
    Ok(delayed::PROGRAM | ends | if to { delayed::DEALT_TO } else { 0 } | haunt)
}

/// The register of the player that `d` keeps, read now (through the copy register, CR 603.7c, 608.2h).
fn kept_player(d: &DelayedTrigger, t: &mut Text<'_>) -> Result<Option<u8>, Refusal> {
    let Some(p) = &d.player else {
        return Ok(None);
    };
    if d.subject.is_some() || t.batched {
        return Err("engine:held player".into());
    }
    let seat = super::value::player(p, t)?;
    let r = t.reg()?;
    t.lines.push(format!("ADD r{r}, {seat}, #0"));
    Ok(Some(r))
}

/// Compiles the making of delayed trigger `d` (CR 603.7a).
pub(super) fn line(d: &DelayedTrigger, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    // Asked first: the instruction before this one is the line before it.
    let its_turn = its_turn(d, t)?;
    let lasts = lasts(d, t.batched)?;
    let until_turn = lasts == delayed::UNTIL_TURN;
    if !supported_event(&d.event) || (until_turn && (d.subject.is_some() || d.player.is_some())) {
        return Err("engine:delayed trigger next occurrence".into());
    }
    let held_reg = held_set(d, c, t)?;
    let player_reg = kept_player(d, t)?;
    let number_reg = match &d.number {
        None if keeps_name(d) => {
            let r = super::choose_type::name_reg(t).filter(|&r| r < 8);
            Some(r.ok_or(crate::filter::CHOSEN_SITE)?)
        }
        None => None,
        Some(n) => Some(kept_number(n, d, c, t)?),
    };
    let copies = copies_event_object(&d.body.effects);
    let event_object = matches!(d.hold, Some(ObjSet::One(ObjRef::EventSubject)));
    // A copy of an object that is gone needs its last-known information, which the record keeps for
    // the one object of an event alone (CR 608.2h).
    if copies && d.hold.is_some() && !event_object {
        return Err("engine:held set copied".into());
    }
    let part = crate::effects::next_part(t)?;
    let combat = d.until == Some(Duration::EndOfCombat);
    let once = d.once && !crate::toggle::on("delayed-fires-every-time");
    let filter = filter(d)?;
    let mut key = delayed::key(!d.next && !combat, d.subject.is_some(), once) | lasts | its_turn;
    if let Some(reg) = held_reg {
        key |= delayed::held(reg);
        if copies && player_reg.is_none() {
            key |= delayed::KEEP;
        }
    }
    if let Some(r) = number_reg {
        key = delayed::with_number(key, r);
    }
    if let Some(r) = player_reg {
        key = delayed::with_player(key, r);
    }
    let made = format!("DELAY #{part}, #{filter}, #{key}");
    let link = |r: &str| format!("LINK {r}, #{}", delayed::LINK);
    match d.subject {
        None => {}
        Some(Followed::Target(i) | Followed::Damaged(i)) => {
            c.targets = c.targets.max(i + 1);
            let src = t.copy(i);
            t.lines.push(link(&format!("r{src}")));
        }
        // CR 603.7c, 611.2c: each of the creatures an earlier effect acted on has a trigger of its own.
        Some(Followed::Affected(k)) => {
            let set = super::affected::reg(k, c, t)?;
            return super::created::each_in(set, true, t, |r, lines| {
                // Wrong compile (scenario mutant): the event is the source's.
                let wrong = crate::toggle::on("followed-group-is-the-source");
                lines.push(link(if wrong { "ctx.self" } else { r }));
                lines.push(made.clone());
            });
        }
        // CR 603.7c, 603.2c: each token the effect made has a trigger of its own.
        Some(Followed::Created(_)) => {
            return super::created::each_ops(true, t, |r, lines| {
                // Wrong compile (scenario mutant): the event is the source's.
                let wrong = crate::toggle::on("followed-token-is-the-source");
                lines.push(link(if wrong { "ctx.self" } else { r }));
                lines.push(made.clone());
            });
        }
    }
    t.lines.push(made);
    Ok(())
}
