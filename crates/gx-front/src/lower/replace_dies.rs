//! The destination replacement with a rider, `Repl::DiesExileInstead` (CR
//! 614.1a, 614.6, 111.1): the event is `ZoneChange` battlefield to graveyard of
//! a creature an opponent controls (a token too, or only a nontoken); the body
//! is the move to exile and one creation of a token under you, either as
//! `ModifyEvent` `SetDestination` then `CreateTokens`, or as a `Move` of the
//! event's subject to exile then a `ReflexiveTrigger` of one creation ("When
//! you do"; a reflexive triggered ability the replacement pends, CR 603.12,
//! 603.7a, 603.7f: `reflexive`). The first form makes the token in the same
//! modified event.
//!
//! [`instead`] reads where an object goes in place of a graveyard (CR 614.1a, 614.12, 113.6, 401.3, 700.4):
//! the source, a card or a token of a filter, from the battlefield or from anywhere, by its discard or as it
//! would be destroyed, and what is done with it behind the move (CR 614.6). Every other shape is `None` and
//! keeps the refusal by the ability's kind.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::replace::change;
use super::{args, filter, kind};
use crate::json::Value;
use gx_ir::ability::Repl;
use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, Relation, Zone};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// An opponent's nontoken creature that would die is exiled and a token is
/// created instead (CR 614.1a, 614.6, 111.1): the battlefield-to-graveyard
/// move of exactly that set, replaced by the move to exile and one creation
/// of a token under you.
fn dies_exile_instead(zone: &Value, x: &Value) -> Option<Repl> {
    if field(zone, "from").str() != Some("Battlefield")
        || field(zone, "to").str() != Some("Graveyard")
    {
        return None;
    }
    let objects = filter::filter(field(zone, "objects")).ok()?;
    let creature = [
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::Opponent),
    ];
    let nontoken = Filter::AllOf(
        [
            creature.to_vec(),
            vec![Filter::Not(Box::new(Filter::Token))],
        ]
        .concat(),
    );
    // A token that dies is exiled too when the filter does not say nontoken.
    if objects != nontoken && objects != Filter::AllOf(creature.to_vec()) {
        return None;
    }
    let ins = x.get("body")?.get("instructions")?.arr()?;
    let [dest, make] = ins else {
        return None;
    };
    let op = args(make).get("operation")?;
    let reflexive = change(dest).and_then(|c| c.get("SetDestination")?.str()) != Some("Exile");
    let made = if !reflexive {
        if kind(make) != Some("Effect") || kind(op) != Some("CreateTokens") {
            return None;
        }
        super::tokens::effects(args(op)).ok()?
    } else {
        reflexive_made(dest, make, op)?
    };
    let [Effect::CreateTokens(token)] = made.as_slice() else {
        return None;
    };
    let token = token.clone();
    if token.who != PlayerRef::You {
        return None;
    }
    Some(if reflexive {
        Repl::DiesExileInsteadReflexive { objects, token }
    } else {
        Repl::DiesExileInstead { objects, token }
    })
}

/// What the reflexive form makes: the move of the event's subject to plain
/// exile, then a reflexive trigger of one creation on that move.
fn reflexive_made(dest: &Value, make: &Value, op: &Value) -> Option<Vec<Effect>> {
    // "Exile it instead. When you do, create a token": the move of the
    // event's subject to exile, then a reflexive trigger of one creation.
    let mv = args(dest).get("operation")?;
    let mv_args = args(mv);
    if kind(dest) != Some("Effect")
        || kind(mv) != Some("Move")
        || kind(field(mv_args, "objects")) != Some("One")
        || kind(args(field(mv_args, "objects"))) != Some("EventSubject")
        || !plain_exile(field(mv_args, "destination"))
        || !field(mv_args, "qualifiers").arr()?.is_empty()
        || kind(make) != Some("Effect")
        || kind(op) != Some("ReflexiveTrigger")
        || !field(args(op), "condition").is_null()
    {
        return None;
    }
    // CR 603.12: "when you do" is the move just made, and the trigger
    // targets nothing (its row has no target slot).
    let ann = field(args(op), "announcement");
    let untargeted =
        field(ann, "modes").is_null() && field(ann, "targets").arr().is_some_and(<[_]>::is_empty);
    if field(args(op), "performed").int() != field(args(dest), "result").int()
        || field(args(dest), "result").is_null()
        || !untargeted
    {
        return None;
    }
    let [inner] = args(op).get("body")?.get("instructions")?.arr()? else {
        return None;
    };
    if kind(inner) != Some("Effect") {
        return None;
    }
    let made = args(inner).get("operation")?;
    (kind(made) == Some("CreateTokens")).then(|| super::tokens::effects(args(made)).ok())?
}

/// A face-up exile with nothing it arrives with (no counters, no states).
fn plain_exile(dest: &Value) -> bool {
    let Some(x) = dest.get("Exile") else {
        return false;
    };
    let arrival = field(x, "arrival");
    field(arrival, "counters")
        .arr()
        .is_some_and(<[_]>::is_empty)
        && field(arrival, "states").arr().is_some_and(<[_]>::is_empty)
        && field(x, "visibility").str() == Some("FaceUp")
}

/// Whether `i` is an `Effect` `Reveal` of exactly the one object `what` and nothing else.
fn reveals(i: &Value, what: &str) -> bool {
    if kind(i) != Some("Effect") {
        return false;
    }
    let op = field(args(i), "operation");
    let a = args(op);
    let objects = field(a, "objects");
    kind(op) == Some("Reveal")
        && a.obj().is_some_and(|f| f.len() == 1)
        && kind(objects) == Some("One")
        && kind(args(objects)) == Some(what)
}

/// The source itself, in place of any other move off the battlefield, is exiled (CR 614.1a).
pub(super) fn leaves_exiled(e: &Value, x: &Value) -> Option<Repl> {
    let [one] = field(field(x, "body"), "instructions").arr()? else {
        return None;
    };
    let it = field(e, "objects");
    let plain = field(x, "active").str() == Some("Battlefield")
        && e.obj()?.len() == 2
        && field(e, "event").str() == Some("LeavesBattlefield")
        && kind(it) == Some("SameObject")
        && kind(args(it)) == Some("Source")
        && change(one)?.get("SetDestination")?.str() == Some("Exile");
    plain.then_some(Repl::LeavesExiled)
}

/// The replacement `x` of a move to a graveyard, a discard or a destruction by the one change of where
/// the object goes, and what is done with it then.
pub(super) fn instead(x: &Value) -> Option<Repl> {
    let ins = field(field(x, "body"), "instructions").arr()?;
    let event = field(x, "event");
    if x.obj()?.len() != 3 {
        return None;
    }
    if let Some(e) = event.get("Object") {
        return regenerate_self(x, e, ins);
    }
    if let Some(e) = event.get("Discard") {
        return discard_instead(x, e, ins);
    }
    let z = event.get("ZoneChange")?;
    zone_change(x, z, ins)
        // Tokens alone are a rider of the move itself.
        .or_else(|| dies_exile_instead(z, x).filter(|_| battlefield(x)))
        .or_else(|| and_then(x, z, ins))
}

/// Whether the replacement `x` is that of a permanent, while it is one (CR 113.6).
fn battlefield(x: &Value) -> bool {
    field(x, "active").str() == Some("Battlefield")
}

/// "Exile it instead" and what is done with it (CR 614.6): the move alone is one of the shapes above.
fn and_then(x: &Value, z: &Value, ins: &[Value]) -> Option<Repl> {
    let (one, rest) = ins.split_first().filter(|(_, rest)| !rest.is_empty())?;
    let result = field(args(one), "result").int();
    let steps = (rest.iter())
        .map(|i| super::replace_body::step_behind(i, result))
        .collect::<Option<Vec<_>>>();
    let then = match steps {
        Some(then) => then,
        None => vec![super::replace_body::text_behind(rest, result)?],
    };
    let moved = Box::new(zone_change(x, z, core::slice::from_ref(one))?);
    Some(Repl::MovedThen { moved, then })
}

/// Where the instruction `i` has the object of the event go: a change of its destination, or its own move
/// to exile in place of the event.
fn goes(i: &Value) -> Option<&str> {
    let op = field(args(i), "operation");
    let a = args(op);
    let of = field(a, "objects");
    let itself = kind(i) == Some("Effect")
        && kind(op) == Some("Move")
        && kind(of) == Some("One")
        && kind(args(of)) == Some("EventSubject")
        && plain_exile(field(a, "destination"))
        && field(a, "qualifiers").arr().is_some_and(<[_]>::is_empty);
    if itself {
        return Some("Exile");
    }
    change(i)?.get("SetDestination")?.str()
}

/// "If this would be destroyed, regenerate it" (CR 701.19b, 614.8): the
/// source's own destruction, body one regeneration of the source alone.
fn regenerate_self(x: &Value, e: &Value, ins: &[Value]) -> Option<Repl> {
    let objects = field(e, "objects");
    let [one] = ins else { return None };
    if field(x, "active").str() != Some("Battlefield")
        || e.obj()?.len() != 2
        || field(e, "event").str() != Some("Destroyed")
        || kind(objects) != Some("SameObject")
        || kind(args(objects)) != Some("Source")
        || kind(one) != Some("Effect")
    {
        return None;
    }
    let op = field(args(one), "operation");
    let a = args(op);
    let target = field(a, "objects");
    (kind(op) == Some("CreateRegenerationShields")
        && a.obj().is_some_and(|f| f.len() == 1)
        && kind(target) == Some("One")
        && kind(args(target)) == Some("Source"))
    .then_some(Repl::RegenerateSelf)
}

/// The discard-instead replacement (CR 614.1a, 701.9a, 113.6), active in every
/// zone: the source goes onto its owner's battlefield in place of the
/// graveyard on its own discard by its owner, caused by a spell or ability of
/// their opponents (not the cleanup discard or a cost), body one
/// `SetDestination OwnersBattlefield`. Any other event field or body is `None`.
fn discard_instead(x: &Value, e: &Value, ins: &[Value]) -> Option<Repl> {
    let [one] = ins else { return None };
    if field(e, "card").is_null() {
        return discard_on_top(x, e, one);
    }
    let ok = field(x, "active").str() == Some("Everywhere")
        && e.obj()?.len() == 4
        && kind(field(e, "card")) == Some("SameObject")
        && kind(args(field(e, "card"))) == Some("Source")
        && yours_by_an_opponent(e)
        && change(one)?.get("SetDestination")?.str() == Some("OwnersBattlefield");
    ok.then_some(Repl::SelfDiscardedInstead {
        by: Relation::Opponent,
        to: Destination::BattlefieldYours,
    })
}

/// Whether the discard `e` is one of yours that a spell or ability of an opponent causes, a cost too.
fn yours_by_an_opponent(e: &Value) -> bool {
    let players = field(e, "players");
    let causes = field(e, "causes");
    let opponents = field(args(causes), "args");
    kind(players) == Some("One")
        && kind(args(players)) == Some("AbilityController")
        && kind(causes) == Some("ControlledBy")
        && kind(args(causes)) == Some("OpponentsOf")
        && kind(opponents) == Some("AbilityController")
        && matches!(field(e, "effect_only"), Value::Bool(false))
}

/// Whether a card you discard so goes, once shown, to the top of your library if you wish, and nowhere else (CR 614.1a,
/// 701.20a). A discard that only an effect causes is not told from one that pays a cost.
fn discard_on_top(x: &Value, e: &Value, one: &Value) -> Option<Repl> {
    let may = args(one);
    let [reveal, top] = field(field(may, "body"), "instructions").arr()? else {
        return None;
    };
    let ok = field(x, "active").str() == Some("Battlefield")
        && e.obj()?.len() == 4
        && yours_by_an_opponent(e)
        && kind(one) == Some("Optional")
        && may.obj()?.len() == 2
        && kind(field(may, "decider")) == Some("AbilityController")
        && reveals(reveal, "Discarded")
        && change(top)?.get("SetDestination")?.str() == Some("OwnersLibraryTop");
    ok.then_some(Repl::MayDiscardOnTop {
        by: Relation::Opponent,
    })
}

/// The moves to a graveyard from anywhere (CR 614.1a, 113.6, 401.3), and
/// (sb-run16) from the battlefield ([`dies_instead`]).
fn zone_change(x: &Value, z: &Value, ins: &[Value]) -> Option<Repl> {
    if field(z, "to").str() != Some("Graveyard") || z.obj()?.len() != 3 {
        return None;
    }
    let (objects, uncycled) = but_cycled(field(z, "objects"))?;
    if !field(z, "from").is_null() {
        // Nothing is cycled from the battlefield (CR 702.29a).
        return dies_instead(x, field(z, "from"), objects, ins).filter(|_| !uncycled);
    }
    let any_card_or_token = Filter::AllOf(vec![
        Filter::AnyOf(vec![Filter::Card, Filter::Token]),
        Filter::Any,
    ]);
    match (field(x, "active").str()?, ins) {
        // sb-run16: a card or token going to a graveyard from anywhere is
        // exiled instead (CR 614.1a). Schema 240 spells this
        // `AllOf[AnyOf[IsCard, Token], OwnedBy(All)]`.
        ("Battlefield", [one]) if objects == Filter::Any || objects == any_card_or_token => {
            (goes(one) == Some("Exile")).then_some(Repl::ToGraveyardInstead {
                objects: Filter::Any,
                to: Destination::Exile,
                uncycled: false,
            })
        }
        ("Battlefield", [one]) => {
            let spell_cards = Filter::AllOf(vec![
                Filter::AnyOf(vec![
                    Filter::Type(CardType::Instant),
                    Filter::Type(CardType::Sorcery),
                ]),
                Filter::Any,
                Filter::Not(Box::new(Filter::Token)),
            ]);
            let spell_cards_s240 = Filter::AllOf(vec![
                Filter::AnyOf(vec![
                    Filter::Type(CardType::Instant),
                    Filter::Type(CardType::Sorcery),
                ]),
                Filter::Any,
                Filter::Card,
            ]);
            let opp_off_bf_creature = Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Not(Box::new(Filter::Zone(Zone::Battlefield))),
                Filter::Owner(Relation::Opponent),
            ]);
            let opp_off_bf_creature_s240 = Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Not(Box::new(Filter::Zone(Zone::Battlefield))),
                Filter::Owner(Relation::Opponent),
                Filter::Card,
            ]);
            let norm = if objects == spell_cards || objects == spell_cards_s240 {
                spell_cards
            } else if objects == opp_off_bf_creature || objects == opp_off_bf_creature_s240 {
                opp_off_bf_creature
            } else {
                simplify_filter(objects)
            };
            (goes(one) == Some("Exile")).then_some(Repl::ToGraveyardInstead {
                objects: norm,
                to: Destination::Exile,
                uncycled,
            })
        }
        // CR 614.1a, 113.6: the source itself, wherever it is.
        ("Everywhere", [one]) => (objects == Filter::SameObject(ObjRef::Source)
            && goes(one) == Some("Exile"))
        .then_some(Repl::ToGraveyardInstead {
            objects,
            to: Destination::Exile,
            uncycled: false,
        }),
        ("Battlefield", [reveal, bottom]) => revealed_under((reveal, bottom), objects, uncycled),
        ("Everywhere", [reveal, shuffle]) => (objects == Filter::SameObject(ObjRef::Source)
            && reveals(reveal, "Source")
            && change(shuffle)?.get("SetDestination")?.str() == Some("OwnersLibraryShuffled"))
        .then_some(Repl::SelfToLibraryShuffled { reveal: true }),
        _ => None,
    }
}

/// The objects of `v`, and whether it leaves out a card that was cycled: the one that this move discards
/// to pay for its own cycling, since a card that moves again is a new object (CR 400.7, 702.29a).
fn but_cycled(v: &Value) -> Option<(Filter, bool)> {
    let cycled = |p: &&Value| {
        let of = args(args(p));
        kind(p) == Some("Not")
            && kind(args(p)) == Some("History")
            && field(of, "event").str() == Some("Cycled")
            && field(of, "window").str() == Some("ThisGame")
    };
    let parts = args(v).arr().filter(|_| kind(v) == Some("AllOf"));
    if !parts.is_some_and(|p| p.iter().any(|p| cycled(&p))) {
        return Some((filter::filter(v).ok()?, false));
    }
    let rest = (parts?.iter()).filter(|p| !cycled(p)).map(filter::filter);
    Some((Filter::AllOf(rest.collect::<Result<_, _>>().ok()?), true))
}

/// A card of the filter is revealed and goes on the bottom of its owner's library, from anywhere (CR 701.20a, 401.4).
fn revealed_under(
    (reveal, bottom): (&Value, &Value),
    objects: Filter,
    uncycled: bool,
) -> Option<Repl> {
    let under = change(bottom)?.get("SetDestination")?.str() == Some("OwnersLibraryBottom");
    (reveals(reveal, "EventSubject") && under).then(|| {
        Repl::Revealed(Box::new(Repl::ToGraveyardInstead {
            objects: simplify_filter(objects),
            to: Destination::LibraryBottom,
            uncycled,
        }))
    })
}

/// Drops trivial `Filter::Any` conjuncts and duplicate `AnyOf` arms so general
/// graveyard-replacement filters stay within the compiled clause budget.
fn simplify_filter(f: Filter) -> Filter {
    match f {
        Filter::AllOf(ps) => {
            let mut out = Vec::new();
            for p in ps {
                let p = simplify_filter(p);
                if p != Filter::Any && !out.contains(&p) {
                    out.push(p);
                }
            }
            match out.len() {
                0 => Filter::Any,
                1 => out.pop().unwrap(),
                _ => Filter::AllOf(out),
            }
        }
        Filter::AnyOf(ps) => {
            let mut out = Vec::new();
            for p in ps {
                let p = simplify_filter(p);
                if !out.contains(&p) {
                    out.push(p);
                }
            }
            match out.len() {
                1 => out.pop().unwrap(),
                _ => Filter::AnyOf(out),
            }
        }
        other => other,
    }
}

/// A permanent passing any lowered filter that would die is exiled, returned to its owner's hand or put on an
/// end of their library instead (CR 614.1a, 700.4): a battlefield replacement of a move from the
/// battlefield to a graveyard whose body is one `SetDestination`. Any other `from` or
/// body is `None`; `gx-compile` decides which filters it can name.
fn dies_instead(x: &Value, from: &Value, objects: Filter, ins: &[Value]) -> Option<Repl> {
    let [one] = ins else { return None };
    let to = match goes(one)? {
        "Exile" => Destination::Exile,
        "OwnersHand" => Destination::Hand,
        // CR 401.4: the owner of two that die at one time orders them.
        "OwnersLibraryTop" => Destination::LibraryTop,
        "OwnersLibraryBottom" => Destination::LibraryBottom,
        _ => return None,
    };
    (field(x, "active").str() == Some("Battlefield") && from.str() == Some("Battlefield"))
        .then_some(Repl::DiesInstead { objects, to })
}
