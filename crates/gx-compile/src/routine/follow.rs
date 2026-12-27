//! `gx-compile::routine::follow`: the card the source became (CR 400.7,
//! 603.10a, 704.5m).
//!
//! No routine holds a reference to an object the source became: a moved
//! object is a new one (CR 400.7), and `ctx.self` still names the old. The
//! source's card is found instead by the source-card atom, which compares
//! slots (`act::lki::source_card_for_resolving`: the card the source became,
//! while that exact incarnation is live in a public zone). "Return this card
//! to its owner's hand" after its host left is a loop over the graveyard for
//! that atom, so a card that was exiled instead, or moved again, is not there
//! and nothing happens (CR 400.7).
//!
//! The zone searched is the one the trigger's own event names ([`became_in`]):
//! exile for "when this is put into exile from the battlefield", the
//! graveyard for "when this dies" and for an Aura whose host left (CR 400.7e,
//! 603.6c, 603.10a). Both are public zones; a hand or a library is not, and
//! refuses `engine:source became <zone>`.
//!
//! The object the triggering event's subject became is read into a register by
//! `FOLLOW` on the resolving trigger's subject ([`event_destination`]); the
//! register is dead when the subject is a token, moved again, or went to a
//! hidden zone (CR 400.7). A loop's skip list keeps the refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Text;
use crate::filter::Refusal;
use gx_ir::{
    ability::TriggerEvent,
    filter::{Filter, ObjRef, ObjSet, Zone},
};

/// Whether `f` matches only `ObjRef::Source` (modulo tautological `Filter::Any`).
fn is_self_source(f: &Filter) -> bool {
    match f {
        Filter::SameObject(ObjRef::Source) => true,
        Filter::AllOf(xs) => {
            xs.contains(&Filter::SameObject(ObjRef::Source))
                && xs
                    .iter()
                    .all(|x| matches!(x, Filter::Any | Filter::SameObject(ObjRef::Source)))
        }
        _ => false,
    }
}

/// The zone the card a trigger's source became is in: the destination of the
/// event when that event is the source's own move, else its graveyard (the
/// source died with or after another object, as an Aura whose host left).
pub fn became_in(ev: &TriggerEvent) -> Zone {
    match ev {
        TriggerEvent::ZoneChange { to, objects, .. }
            if is_self_source(objects)
                && !crate::toggle::on("source-became-reads-graveyard-only") =>
        {
            *to
        }
        _ => Zone::Graveyard,
    }
}

/// The set `ObjRef::SourceBecame` stands for: the one card in `zone` (a
/// graveyard or exile) that is the source's own.
pub(super) fn source_became(zone: Zone) -> Result<ObjSet, Refusal> {
    match zone {
        Zone::Graveyard | Zone::Exile => Ok(ObjSet::Zone {
            zone,
            players: None,
            filter: Filter::SameObject(ObjRef::SourceCard),
        }),
        z => Err(format!("engine:source became {z:?}")),
    }
}

/// CR 400.7, 608.2c: `Cond::Is(SourceBecame, f)`, "if this card is in your
/// graveyard": 1 when the source's own card is in the zone it was left in and
/// `f` holds of it, else 0. The card is found as [`source_became`] finds it,
/// narrowed by `f`, and counted (no routine holds a reference to it).
pub(super) fn became_is(
    f: &Filter,
    c: &mut super::Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = source_became(t.became)?
    else {
        return Err("compile:source became set".into());
    };
    let set = ObjSet::Zone {
        zone,
        players,
        filter: Filter::AllOf(vec![filter, f.clone()]),
    };
    let s = super::sacrifice::free_set(t, "source became test")?;
    let mark = t.next;
    t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
    super::each_obj(&set, true, false, t, c, |o| {
        format!("SET_ADD s{s}, {o}, #0")
    })?;
    t.release(mark, c);
    let (n, d) = (t.reg()?, t.reg()?);
    t.lines.push(format!("COUNT_SET r{n}, s{s}, #0"));
    t.lines.push(format!("NE r{d}, r{n}, #0"));
    Ok(format!("r{d}"))
}

/// CR 400.7: an object a move made is read only after that move.
pub(super) fn check_late(plan: &super::asof::Plan) -> Result<(), Refusal> {
    match plan.too_early() {
        0 => Ok(()),
        _ => Err("compile:object after a move before the move".into()),
    }
}

/// Whether a trigger whose routine `c` is may read the source's counters as
/// it last existed (`Expr::SubjectCountersLki`, CR 603.10a): only the
/// source's own leaves-the-battlefield row, alone (`batch` is a batch or
/// "Nth time" row), whose look-back match keeps the count of the moving slot
/// before the move is written (`gx-core::trigger::carry`). Any other row
/// refuses by name.
pub fn counters_lki(ev: &TriggerEvent, batch: bool, c: &super::Compiled) -> Result<(), Refusal> {
    let me = |f: &Filter| *f == Filter::SameObject(ObjRef::Source);
    let own = match ev {
        TriggerEvent::ZoneChange {
            from: Some(Zone::Battlefield),
            objects,
            ..
        } => me(objects),
        TriggerEvent::Leaves(objects) => me(objects),
        _ => false,
    };
    if c.reads_counters_lki && (batch || !own) {
        return Err("engine:counters as it last existed off its own leave".into());
    }
    Ok(())
}

/// Whether a trigger whose routine `c` is may count the counters on its
/// source (`CountersOn(_, Source)`, CR 608.2h, 122.2). The count of a source
/// that left is read from the row its ability holds, written before the
/// departing move; a pending trigger that move itself forms has no such row
/// (its image is taken after the move), so only an event that cannot be the
/// source's own departure compiles: a step, a chapter, a cast, damage, an
/// attack or a block. Any other row refuses by name.
pub fn source_counters(ev: &TriggerEvent, c: &super::Compiled) -> Result<(), Refusal> {
    if c.reads_source_counters && !is_before_move(ev) {
        return Err("engine:counters as it last existed".into());
    }
    // CR 400.7: a member of a group that left the battlefield is held as it was, and a pick is
    // among what the members became, which no op reads for a group yet.
    if c.picks_group && left_battlefield(ev) {
        return Err("engine:pick among a group that left the battlefield".into());
    }
    Ok(())
}

fn left_battlefield(ev: &TriggerEvent) -> bool {
    match ev {
        TriggerEvent::ZoneChange { from, to, .. } => {
            from.is_none_or(|z| z == Zone::Battlefield) && *to != Zone::Battlefield
        }
        TriggerEvent::Leaves(_) => true,
        TriggerEvent::NthEachTurn(inner, _)
        | TriggerEvent::FromNthEachTurn(inner, _)
        | TriggerEvent::OnceEachTurn(inner) => left_battlefield(inner),
        _ => false,
    }
}

fn is_before_move(ev: &TriggerEvent) -> bool {
    match ev {
        TriggerEvent::Step { .. }
        | TriggerEvent::Chapter(_)
        | TriggerEvent::Cast { .. }
        | TriggerEvent::CastGiven { .. }
        | TriggerEvent::Damage(_)
        | TriggerEvent::AttacksWith { .. }
        | TriggerEvent::AttacksTogether { .. }
        | TriggerEvent::AttacksPlayer { .. }
        | TriggerEvent::AttacksEachDefender { .. }
        | TriggerEvent::AttacksEnchantedPlayer { .. }
        | TriggerEvent::AttacksEnchanted { .. }
        | TriggerEvent::Attacks(_)
        | TriggerEvent::AttacksAlone(_)
        | TriggerEvent::Blocks(_)
        // CR 122.6: a removal of counters is never the source's departure.
        | TriggerEvent::CountersRemoved { .. } => true,
        TriggerEvent::ZoneChange {
            from,
            to: Zone::Battlefield,
            ..
        } if *from != Some(Zone::Battlefield) => true,
        TriggerEvent::NthEachTurn(inner, _) | TriggerEvent::FromNthEachTurn(inner, _) | TriggerEvent::OnceEachTurn(inner) => {
            is_before_move(inner)
        }
        _ => false,
    }
}

std::thread_local! {
    static SOURCE_LIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` with [`source_live`] set from `ev` (CR 608.2h, 122.2).
pub fn with_source_live<R>(ev: &TriggerEvent, f: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            SOURCE_LIVE.with(|c| c.set(self.0));
        }
    }
    let _r = Restore(SOURCE_LIVE.with(|c| c.replace(is_before_move(ev))));
    f()
}

pub(super) fn source_live() -> bool {
    SOURCE_LIVE.with(std::cell::Cell::get)
}

/// `ObjRef::EventDestination` as an operand: `FOLLOW` on the resolving
/// trigger's subject into a fresh register (CR 400.7, 400.7e, 603.6c). Only a
/// trigger body has a subject, and a union batch has no one register for it.
pub(crate) fn event_destination(t: &mut Text<'_>) -> Result<String, Refusal> {
    if !t.trigger || t.batched {
        return Err("engine:object after a move not built: operand event".into());
    }
    let r = t.reg()?;
    t.lines
        .push(format!("FOLLOW r{r}, {}", gx_prog::op::FOLLOW_SUBJECT));
    Ok(format!("r{r}"))
}
