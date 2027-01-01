//! `gx-front::lower::attraction`: what Attractions add to the text (CR 718): the visit ability, "claim the prize",
//! opening and rolling to visit, and who visits.
//!
//! | Reading | Lowered to | CR |
//! |---|---|---|
//! | `Visit { body, prize }` | the triggered ability "whenever this is visited, `body`" | 702.159a |
//! | `ClaimPrize` in that body | the effects of `prize` in its place, then the act of claiming | 702.159b |
//! | `OpenAttraction { times }` | `KeywordAct::OpenAttraction`, in a `Repeat` for a number | 701.51b |
//! | `VisitAttractions` | `KeywordAct::RollToVisit` | 701.52a |
//! | `VisitsAttraction` by a player | `TriggerEvent::Visited` of what that player controls | 701.52a |
//!
//! Design: [15-everything-in.md](../../../../docs/hld/15-everything-in.md), the Attractions row.

use std::cell::RefCell;

use super::filter::{number, player_set};
use super::{Refusal, args, kind, null, shape};
use crate::json::Value;
use gx_ir::ability::{Ability, PlayerDeed, TriggerEvent};
use gx_ir::effect::{Effect, KeywordAct};
use gx_ir::filter::{Filter, PlayerRef, PlayerSet, Relation};

/// The event of an ability that hears its own source be visited: the visit ability's.
pub(super) const VISITED: &str = "IsVisited";

std::thread_local! {
    /// The effects of the prize of the visit ability being lowered (CR 702.159b).
    static PRIZE: RefCell<Option<Vec<Effect>>> = const { RefCell::new(None) };
}

/// Puts back the prize of the text around this one, also when a lowering panics.
struct Held(Option<Vec<Effect>>);

impl Drop for Held {
    fn drop(&mut self) {
        PRIZE.set(self.0.take());
    }
}

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// `Ability::Visit` (CR 702.159a): the triggered ability on the visit of its source.
pub(super) fn visit(x: &Value) -> Result<Ability, Refusal> {
    super::statics::check_keys(x, &["body", "prize"]).map_err(|_| shape("visit"))?;
    let said = |v: &Value, why| match super::grant::unwrap_presentation(v).0 {
        v if kind(v) == Some("Spell") => Ok(args(v).clone()),
        _ => Err(shape(why)),
    };
    let prize = match field(x, "prize") {
        Value::Null => None,
        p => Some(prize(&said(p, "prize")?)?),
    };
    let object = |ms: Vec<(&str, Value)>| {
        Value::Obj(ms.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
    };
    let word = |s: &str| Value::Str(s.to_owned());
    let me = object(vec![
        ("args", object(vec![("kind", word("Source"))])),
        ("kind", word("SameObject")),
    ]);
    let heard = object(vec![("event", word(VISITED)), ("objects", me)]);
    let ability = said(field(x, "body"), "visit body")?;
    let Value::Obj(mut members) = ability else {
        return Err(shape("visit body"));
    };
    members.push(("intervening_if".to_owned(), Value::Null));
    members.push(("limits".to_owned(), Value::Null));
    let _held = Held(PRIZE.replace(prize));
    super::ability::triggered(&Value::Obj(members), &object(vec![("Object", heard)]))
}

/// The effects of the prize `p` (CR 702.159b), which its visit ability has in place of "claim the prize".
fn prize(p: &Value) -> Result<Vec<Effect>, Refusal> {
    let said = field(p, "announcement");
    let targets = field(said, "targets").arr().unwrap_or(&[]);
    if !null(said.get("modes")) || !targets.is_empty() {
        return Err(shape("prize with targets or modes"));
    }
    super::ability::body(p.get("body"), Vec::new()).map(|b| b.effects)
}

/// The keyword actions of Attractions (CR 701.51b, 701.52a, 702.159b): `None` for any other action.
pub(super) fn action(actor: &Value, act: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    if let Some(x) = act.get("OpenAttraction") {
        return Some(open(actor, x));
    }
    if let Some(x) = act.get("GetTickets") {
        return Some(super::sticker::tickets(actor, x));
    }
    let k @ ("VisitAttractions" | "ClaimPrize") = act.str()? else {
        return None;
    };
    Some(one(actor).and_then(|p| match k {
        "VisitAttractions" => Ok(vec![act_of(KeywordAct::RollToVisit(p))]),
        _ => claim(p),
    }))
}

fn act_of(a: KeywordAct) -> Effect {
    Effect::KeywordAct(Box::new(a))
}

fn one(actor: &Value) -> Result<PlayerRef, Refusal> {
    match player_set(actor)? {
        PlayerSet::One(p) => Ok(p),
        _ => Err(shape("Attraction actor")),
    }
}

/// "Open an Attraction", or a number of them, one after the other (CR 701.51b).
fn open(actor: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    super::statics::check_keys(x, &["times"]).map_err(|_| shape("open an Attraction"))?;
    let once = vec![act_of(KeywordAct::OpenAttraction(one(actor)?))];
    Ok(match field(x, "times") {
        Value::Null => once,
        n => vec![Effect::Repeat(number(n)?, once)],
    })
}

/// "Claim the prize" (CR 702.159b): the prize of the visit ability this is in, then the act.
fn claim(p: PlayerRef) -> Result<Vec<Effect>, Refusal> {
    let mut effects = PRIZE
        .with_borrow(Clone::clone)
        .ok_or_else(|| shape("prize of no visit ability"))?;
    effects.push(act_of(KeywordAct::Did(p, PlayerDeed::ClaimsPrize)));
    Ok(effects)
}

/// "Whenever `players` visit" one of `objects`: whoever rolls visits what they control (CR 701.52a).
pub(super) fn visited(players: PlayerSet, objects: Filter) -> Result<TriggerEvent, Refusal> {
    let whose = match players {
        PlayerSet::All => return Ok(TriggerEvent::Visited(objects)),
        PlayerSet::One(PlayerRef::You) => Relation::You,
        PlayerSet::Opponents(PlayerRef::You) => Relation::Opponent,
        _ => return Err(shape("visiting player")),
    };
    Ok(TriggerEvent::Visited(Filter::AllOf(vec![
        objects,
        Filter::Controller(whose),
    ])))
}
