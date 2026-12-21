//! `gx-front::lower::ability::event`: one `EventSpec` as a `TriggerEvent`
//! (CR 603.1, 603.6, 500.1).
//!
//! The spec is externally tagged: a zone change with optional from-zone, a
//! step's beginning for a player set, the object events (attacks, blocks,
//! becomes tapped, leaves the battlefield), the player events, a spell cast,
//! and a "one or more" batch around any of them (CR 603.2c). An event wrapped
//! in "the Nth time each turn" is that event plus the count (CR 603.2),
//! [`TriggerEvent::NthEachTurn`]. A shape this module does not read refuses by
//! its kind name, and the families read the events they own first:
//! [`super::super::atkdef`] (an attack on a named defender),
//! [`super::super::dmgtrig`] (damage) and [`super::super::discard`] (a
//! discard).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{field, filter, null, player_set, shape, zone};
use crate::json::Value;
use crate::lower::Refusal;
use gx_ir::ability::{Step, TriggerEvent};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet, Relation};

/// A `TurnPoint` name as a [`Step`].
fn step(p: Option<&str>) -> Result<Step, Refusal> {
    Ok(match p {
        Some("UpkeepBegins") => Step::Upkeep,
        Some("DrawStepBegins") => Step::Draw,
        Some("FirstMainPhaseBegins") => Step::PrecombatMain,
        Some("CombatBegins") => Step::BeginCombat,
        Some("SecondMainPhaseBegins" | "PostcombatMainPhaseBegins") => Step::PostcombatMain,
        Some("EndStepBegins") => Step::End,
        Some("CombatEnds") => Step::EndCombat,
        other => return Err(format!("TurnPoint::{}", other.unwrap_or("?"))),
    })
}

/// Whether an `InZone` sits anywhere inside `v`.
fn holds_zone(v: &Value) -> bool {
    crate::lower::kind(v) == Some("InZone")
        || v.arr().is_some_and(|xs| xs.iter().any(holds_zone))
        || v.obj()
            .is_some_and(|m| m.iter().any(|(_, x)| holds_zone(x)))
}

/// "A card leaves a graveyard" (CR 603.10a): `objects` is one `InZone` of a
/// graveyard with its owner, alone or one member of an `AllOf`; the rest is what
/// the card must be. Any other arrangement of the owner refuses.
fn graveyard_leaver(objects: &Value) -> Result<TriggerEvent, Refusal> {
    use crate::lower::{args, kind};
    let members: Vec<&Value> = if kind(objects) == Some("AllOf") {
        args(objects).arr().unwrap_or(&[]).iter().collect()
    } else {
        vec![objects]
    };
    let mut owner = None;
    let mut rest = Vec::new();
    for m in members {
        if kind(m) == Some("InZone") {
            if owner.replace(args(m)).is_some() {
                return Err(shape("leaves graveyard owner"));
            }
        } else if holds_zone(m) {
            return Err(shape("leaves graveyard owner"));
        } else {
            rest.push(filter(m)?);
        }
    }
    let Some(scope) = owner else {
        return Err(shape("leaves graveyard owner"));
    };
    match crate::lower::filter::scope(scope)? {
        (gx_ir::filter::Zone::Graveyard, Some(players)) => Ok(TriggerEvent::LeavesGraveyard {
            players,
            objects: match rest.len() {
                0 => Filter::Any,
                1 => rest.remove(0),
                _ => Filter::AllOf(rest),
            },
        }),
        _ => Err(shape("leaves graveyard owner")),
    }
}

/// The count of an `NthEachTurn` test (`{"Compare":{"comparison":"Equal",
/// "value":N}}`): at least 1, and equal, never "the third or later".
fn nth_count(test: &Value) -> Result<u8, Refusal> {
    let a = field(test, "args");
    let n = field(field(a, "value"), "args").int();
    match (field(test, "kind").str(), field(a, "comparison").str()) {
        (Some("Compare"), Some("Equal")) => {}
        _ => return Err(shape("nth each turn test")),
    }
    match n.and_then(|n| u8::try_from(n).ok()) {
        Some(n) if n >= 1 => Ok(n),
        _ => Err(shape("nth each turn count")),
    }
}

/// "The Nth time this turn" around an event (CR 603.2): the engine counts
/// draws card by card (CR 121.2) for one player or several, spells cast per
/// player (CR 601.2) unfiltered, as "not a creature" or as "an instant or a
/// sorcery" (CR 205.2a), life lost (CR 119.3, a first time only) and gained (CR 119.9, the
/// controller's), and the source's own first attack of the
/// turn (CR 508.1); any other event refuses.
fn nth(ev: TriggerEvent, n: u8) -> Result<TriggerEvent, Refusal> {
    let you = |p: PlayerSet| p == PlayerSet::One(PlayerRef::You);
    let others =
        |p: PlayerSet| you(p) || matches!(p, PlayerSet::All | PlayerSet::Opponents(PlayerRef::You));
    let any_token = |f: &Filter| matches!(f, Filter::Any | Filter::Token);
    match &ev {
        TriggerEvent::Draws(p) if others(*p) => {}
        TriggerEvent::GainsLife(p) if you(*p) => {}
        TriggerEvent::LosesLife(p) if n == 1 && others(*p) => {}
        TriggerEvent::Cast { spells, .. } if counted_spells(spells) => {}
        // CR 111.2, 603.2: "the Nth time you create a token each turn" is
        // counted by the seat's tokens-created tally, one per token (any
        // token only); "one or more tokens" has only a first time.
        TriggerEvent::CreatesToken { players, objects }
            if others(*players) && any_token(objects) => {}
        TriggerEvent::Batch(inner)
            if n == 1
                && matches!(
                    inner.as_ref(),
                    TriggerEvent::CreatesToken { players, objects }
                        if others(*players) && any_token(objects)
                ) => {}
        // CR 603.2, 508.1: "the first time this creature attacks each turn",
        // counted by the object's own declared attacks (CR 508.4).
        TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)) if n == 1 => {}
        _ => return Err(shape("nth each turn")),
    }
    Ok(TriggerEvent::NthEachTurn(Box::new(ev), n))
}

/// The spell kinds the seat's cast tallies count (CR 601.2i, 205.2a): any,
/// "not a creature" and "an instant or a sorcery"; another kind has no tally.
fn counted_spells(f: &Filter) -> bool {
    use gx_ir::filter::CardType as T;
    match f {
        Filter::Any => true,
        Filter::Not(x) => **x == Filter::Type(T::Creature),
        Filter::AnyOf(xs) => matches!(
            xs.as_slice(),
            [Filter::Type(T::Instant), Filter::Type(T::Sorcery)]
                | [Filter::Type(T::Sorcery), Filter::Type(T::Instant)]
        ),
        _ => false,
    }
}

/// "The first time each turn" (`FirstEachTurn`: [`nth`] with a count of one)
/// or "the first time in the game" (`FirstEachGame`; CR 603.2, 503.1), around
/// the event `ev`. In the game, only "at the beginning of [a player's] first
/// upkeep" is read, that player's own first one. Over every player the text
/// means the first upkeep of the game, another count: refused by name.
fn first(kind: &str, ev: TriggerEvent) -> Result<TriggerEvent, Refusal> {
    if kind == "FirstEachTurn" {
        return nth(ev, 1);
    }
    match ev {
        TriggerEvent::Step {
            step: Step::Upkeep,
            players: PlayerSet::All,
        } => Err(shape("first each game all players")),
        ev @ TriggerEvent::Step {
            step: Step::Upkeep, ..
        } => Ok(TriggerEvent::FirstEachGame(Box::new(ev))),
        _ => Err(shape("first each game")),
    }
}

/// An `NthEachTurn` event `a`: the Nth occurrence of its inner event, except
/// "expend N", which is a total of mana (CR 700.14), not a count of events.
fn nth_event(a: &Value) -> Result<TriggerEvent, Refusal> {
    let n = nth_count(field(a, "test"))?;
    let inner = field(a, "event");
    match inner.obj() {
        Some([(k, e)]) if k == "Player" && field(e, "event").str() == Some("Expends") => {
            Ok(TriggerEvent::Expends {
                players: crime_players(e)?,
                n,
            })
        }
        _ => nth(trigger_event(inner)?, n),
    }
}

/// The players of a "commits a crime" event `a` (CR 700.13): it names no object.
fn crime_players(a: &Value) -> Result<PlayerSet, Refusal> {
    if !null(a.get("objects")) {
        return Err(shape("player event objects"));
    }
    player_set(field(a, "players"))
}

/// "When this Class becomes level N" (CR 717.2a, 603.2): `level` is a
/// constant 2 or 3 and the object is the source itself.
fn class_level(a: &Value) -> Result<TriggerEvent, Refusal> {
    let l = field(a, "level");
    let level = match (field(l, "kind").str(), field(l, "args").int()) {
        (Some("Constant"), Some(n @ 2..=3)) => u8::try_from(n).map_err(|_| shape("class level"))?,
        _ => return Err(shape("class level")),
    };
    let objects = filter(field(a, "objects"))?;
    if objects != Filter::SameObject(ObjRef::Source) {
        return Err(shape("class level object"));
    }
    Ok(TriggerEvent::ClassLevel { level, objects })
}

/// "When you unlock this door" (CR 709.5h), a player event: the door is the
/// half that holds the ability, and only its controller's unlock counts.
fn unlocks_door(v: &Value) -> Option<Result<TriggerEvent, Refusal>> {
    let a = v
        .get("Player")
        .filter(|a| field(a, "event").str() == Some("UnlocksDoor"))?;
    let you = PlayerSet::One(PlayerRef::You);
    Some(
        match (filter(field(a, "objects")), player_set(field(a, "players"))) {
            (Ok(o), Ok(p)) if o == Filter::SameObject(ObjRef::Source) && p == you => {
                Ok(TriggerEvent::UnlocksThisDoor)
            }
            (Err(e), _) | (_, Err(e)) => Err(e),
            _ => Err(shape("unlocks door")),
        },
    )
}

/// "Whenever you fully unlock a Room" (CR 709.5i), a player event: the Room is
/// one the player controls, so the controller joins the object filter.
fn fully_unlocks(v: &Value) -> Option<Result<TriggerEvent, Refusal>> {
    let a = v
        .get("Player")
        .filter(|a| field(a, "event").str() == Some("FullyUnlocksRoom"))?;
    let you = PlayerSet::One(PlayerRef::You);
    Some(
        match (filter(field(a, "objects")), player_set(field(a, "players"))) {
            (Ok(o), Ok(p)) if p == you => Ok(TriggerEvent::FullyUnlocks(Filter::AllOf(vec![
                o,
                Filter::Controller(Relation::You),
            ]))),
            (Err(e), _) | (_, Err(e)) => Err(e),
            _ => Err(shape("fully unlocks room")),
        },
    )
}

/// "Whenever you create a token" (CR 111.2, 603.2): the creator set and what
/// the created token must be.
fn creates_token(a: &Value) -> Result<TriggerEvent, Refusal> {
    Ok(TriggerEvent::CreatesToken {
        players: player_set(field(a, "players"))?,
        objects: if null(a.get("objects")) {
            Filter::Any
        } else {
            filter(field(a, "objects"))?
        },
    })
}

/// "Whenever you copy a spell" (CR 707.10): the copy's controller and what the
/// copied spell must be.
fn copies(a: &Value) -> Result<TriggerEvent, Refusal> {
    Ok(TriggerEvent::Copies {
        players: player_set(field(a, "players"))?,
        spells: filter(field(a, "spells"))?,
    })
}

/// The life, draw or energy event of `players` (CR 119.3, 121.1, 107.14),
/// which names no object.
fn player_only(e: &str, p: PlayerSet, a: &Value) -> Result<TriggerEvent, Refusal> {
    if !null(a.get("objects")) {
        return Err(shape("player event objects"));
    }
    Ok(match e {
        "GainsLife" => TriggerEvent::GainsLife(p),
        "LosesLife" => TriggerEvent::LosesLife(p),
        "GetsEnergy" => TriggerEvent::GetsEnergy(p),
        _ => TriggerEvent::Draws(p),
    })
}

/// One `EventSpec` (externally tagged): the trigger events of
/// [`TriggerEvent`]; any other refuses by its kind.
pub fn trigger_event(v: &Value) -> Result<TriggerEvent, Refusal> {
    // An M1 lane's event (SEAM-M1), else today's arms.
    let own = || own_event(v);
    if let Some(r) = crate::lower::lanes::trigger_event(v).or_else(own) {
        return r;
    }
    let Some([(k, a)]) = v.obj() else {
        return Err(format!("EventSpec::{}", v.str().unwrap_or("?")));
    };
    let objects = || filter(field(a, "objects"));
    let players = || player_set(field(a, "players"));
    let ev = field(a, "event").str();
    Ok(match (k.as_str(), ev) {
        ("ZoneChange", _) => TriggerEvent::ZoneChange {
            from: match a.get("from") {
                None | Some(Value::Null) => None,
                Some(z) => Some(zone(z.str())?),
            },
            to: zone(field(a, "to").str())?,
            objects: objects()?,
        },
        ("Turn", _) => TriggerEvent::Step {
            step: step(field(a, "point").str())?,
            players: players()?,
        },
        ("Object", Some("Attacks")) => TriggerEvent::Attacks(objects()?),
        ("Object", Some("Blocks")) => TriggerEvent::Blocks(objects()?),
        // CR 509.3c: once per combat for the attacker, at the declaration.
        ("Object", Some("BecomesBlocked")) => TriggerEvent::BecomesBlocked(objects()?),
        // CR 508.3f, 509.3g: once per combat at the declaration of blockers.
        ("Object", Some("AttacksAndIsNotBlocked")) => TriggerEvent::AttacksUnblocked(objects()?),
        // CR 506.5: the only creature declared as an attacker.
        ("Object", Some("AttacksAlone")) => TriggerEvent::AttacksAlone(objects()?),
        ("Object", Some("BecomesTapped")) => TriggerEvent::BecomesTapped(objects()?),
        ("Object", Some("Transforms")) => TriggerEvent::Transforms(objects()?),
        ("Object", Some("LeavesBattlefield")) => TriggerEvent::Leaves(objects()?),
        // CR 603.10b: "when this phases out"; looks back at the permanent.
        ("Object", Some("PhasesOut")) => TriggerEvent::PhasesOut(objects()?),
        // CR 702.26a, 702.26c, 603.10: "when this phases in"; post-event check.
        ("Object", Some("PhasesIn")) => TriggerEvent::PhasesIn(objects()?),
        // CR 701.37a: "when this creature becomes monstrous".
        ("Object", Some("BecomesMonstrous")) => TriggerEvent::BecomesMonstrous(objects()?),
        // CR 701.50f: "whenever a creature you control connives".
        ("Object", Some("Connives")) => TriggerEvent::Connives(objects()?),
        // CR 701.44b: "whenever a creature you control explores".
        ("Object", Some("Explores")) => TriggerEvent::Explores(objects()?),
        // CR 702.122e: "whenever this Vehicle becomes crewed".
        ("Object", Some("Crewed")) => TriggerEvent::Crewed(objects()?),
        // CR 603.10a, 404.1: "whenever a card leaves your graveyard"; the
        // graveyard's owner is the `InZone` member of the objects.
        ("Object", Some("LeavesGraveyard")) => graveyard_leaver(field(a, "objects"))?,
        ("Spell", Some("Cast")) => TriggerEvent::Cast {
            players: players()?,
            spells: filter(field(a, "spells"))?,
        },
        // CR 707.10: a copy put on the stack, by the player who controls it.
        ("Spell", Some("Copy")) => copies(a)?,
        // CR 603.9, 603.10f: "whenever a player loses the game".
        ("Player", Some("LosesGame")) => {
            if !null(a.get("objects")) {
                return Err(shape("player event objects"));
            }
            TriggerEvent::PlayerLoses(players()?)
        }
        // CR 701.21a: "whenever you sacrifice a permanent"; its objects are
        // what the sacrificed permanent must be.
        // CR 700.13: "whenever you commit a crime"; the set is who commits it.
        ("Player", Some("CommitsCrime")) => TriggerEvent::CommitsCrime(crime_players(a)?),
        // CR 700.17: "whenever you face a dilemma"; the set is who faces it.
        ("Player", Some("FacesDilemma")) => TriggerEvent::FacesDilemma(crime_players(a)?),
        // CR 701.22d, 701.25d: "whenever you scry", "whenever you surveil".
        ("Player", Some("Scries")) => TriggerEvent::Scries(crime_players(a)?),
        ("Player", Some("Surveils")) => TriggerEvent::Surveils(crime_players(a)?),
        ("Player", Some("Sacrifices")) => TriggerEvent::Sacrifices {
            players: players()?,
            objects: objects()?,
        },
        ("Player", Some("CreatesToken")) => creates_token(a)?,
        ("Player", Some(e @ ("GainsLife" | "LosesLife" | "Draws" | "GetsEnergy"))) => {
            player_only(e, players()?, a)?
        }
        // "Enters under your control": a move onto the battlefield whose
        // object filter names its controller (CR 603.6a).
        ("Player", Some("EntersUnderControl")) if players()? == PlayerSet::All => {
            TriggerEvent::ZoneChange {
                from: None,
                to: gx_ir::filter::Zone::Battlefield,
                objects: objects()?,
            }
        }
        // CR 717.2a: "When this Class becomes level N"; the level is a
        // constant 2 or 3 and the object is the Class itself.
        ("ClassLevel", _) => class_level(a)?,
        // CR 715.2a: a chapter ability's chapter number.
        ("SagaChapter", _) => crate::lower::saga::event(a)?,
        // CR 603.2c: "one or more" batch trigger (whole-batch, uncounted).
        ("Batch", _) => {
            let per = field(a, "per").str();
            if per != Some("Whole") {
                return Err(format!("BatchPer::{}", per.unwrap_or("?")));
            }
            if !null(a.get("count")) {
                return Err(shape("batch count"));
            }
            if !null(a.get("including")) {
                return Err(shape("batch including"));
            }
            let inner = trigger_event(field(a, "event"))?;
            if matches!(inner, TriggerEvent::Batch(_)) {
                return Err(shape("nested batch"));
            }
            TriggerEvent::Batch(Box::new(inner))
        }
        // CR 603.2: "the first time each turn" and "the Nth time each turn"
        // around a player event's own points or cards.
        ("FirstEachTurn" | "FirstEachGame", None) => first(k, trigger_event(a)?)?,
        ("NthEachTurn", None) => nth_event(a)?,
        (k, e) => {
            // An attack event, then damage and discard events: their
            // families, else today's refusal.
            return crate::lower::atkdef::event(v)
                .or_else(|| crate::lower::dmgtrig::event(v))
                .or_else(|| crate::lower::discard::event(v))
                .unwrap_or_else(|| match e {
                    Some(e) => Err(format!("{k}Event::{e}")),
                    None => Err(format!("EventSpec::{k}")),
                });
        }
    })
}

/// "Whenever day becomes night or night becomes day" (CR 732.1): any
/// player's game, no objects; `None` for any other event.
fn day_night_event(v: &Value) -> Option<Result<TriggerEvent, Refusal>> {
    let a = v.get("Player")?;
    (field(a, "event").str() == Some("DayNightChanges")).then(|| {
        if null(a.get("objects")) && player_set(field(a, "players")) == Ok(PlayerSet::All) {
            Ok(TriggerEvent::DayNightChanges)
        } else {
            Err(shape("day night event"))
        }
    })
}

/// The events this file lowers on their own, before the arms of `trigger_event`.
fn own_event(v: &Value) -> Option<Result<TriggerEvent, Refusal>> {
    day_night_event(v)
        .or_else(|| unlocks_door(v))
        .or_else(|| fully_unlocks(v))
        .or_else(|| control_change_event(v))
        .or_else(|| fights_event(v))
}

/// CR 701.14a: "whenever a creature you control fights".
fn fights_event(v: &Value) -> Option<Result<TriggerEvent, Refusal>> {
    let a = v
        .get("Object")
        .filter(|a| field(a, "event").str() == Some("Fights"))?;
    Some(filter(field(a, "objects")).map(TriggerEvent::Fights))
}

/// Control-loss and control-change events (CR 603.10d).
fn control_change_event(v: &Value) -> Option<Result<TriggerEvent, Refusal>> {
    let (from, to, obj) = if let Some(a) = v.get("ControlChanges") {
        (field(a, "from"), Some(field(a, "to")), field(a, "objects"))
    } else {
        let a = v
            .get("Player")
            .filter(|a| field(a, "event").str() == Some("LosesControl"))?;
        (field(a, "players"), None, field(a, "objects"))
    };
    Some((|| {
        Ok(TriggerEvent::ControlChange {
            from: player_set(from)?,
            to: to.map_or(Ok(PlayerSet::All), player_set)?,
            objects: filter(obj)?,
        })
    })())
}
