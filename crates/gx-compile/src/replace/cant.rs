//! `gx-compile::replace::cant`: which definitions say that an event a cost may hold can't happen (CR 614.17,
//! 614.17b), and the statics that say an event can't happen to a player or to permanents (CR 101.2, 119.7,
//! 121.3, 122.1, 614.17).

use super::{ENTER, ProgFilters, ReplDef, class, filter, kind, qual, routine};
use crate::filter::Refusal;
use gx_ir::change::Change;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::rule::{Happening, Rule};
use gx_ir::statics::{Scope, StaticAbility};
use gx_prog::repl::put_counters as pack;

impl ReplDef {
    /// Whether it says that an object can't move out of the zone it is in
    /// ("can't be sacrificed", CR 614.17), and not only that it can't enter; or
    /// that counters can't be put or removed. A cost may hold any of these events.
    pub fn cant_move(&self) -> bool {
        let moves = self.kind == kind::ZONE_MOVE && self.zq != ENTER;
        let counters = matches!(self.kind, kind::ADD_COUNTERS | kind::REMOVE_COUNTERS);
        self.class == class::CANT && (moves || counters)
    }

    /// Whether it says that an object can't enter the battlefield (CR 614.17d).
    pub fn cant_enter(&self) -> bool {
        self.class == class::CANT && self.kind == kind::ZONE_MOVE && self.zq & ENTER != 0
    }
}

/// The row of the can't class that drops every event `on` (its kind, qualifier and the routine's
/// argument) of what `affected` names, whatever would cause it (CR 614.17).
const fn drop_row((kind, qualifier, arg): (u8, u8, u16), affected: u16) -> ReplDef {
    ReplDef {
        kind,
        zq: 0,
        qualifier,
        class: class::CANT,
        flags: 0,
        routine: routine::code(routine::DROP, arg),
        affected,
        source: filter::ANY,
    }
}

/// Counters of kind `id` are put on something, or of any kind with 0 (CR 122.6).
const fn put(id: u8) -> (u8, u8, u16) {
    (kind::ADD_COUNTERS, qual::PUT_COUNTERS, pack::arg(id, 0))
}

/// Compiles "`players` can't gain life", "can't draw cards" and "can't get counters" (CR 101.2, 119.7,
/// 121.3, 122.1), or no more than one card each turn (CR 121.2b): one row of the can't class for each change that drops the life gain, the one draw
/// (CR 121.2) or the counters whatever would cause them. `Ok(false)` when no change of the static is one; a
/// condition, another subject or a change of another kind beside it refuses.
pub(crate) fn seat_event(s: &StaticAbility, out: &mut Vec<ReplDef>) -> Result<bool, Refusal> {
    let event = |c: &Change| match c {
        Change::NoLifeGain => Some(Ok((kind::GAIN_LIFE, qual::ANY, 0))),
        // CR 119.8: life lost to damage and life that is paid too.
        Change::NoLifeLoss => Some(Ok((kind::LOSE_LIFE, qual::ANY, 0))),
        Change::NoDraws(0) => Some(Ok((kind::DRAW, qual::ANY, 0))),
        // CR 121.2b: each draw is asked for itself, so of several the first is made.
        Change::NoDraws(1) => Some(Ok((kind::DRAW, qual::DRAWN_BEFORE, 0))),
        Change::NoDraws(_) => Some(Err("engine:draw limit".into())),
        Change::Rule(r) => match **r {
            Rule::CantHappen(Happening::ReceiveCounters(k)) => {
                Some(k.map_or(Ok(0), crate::routine::counter::seat_of).map(put))
            }
            _ => None,
        },
        _ => None,
    };
    if !s.changes.iter().any(|c| event(c).is_some()) {
        return Ok(false);
    }
    if s.cond.is_some() {
        return Err("engine:player can't condition".into());
    }
    // The same players, and for counters, which permanents get too, the players alone.
    let (affected, alone) = match &s.scope {
        // Wrong compile (scenario mutant `PlayerCantHitsEveryPlayer`): the players are not read.
        Scope::Players(_) if crate::toggle::on("player-cant-hits-every-player") => {
            (filter::ANY, filter::PLAYER_ANY)
        }
        Scope::Players(PlayerSet::All) => (filter::ANY, filter::PLAYER_ANY),
        Scope::Players(PlayerSet::One(PlayerRef::You)) => (filter::YOU, filter::PLAYER_YOU),
        Scope::Players(PlayerSet::Opponents(PlayerRef::You)) => {
            (filter::OPPONENT, filter::PLAYER_OPPONENT)
        }
        _ => return Err("engine:player can't scope".into()),
    };
    for c in &s.changes {
        let on = event(c).ok_or("engine:player can't change")??;
        // Wrong compile (scenario mutant `PlayerCantDrawDropped`): the draw happens.
        if on.0 == kind::DRAW && crate::toggle::on("player-cant-draw-dropped") {
            continue;
        }
        // Wrong compile (scenario mutant `LockedLifeIsLost`): only the gain can't happen.
        if on.0 == kind::LOSE_LIFE && crate::toggle::on("locked-life-is-lost") {
            continue;
        }
        let counters = on.0 == kind::ADD_COUNTERS;
        out.push(drop_row(on, if counters { alone } else { affected }));
    }
    Ok(true)
}

/// The kind, the qualifier and the argument of the rows that keep `h` from happening to `objects`; `None`
/// under a wrong compile that leaves the ban out.
fn event(h: Happening, objects: &Filter) -> Result<Option<(u8, u8, u16)>, Refusal> {
    Ok(Some(match h {
        // Such a row would pass a player too, who gets counters as well.
        Happening::ReceiveCounters(_) if *objects == Filter::Any => {
            return Err("engine:ban on counters on every permanent".into());
        }
        // Wrong compile (scenario mutant `CounterBanAnyKind`): the kind is not read.
        Happening::ReceiveCounters(_) if crate::toggle::on("counter-ban-any-kind") => put(0),
        Happening::ReceiveCounters(k) => put(k.map_or(Ok(0), crate::routine::counter::of)?),
        // Wrong compile (scenario mutant `UntapBanDropped`): the permanent untaps.
        Happening::Untap if crate::toggle::on("untap-ban-dropped") => return Ok(None),
        Happening::Untap => (kind::UNTAP, qual::ANY, 0),
        // Wrong compile (scenario mutant `EventBanDropped`): the event happens.
        Happening::TurnFaceUp | Happening::PhaseIn | Happening::BecomeSuspected
            if crate::toggle::on("event-ban-dropped") =>
        {
            return Ok(None);
        }
        Happening::TurnFaceUp => (kind::TURN_FACE_UP, qual::ANY, 0),
        // What is phased out is seen by no filter (CR 702.26b).
        Happening::PhaseIn if !matches!(objects, Filter::Any | Filter::Permanent) => {
            return Err("engine:phase-in ban scope".into());
        }
        Happening::PhaseIn => (kind::PHASE_IN, qual::ANY, 0),
        Happening::BecomeSuspected => (kind::DESIGNATE, qual::SUSPECTED, 0),
    }))
}

/// Compiles the events that the static `s` of permanents says can't happen to them (CR 614.17) into rows
/// of the can't class, and gives back what else `s` says, `None` when that is nothing.
pub(crate) fn object_events(
    s: &StaticAbility,
    pf: &mut ProgFilters<'_>,
    out: &mut Vec<ReplDef>,
) -> Result<Option<StaticAbility>, Refusal> {
    let mut rest = s.clone();
    let mut events = Vec::new();
    rest.changes.retain(|c| match c {
        Change::Rule(r) => match **r {
            Rule::CantHappen(h) => {
                events.push(h);
                false
            }
            _ => true,
        },
        _ => true,
    });
    if events.is_empty() {
        return Ok(Some(rest));
    }
    let objects = match &s.scope {
        Scope::This => Filter::SameObject(ObjRef::Source),
        Scope::Attached => Filter::SameObject(ObjRef::AttachedToSource),
        Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        }) => filter.clone(),
        _ => return Err("engine:event ban scope".into()),
    };
    let from = out.len();
    for h in events {
        let Some(on) = event(h, &objects)? else {
            continue;
        };
        // "Permanents can't phase in" is of every permanent, whose status no filter reads there.
        let every = Filter::Any;
        let of = if h == Happening::PhaseIn {
            &every
        } else {
            &objects
        };
        out.push(drop_row(on, pf.code(of)?));
    }
    // CR 611.3a: a ban with a condition holds while that does.
    if let Some(c) = &s.cond {
        let c = crate::combat::gated::condition(c, pf.st)?;
        super::turn::gate(c, out.get_mut(from..).unwrap_or_default(), pf)?;
    }
    Ok((!rest.changes.is_empty()).then_some(rest))
}
