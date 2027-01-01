//! `gx-front::lower::players`: the players lowering family: instructions done for each player, and the players they name (CR 608.2c, 101.4).
//!
//! A `ForEachPlayer` instruction lowers to [`Effect::ForEachPlayer`]: its
//! body, run once at each seat of its player set in turn order from the
//! active player (CR 101.4). The engine's loop takes two seat sets, so a
//! player set reduces to [`Seats::All`] or [`Seats::Opponents`]: `All`,
//! "each opponent" (`OpponentsOf` the controller), "each other player"
//! (`OthersThan` the controller, 102.3: every other seat in a free-for-all
//! game) and a `Union` or `Intersection` of those. Any other set refuses
//! `shape:player set <kind>`, so the count of each is the census's.
//!
//! A set cut down to the players with enough poison is an `Intersection`
//! of one of those sets with one `Matching { binding, condition }`
//! ([`matching`]): the loop over the set with its whole body under an
//! [`Effect::If`] of the condition, the binding the loop's player. The rules
//! find the players once, as the instruction is followed (CR 608.2c, 608.2h);
//! the loop asks at each seat. The two agree because the condition read is a
//! number of poison counters, which no pass changes for a later seat: a body of
//! anything but life, a draw, a mill or an exile to be played refuses. A loop
//! that names its first player (`starting_with`) or runs in a chosen
//! direction is refused: the engine starts at the active seat.
//!
//! One operation done by the players of such a set, or whose amount is a number
//! of the acting player (`Acting`), is the same loop with that operation as its
//! body ([`by_each`]). Where the condition counts what a player controls or owns, or a player
//! did what an earlier loop let them, the set is kept before anyone acts ([`kept`]):
//! `Effect::KeepPlayer` in a first loop, `Cond::Kept` in the second.
//!
//! The loop's player is a [`PlayerRef::Bound`] numbered by the loop's
//! `binding` (608.2c). A player the effect "affected" is refused
//! `shape:affected player`: its referent is not known here. The player a
//! trigger's event names, "that player" (603.2, 603.7c), is
//! [`PlayerRef::EventSubject`]; the compiler reads it from the resolving
//! ability's context and refuses it outside a trigger body, so the same node
//! lowers anywhere a `PlayerRef` is read.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md#set-registers); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

pub(crate) mod chosen;
pub(super) mod dealt;
pub(super) mod quality;
pub(in crate::lower) mod secret;
pub(in crate::lower) mod took;
pub(super) mod vote;
pub(super) mod who;
pub(super) mod willing;
pub(in crate::lower) mod word;

use super::filter::{and, filter, player_ref};
use super::lanes::m1_thisway::with;
use super::total_word::raw;
use super::{Refusal, args, is_false, kind, shape};
use crate::json::Value;
use gx_ir::arith::Expr;
use gx_ir::effect::{Counter, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::library::Library;
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::{Cmp, Value as Num};

/// The loops of a `ForEachPlayer` `i` over the players of a `Matching` that no single loop asks
/// each in turn ([`for_each`]): the players are found once, before the first of them acts
/// (CR 608.2c, 608.2h), and a second loop acts for them ([`kept_loops`]).
pub(super) fn found_first(i: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    let a = raw(i, "args").filter(|_| raw_kind(i) == Some("ForEachPlayer"))?;
    let n = binding_of(raw(a, "players")?)?;
    let asked = |a| Some(for_each(a)).filter(|r| *r != Err(shape("player set Matching")));
    if crate::fields::attempt(|| asked(a)).is_some() {
        return None;
    }
    let set = a.get("players")?;
    let (outer, m) = matching(set).map_or((None, args(set)), |(o, m)| (Some(o), m));
    let its = |v: &Value| v.get("binding").and_then(Value::int) == Some(n);
    let plain =
        a.get("starting_with").is_none_or(Value::is_null) && is_false(a.get("in_chosen_direction"));
    let own = |c: &&Value| only_bound(c, n);
    let one = m.get("condition").and_then(secret::of_one);
    let Some(c) =
        (one.as_ref().or(m.get("condition")).filter(own)).filter(|_| plain && its(a) && its(m))
    else {
        return Some(Err(shape("player set Matching")));
    };
    let body = super::ability::body(a.get("body"), Vec::new()).map(|b| b.effects);
    // Those an earlier loop of the body kept are found already ([`took`]).
    let earlier = kind(c) == Some("KeptPlayer");
    Some(body.and_then(|body| kept_loops(body, (outer, n), (false, c), earlier)))
}

/// "Flip a coin for each opponent. For each flip you win ..., for each flip you lose ...": all the
/// coins are flipped, then the winning flips have their effect and then the losing ones, each
/// effect for all its players (CR 608.2c, 705.2). Any other effect `e` as it is.
pub(super) fn flipped_first(e: Effect) -> Vec<Effect> {
    flips(&e).unwrap_or_else(|| vec![e])
}

/// The loops of [`flipped_first`].
fn flips(e: &Effect) -> Option<Vec<Effect>> {
    let Effect::ForEachPlayer(x) = e else {
        return None;
    };
    let me = PlayerRef::Bound(x.binding);
    // Wrong lowering (scenario mutant): each flip has its effect before the next one.
    if crate::toggle::on("each-flip-acts-before-the-next") {
        return None;
    }
    let [
        Effect::If {
            cond,
            then,
            otherwise,
        },
    ] = &x.body[..]
    else {
        return None;
    };
    let flip = |c: &Cond| matches!(c, Cond::FlipWon | Cond::FlipWonBy(_));
    if !(flip(cond) || matches!(cond, Cond::Not(c) if flip(c))) {
        return None;
    }
    let each = |cond: Cond, then: &[Effect]| {
        let when = Effect::If {
            cond,
            then: then.to_vec(),
            otherwise: Vec::new(),
        };
        Effect::ForEachPlayer(Box::new(ForEach {
            body: vec![when],
            ..(**x).clone()
        }))
    };
    let mut out = vec![each(cond.clone(), &[Effect::KeepPlayer(me)])];
    for (kept, act) in [
        (Cond::Kept(me), then),
        (Cond::Not(Box::new(Cond::Kept(me))), otherwise),
    ] {
        if !act.is_empty() {
            out.push(each(kept, act));
        }
    }
    Some(out)
}

/// The effect a body instruction `i` of kind `ForEachPlayer` lowers to, or `None` for today's `Instruction::<kind>` refusal (`super::flow::instruction`).
pub fn instruction(i: &Value) -> Option<Result<Effect, Refusal>> {
    (kind(i) == Some("ForEachPlayer")).then(|| for_each(args(i)))
}

/// The player a `PlayerRef` `p` that no other arm takes lowers to (a bound,
/// affected or event-subject player), or `None` for today's `PlayerRef::`
/// refusal (`super::filter::player_ref`).
pub fn player(p: &Value) -> Option<Result<PlayerRef, Refusal>> {
    match kind(p) {
        Some("Bound") => Some(binding(args(p)).map(PlayerRef::Bound)),
        Some("Affected") => Some(Err(shape("affected player"))),
        // CR 701.30b: the player the controller clashed with, known in the two blocks of the clash alone.
        Some("ClashOpponent") => Some(Ok(PlayerRef::Bound(gx_ir::effect::CLASHED))),
        // CR 102.1: the active player, read when the instruction is followed.
        Some("Active") => Some(Ok(PlayerRef::ActivePlayer)),
        // CR 506.2: in the combat phase the active player is the attacking one, whoever is attacked.
        Some("AttackingPlayer") => Some(Ok(if crate::toggle::on("attacking-player-is-you") {
            PlayerRef::You
        } else {
            PlayerRef::ActivePlayer
        })),
        // CR 508.3e, 508.1: "that attacking player" of "whenever a player attacks
        // [a player]" is the active player, and the other one, the player attacked, is the
        // one the pending trigger carries.
        Some("EventSubject") if super::evsubj::attacker_named() => {
            Some(Ok(PlayerRef::ActivePlayer))
        }
        // Wrong lowering (scenario mutant): the attacking player again.
        Some("EventOtherPlayer") if super::evsubj::attacker_named() => Some(Ok(
            if crate::toggle::on("attacked-player-is-the-attacker") {
                PlayerRef::ActivePlayer
            } else {
                PlayerRef::EventSubject
            },
        )),
        // CR 508.3b, 303.4: "that player" of "whenever enchanted player is attacked"
        // is the attacked player, the one the source is attached to.
        Some("EventSubject") if super::evsubj::enchanted_attacked() => {
            Some(Ok(PlayerRef::EnchantedBy(ObjRef::Source)))
        }
        // CR 508.1, 509.1h: "that player" of a batch of unblocked attackers is
        // the attackers' controller, the active player.
        Some("EventSubject") if super::atkdef::reads_attacking_player() => {
            Some(Ok(if crate::toggle::on("unblocked-batch-player-is-you") {
                PlayerRef::You
            } else {
                PlayerRef::ActivePlayer
            }))
        }
        Some("EventSubject") if super::atkdef::reads_turn_player() => {
            Some(Ok(PlayerRef::ActivePlayer))
        }
        // CR 109.5, 603.2: damage "to you" names one player more, the one who controls its source;
        // the release writes both the same way, and the engine's event player is the damaged one.
        Some("EventSubject") if super::dmgtrig::to_you() => {
            Some(Err(shape("damage trigger names its player")))
        }
        Some("EventSubject") => Some(Ok(PlayerRef::EventSubject)),
        // CR 115.4, 608.2h: "that player or that permanent's controller" for a
        // target slot; `gx-compile` emits `prop::PLAYER_OR_CONTROLLER` when the
        // target can name a player.
        Some("PlayerOrControllerOf") => Some(player_or_controller(args(p))),
        // CR 506.2, 508.5.
        Some("DefendingPlayerOf") => attacker(args(p)).map(|o| Ok(PlayerRef::DefendingPlayerOf(o))),
        // CR 303.4, 701.3a: "enchanted player", the player the source Aura is
        // attached to. Other objects than the source keep their refusal.
        Some("EnchantedBy") if kind(args(p)) == Some("Source") => {
            Some(Ok(PlayerRef::EnchantedBy(ObjRef::Source)))
        }
        _ => None,
    }
}

/// The attacking creature `o` whose defending player is read (CR 508.5): the source, in the body of the
/// trigger of its own attack (whose stack object keeps the seat once the source leaves combat); the one
/// that a trigger on one attack, or on an attack on players, is about; the one that dealt the damage, in a
/// body about the creature it was dealt to; or the one that a loop is at, as each has its own (CR 508.5a). `None` for any other
/// object or body, which keeps its refusal.
fn attacker(o: &Value) -> Option<ObjRef> {
    match kind(o) {
        Some("Source") if super::evsubj::source_attacks() => Some(ObjRef::Source),
        Some("EventSubject")
            if super::evsubj::attacker_event() || super::evsubj::batch_attack_players() =>
        {
            Some(ObjRef::EventSubject)
        }
        Some("Damage") => super::dmgtrig::dealer(args(o)),
        _ => super::each_object::bound(o),
    }
}

/// A `PlayerNumber` of arguments `a` that counts objects, as the count of
/// them: a player's hand (CR 402), or the permanents a player controls that
/// match a filter (CR 110.2). `None` for any other number.
pub fn object_count(a: &Value) -> Option<Result<Num, Refusal>> {
    let number = a.get("number")?;
    let p = a.get("player").unwrap_or(&Value::Null);
    let set = if number.str() == Some("CardsInHand") {
        player_ref(p).map(|p| ObjSet::Zone {
            zone: Zone::Hand,
            players: Some(PlayerSet::One(p)),
            filter: Filter::Any,
        })
    } else {
        controlled(number.get("Permanents")?, p).map(|filter| ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        })
    };
    Some(set.map(|s| Num::Count(Box::new(s))))
}

/// The permanents that are `what` and that `p` controls, the second lowered as the `ControlledBy`
/// filter the card would write, so a player no relation names refuses there.
fn controlled(what: &Value, p: &Value) -> Result<Filter, Refusal> {
    let node = |kind: &str, args: Value| {
        Value::Obj(vec![
            ("kind".into(), Value::Str(kind.into())),
            ("args".into(), args),
        ])
    };
    let by = node("ControlledBy", node("One", p.clone()));
    let since = crate::fields::mark();
    let mine = filter(&by)?;
    crate::fields::read_rewritten(since, p, args(args(&by)));
    Ok(and(and(Filter::Permanent, filter(what)?), mine))
}

/// A loop's binding number.
pub(super) fn binding(v: &Value) -> Result<u8, Refusal> {
    v.int()
        .and_then(|n| u8::try_from(n).ok())
        .ok_or_else(|| shape("for each binding"))
}

fn player_or_controller(v: &Value) -> Result<PlayerRef, Refusal> {
    match kind(v) {
        Some("Targets") => args(v)
            .int()
            .and_then(|s| u8::try_from(s).ok())
            .map(|s| PlayerRef::ControllerOf(ObjRef::Target(s)))
            .ok_or_else(|| shape("player or controller of")),
        Some("Target") => {
            super::filter::target_index(args(v)).map(|s| PlayerRef::ControllerOf(ObjRef::Target(s)))
        }
        _ => Err(shape("player or controller of")),
    }
}

/// A `ForEachPlayer`'s arguments `a` (CR 608.2c, 101.4).
fn for_each(a: &Value) -> Result<Effect, Refusal> {
    // CR 613.1b, 108.3: every player gains control of the objects they own.
    if let Some(r) = super::owners::regain(a) {
        return r;
    }
    let set = a.get("players").unwrap_or(&Value::Null);
    let (seats, only) = match matching(set) {
        Some((outer, m)) => (
            seats(outer)?,
            Some(
                poisoned(m, a)
                    .or_else(|e| attacking(m, a).ok_or(e))
                    .or_else(|e| moved_by(m, a).map_err(|_| e))?,
            ),
        ),
        // CR 608.2c: "its controller", the players who controlled a moved object.
        None if kind(set) == Some("Matching") => (Seats::All, Some(moved_by(args(set), a)?)),
        None => match others(set, a)? {
            Some(only) => (Seats::All, Some(only)),
            None => (seats(set)?, None),
        },
    };
    let counts = |c: &Cond| matches!(c, Cond::Compare(Num::Count(_), ..));
    let moved = match &only {
        Some(Cond::Not(c)) => counts(c),
        Some(c) => counts(c),
        None => false,
    };
    let (seats, bound) = in_order(seats, a)?;
    let mut body = super::ability::body(a.get("body"), Vec::new())?.effects;
    if let Some(cond) = only {
        let keeps = |e: &Effect| match cond {
            Cond::AttacksEnchanted(_) => keeps_combat(e),
            // Who the event's player is changes with nothing.
            Cond::Not(ref x) if matches!(**x, Cond::SamePlayer(..)) => true,
            _ => keeps_poison(e),
        };
        if !moved && !body.iter().all(keeps) {
            return Err(shape("player set Matching"));
        }
        // The wrong lowering (`matching-players-ignored`) visits every one.
        if !crate::toggle::on("matching-players-ignored") {
            body = vec![Effect::If {
                cond,
                then: body,
                otherwise: Vec::new(),
            }];
        }
    }
    Ok(Effect::ForEachPlayer(Box::new(ForEach {
        binding: bound,
        seats,
        body,
    })))
}

/// "Each other player" than the event's player, or "each of that player's opponents" (CR 102.3: in a
/// free-for-all game every other player), as what is asked of each player of the loop `a`; `None`
/// for any other `set`.
fn others(set: &Value, a: &Value) -> Result<Option<Cond>, Refusal> {
    let of = matches!(kind(set), Some("OpponentsOf" | "OthersThan")).then(|| args(set));
    let Some(of) = of.filter(|p| kind(p) == Some("EventSubject")) else {
        return Ok(None);
    };
    let me = PlayerRef::Bound(binding(a.get("binding").unwrap_or(&Value::Null))?);
    Ok(Some(Cond::Not(Box::new(Cond::SamePlayer(
        me,
        player_ref(of)?,
    )))))
}

/// The seats of the loop `a` over every one of a set, and the number its body names the player by.
/// `None` for a set only some of whose players the loop visits.
pub(crate) fn plain_loop(a: &Value) -> Option<(Seats, u8)> {
    let set = seats(a.get("players")?).ok()?;
    in_order(set, a).ok()
}

/// `seats` in the order the loop `a` visits them, and its binding. CR 701.38a: "starting with you" is
/// a set of its own; no other first player is lowered.
fn in_order(seats: Seats, a: &Value) -> Result<(Seats, u8), Refusal> {
    let seats = match a.get("starting_with") {
        None | Some(Value::Null) => seats,
        Some(x) if kind(x) == Some("AbilityController") && seats == Seats::All => {
            match a.get(vote::VOTERS) {
                Some(_) => Seats::Voters,
                None => Seats::AllFromYou,
            }
        }
        Some(x)
            if kind(x) == Some("Seat")
                && seats == Seats::Opponents
                && kind(args(x).get("of").unwrap_or(&Value::Null)) == Some("AbilityController")
                && args(x).get("side").and_then(Value::str) == Some("Next") =>
        {
            if crate::toggle::on("starting-seat-is-controller") {
                Seats::AllFromYou
            } else {
                Seats::OpponentsFromYou
            }
        }
        _ => return Err(shape("for each starting player")),
    };
    if matches!(a.get("in_chosen_direction"), Some(Value::Bool(true))) {
        return Err(shape("for each direction"));
    }
    Ok((seats, binding(a.get("binding").unwrap_or(&Value::Null))?))
}

/// The set and the `Matching` of an `Intersection` of one set with one
/// `Matching`, in either order; `None` for any other set.
fn matching(set: &Value) -> Option<(&Value, &Value)> {
    let is = |v: &Value| kind(v) == Some("Matching");
    let [a, b] = args(set)
        .arr()
        .filter(|_| kind(set) == Some("Intersection"))?
    else {
        return None;
    };
    match (is(a), is(b)) {
        (true, false) => Some((b, args(a))),
        (false, true) => Some((a, args(b))),
        // "Each opponent" cut down to the opponents who did not is one set, named twice.
        (false, false) => matching(b)
            .filter(|(outer, _)| *outer == a)
            .inspect(|_| crate::fields::read(a)),
        _ => None,
    }
}

/// The condition of a `Matching` `m` of the loop `a`: the poison counters of the
/// loop's player compared with a constant (CR 122.1f); any other keeps the
/// refusal by kind.
fn poisoned(m: &Value, a: &Value) -> Result<Cond, Refusal> {
    let deny = || shape("player set Matching");
    let bound = binding(a.get("binding").unwrap_or(&Value::Null))?;
    if binding(m.get("binding").unwrap_or(&Value::Null))? != bound {
        return Err(deny());
    }
    let c = m.get("condition").ok_or_else(deny)?;
    if kind(c) != Some("Compare") {
        return Err(deny());
    }
    match super::flow::condition(c).map_err(|_| deny())? {
        Cond::Compare(Num::Expr(x), by, Num::Fixed(n))
            if *x
                == Expr::PlayerCounters(
                    Counter::Poison,
                    PlayerSet::One(PlayerRef::Bound(bound)),
                ) =>
        {
            Ok(Cond::Compare(Num::Expr(x), by, Num::Fixed(n)))
        }
        _ => Err(deny()),
    }
}

/// "Each opponent attacking that player" of a Curse's "whenever enchanted
/// player is attacked" (CR 508.1b, 303.4, 603.2): a `Matching` whose condition
/// is the loop's player attacking the event's player. In any other body, or for
/// any other shape, `None` keeps the refusal.
fn attacking(m: &Value, a: &Value) -> Option<Cond> {
    let bound = binding(a.get("binding")?).ok()?;
    let c = m.get("condition")?;
    let (att, def) = (args(c).get("attacker")?, args(c).get("defender")?);
    (super::evsubj::enchanted_attacked()
        && binding(m.get("binding")?).ok()? == bound
        && kind(c) == Some("PlayerAttacks")
        && kind(att) == Some("Bound")
        && binding(args(att)).ok()? == bound
        && kind(def) == Some("EventSubject"))
    .then_some(Cond::AttacksEnchanted(PlayerRef::Bound(bound)))
}

/// `v` with every member equal to `from` replaced by `to`.
fn swap(v: &Value, from: &Value, to: &Value) -> Value {
    match v {
        _ if v == from => to.clone(),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| swap(x, from, to)).collect()),
        Value::Obj(kv) => Value::Obj(
            kv.iter()
                .map(|(k, x)| (k.clone(), swap(x, from, to)))
                .collect(),
        ),
        _ => v.clone(),
    }
}

/// The operations [`by_each`] takes: each is done by one player to that player alone, so its
/// players do it one after the other or at once with the same result.
const BY_EACH: [&str; 4] = ["Draw", "GainLife", "LoseLife", "Mill"];

/// The words for a player or players other than the one acting. An amount that holds one may
/// read what an earlier player of the loop already changed, but every amount is found once,
/// before anyone acts (CR 608.2h), so [`by_each`] leaves it refused.
const OTHERS: [&str; 9] = [
    "AbilityController",
    "Active",
    "All",
    "AmongPlayers",
    "Bound",
    "EventSubject",
    "OpponentsOf",
    "OthersThan",
    "Target",
];

/// An operation done by each player of a set only a loop can visit (a `Matching`), or
/// whose amount is a number of the acting player (`Acting`), as the loop it stands for: over
/// the set, with the operation done to the loop's player as its body (CR 608.2c, 608.2h).
/// `None` for any other operation, which keeps its refusal.
pub fn by_each(op: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    let name = raw(op, "kind")?.str()?;
    let a = raw(op, "args")?;
    if let Some(r) = kept(op, name, a) {
        return Some(r);
    }
    let set = raw(a, "players")?;
    let own = BY_EACH.contains(&name)
        && raw(a, "amount").is_some_and(|n| !OTHERS.iter().any(|k| holds(n, k)));
    let acting = own
        && matches!(raw_kind(set), Some("All" | "OpponentsOf" | "OthersThan"))
        && raw(a, "amount").is_some_and(|n| holds(n, "Acting"));
    let n = match binding_of(set) {
        Some(n) => n,
        None if acting => 0,
        None => return None,
    };
    let node = |k: &str, args: Value| {
        Value::Obj(vec![
            ("kind".into(), Value::Str(k.into())),
            ("args".into(), args),
        ])
    };
    let bound = node("Bound", Value::Int(n));
    let mut one = swap(op, set, &node("One", bound.clone()));
    if acting {
        // The wrong lowering reads the controller's number for every player.
        let whose = if crate::toggle::on("acting-player-is-you") {
            Value::Obj(vec![(
                "kind".into(),
                Value::Str("AbilityController".into()),
            )])
        } else {
            bound
        };
        let word = Value::Obj(vec![("kind".into(), Value::Str("Acting".into()))]);
        one = swap(&one, &word, &whose);
    }
    let inst = node(
        "Effect",
        Value::Obj(vec![("operation".into(), one.clone())]),
    );
    let body = Value::Obj(vec![("instructions".into(), Value::Arr(vec![inst]))]);
    let each = Value::Obj(vec![
        ("binding".into(), Value::Int(n)),
        ("body".into(), body),
        ("in_chosen_direction".into(), Value::Bool(false)),
        ("players".into(), set.clone()),
        ("starting_with".into(), Value::Null),
    ]);
    let since = crate::fields::mark();
    if !acting {
        let m = matching(set).map_or_else(|| args(set), |(_, m)| m);
        attacking(m, &each)
            .or_else(|| moved_by(m, &each).ok())
            .or_else(|| own.then(|| poisoned(m, &each).ok()).flatten())?;
    }
    Some(for_each(&each).map(|e| {
        crate::fields::read_rewritten(since, op, &one);
        vec![e]
    }))
}

/// "The exiled card's owner" does `op` (of the player who acts): with several cards exiled, each player who
/// owns one or more of them, once (CR 607.3, 101.4). A loop over the players that asks each whether they own
/// one. `None` when `who` is anybody else.
pub(super) fn each_owner(
    who: &Value,
    op: impl Fn(Value) -> Value,
) -> Option<Result<Effect, Refusal>> {
    let node = |k: &str, args: Value| {
        Value::Obj(vec![
            ("kind".into(), Value::Str(k.into())),
            ("args".into(), args),
        ])
    };
    let owner = Some(raw(who, "args")?)
        .filter(|o| raw_kind(who) == Some("One") && raw_kind(o) == Some("OwnerOf"))?;
    let set = super::filter::the_exiled(&node("One", raw(owner, "args")?.clone()))?.clone();
    let zone = raw(&set, "args")?;
    let me = node("One", node("Bound", Value::Int(0)));
    let mine = node(
        "AllOf",
        Value::Arr(vec![
            raw(zone, "filter")?.clone(),
            node("OwnedBy", me.clone()),
        ]),
    );
    let set = node("Zone", with(zone, "filter", mine));
    let one = node("Constant", Value::Int(1));
    let test = Value::Obj(vec![
        ("comparison".into(), Value::Str("GreaterOrEqual".into())),
        ("value".into(), one),
    ]);
    let condition = Value::Obj(vec![
        ("left".into(), node("CountObjects", set)),
        ("test".into(), node("Compare", test)),
    ]);
    let instructions = |i: Value| Value::Obj(vec![("instructions".into(), Value::Arr(vec![i]))]);
    let act = node("Effect", Value::Obj(vec![("operation".into(), op(me))]));
    let when = Value::Obj(vec![
        ("condition".into(), node("Compare", condition)),
        (
            "otherwise".into(),
            Value::Obj(vec![("instructions".into(), Value::Arr(Vec::new()))]),
        ),
        ("then".into(), instructions(act)),
    ]);
    let each = Value::Obj(vec![
        ("binding".into(), Value::Int(0)),
        ("body".into(), instructions(node("If", when))),
        ("in_chosen_direction".into(), Value::Bool(false)),
        (
            "players".into(),
            Value::Obj(vec![("kind".into(), Value::Str("All".into()))]),
        ),
        ("starting_with".into(), Value::Null),
    ]);
    Some(for_each(&each).inspect(|_| crate::fields::read(who)))
}

/// The operations [`kept`] takes: each acts for one player of the set and changes nothing the
/// others' part of it reads.
const BY_KEPT: [&str; 11] = [
    "CreateContinuousEffect",
    "CreateTokens",
    "DealDamage",
    "Discard",
    "Draw",
    "GainLife",
    "LoseLife",
    "Mill",
    "Sacrifice",
    "ShownTops",
    "Shuffle",
];

/// An operation done by, or to, the players of a `Matching` that is found once, before any of
/// them acts (CR 608.2c, 608.2h): a loop that keeps each player the condition holds for, and
/// a loop that acts for the kept ones. A `KeptPlayer` condition is a set an earlier loop of
/// the body kept (`super::players::took`), so only the second loop is written.
fn kept(op: &Value, name: &str, a: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    if name == "DealDamage"
        && let Some(r) = damage_union(op, a)
    {
        return Some(r);
    }
    let set = match raw(a, "recipients") {
        Some(to) if name == "DealDamage" && raw_kind(to) == Some("Players") => raw(to, "args")?,
        // A rule about the players for a time ("they can't gain life"), or about permanents controlled by kept players.
        _ if name == "CreateContinuousEffect" => raw(raw(a, "affected")?, "Players")
            .or_else(|| controlled_by_kept(raw(a, "affected")?))?,
        _ => raw(a, "players")?,
    };
    let (also, outer, m) = match matching_raw(set) {
        Some((outer, m)) => (None, outer, m),
        None => {
            let (p, o, m) = union_with_matching(set)?;
            (Some(p), o, m)
        }
    };
    let n = raw(m, "binding")?.int()?;
    let one = secret::of_one(raw(m, "condition")?);
    let mut c = one.as_ref().or(raw(m, "condition"))?;
    let not = raw_kind(c) == Some("Not");
    if not {
        c = raw(c, "args")?;
    }
    let earlier = raw_kind(c) == Some("KeptPlayer");
    let node = |k: &str, args: Value| {
        Value::Obj(vec![
            ("kind".into(), Value::Str(k.into())),
            ("args".into(), args),
        ])
    };
    // A number of poison counters is asked of each player as the one loop comes to them
    // ([`poisoned`]): what each then does changes nobody's.
    let one_pass = BY_EACH.contains(&name) && holds(c, "CountCounters");
    let one = swap(op, set, &node("One", node("Bound", Value::Int(n))));
    let still = |x: &Value| name != "CreateTokens" && still(x);
    let amounts = ["amount", "tokens", "entry", "additional", "choose"];
    if !BY_KEPT.contains(&name)
        || !(earlier || !one_pass && found_first_of(c, n))
        || amounts.iter().filter_map(|k| raw(a, k)).any(|x| {
            !secret::is_settled(x)
                && OTHERS.iter().any(|k| {
                    holds(x, k) && !(matches!(*k, "AbilityController" | "EventSubject") && still(x))
                })
        })
    {
        return None;
    }
    let since = crate::fields::mark();
    Some(
        super::ability::effects_of(&one)
            .and_then(|act| kept_loops_with(act, (also, outer, n), (not, c), earlier))
            .inspect(|_| {
                crate::fields::read_rewritten(since, op, &one);
                let mine = [raw(m, "binding"), raw(m, "condition"), also];
                [Some(set)]
                    .into_iter()
                    .chain(mine)
                    .flatten()
                    .for_each(crate::fields::read);
            }),
    )
}

/// The `ControlledBy(Matching(KeptPlayer))` player set inside an `Objects` continuous effect filter.
fn controlled_by_kept(affected: &Value) -> Option<&Value> {
    fn find(v: &Value) -> Option<&Value> {
        if raw_kind(v) == Some("ControlledBy") {
            let s = raw(v, "args")?;
            let (_, m) = matching_raw(s)?;
            if raw_kind(raw(m, "condition")?) == Some("KeptPlayer") {
                return Some(s);
            }
        }
        match v {
            Value::Arr(xs) => xs.iter().find_map(find),
            Value::Obj(kv) => kv.iter().find_map(|(_, x)| find(x)),
            _ => None,
        }
    }
    find(raw(affected, "Objects")?)
}

/// `Union([One(p), Matching(...)])` in either order: the extra player `p`, any outer set, and the `Matching` args.
fn union_with_matching(set: &Value) -> Option<(&Value, Option<&Value>, &Value)> {
    let Value::Arr(xs) = raw(set, "args").filter(|_| raw_kind(set) == Some("Union"))? else {
        return None;
    };
    let [a, b] = &xs[..] else { return None };
    match (raw_kind(a) == Some("One"), raw_kind(b) == Some("One")) {
        (true, false) => matching_raw(b).map(|(o, m)| (raw(a, "args").unwrap(), o, m)),
        (false, true) => matching_raw(a).map(|(o, m)| (raw(b, "args").unwrap(), o, m)),
        _ => None,
    }
}

/// `DealDamage` to a `Union` containing one `Players(Matching(...))` arm alongside object arms
/// (CR 608.2c, 608.2f, 608.2h): the matching players are kept before any damage is dealt, then
/// all object arms and the kept players are dealt damage in one simultaneous batch.
fn damage_union(op: &Value, a: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    let to = raw(a, "recipients")?;
    let Value::Arr(arms) = raw(to, "args").filter(|_| raw_kind(to) == Some("Union"))? else {
        return None;
    };
    if raw_kind(raw(a, "source")?) != Some("Source")
        || is_false(raw(a, "preventable"))
        || !raw(a, "rider").is_none_or(Value::is_null)
    {
        return None;
    }
    let idx = arms.iter().position(|x| {
        raw_kind(x) == Some("Players") && raw(x, "args").and_then(matching_raw).is_some()
    })?;
    let set = raw(&arms[idx], "args")?;
    let (outer, m) = matching_raw(set)?;
    let n = raw(m, "binding")?.int()?;
    let c = raw(m, "condition")?;
    let rest: Vec<Value> = arms
        .iter()
        .enumerate()
        .filter(|&(j, _)| j != idx)
        .map(|(_, x)| x.clone())
        .collect();
    if rest.is_empty() || !found_first_of(c, n) {
        return None;
    }
    let node = |k: &str, args: Value| {
        Value::Obj(vec![
            ("kind".into(), Value::Str(k.into())),
            ("args".into(), args),
        ])
    };
    let rest_to = if rest.len() == 1 {
        rest.into_iter().next().unwrap()
    } else {
        node("Union", Value::Arr(rest))
    };
    let objs_op = swap(op, to, &rest_to);
    let player_op = swap(
        op,
        to,
        &node("Players", node("One", node("Bound", Value::Int(n)))),
    );
    let since = crate::fields::mark();
    Some(
        damage_union_effects(&objs_op, &player_op, (outer, n, c)).inspect(|_| {
            crate::fields::read_rewritten(since, op, &objs_op);
            crate::fields::read_rewritten(since, op, &player_op);
            [Some(to), Some(set), raw(m, "binding"), raw(m, "condition")]
                .into_iter()
                .flatten()
                .for_each(crate::fields::read);
        }),
    )
}

/// Lowers [`damage_union`]: keep matching players first, then damage objects and kept players in one batch.
fn damage_union_effects(
    objs_op: &Value,
    player_op: &Value,
    (outer, n, c): (Option<&Value>, i64, &Value),
) -> Result<Vec<Effect>, Refusal> {
    let binding = binding(&Value::Int(n))?;
    let seats = outer.map_or(Ok(Seats::All), seats)?;
    let me = PlayerRef::Bound(binding);
    let keep = Effect::ForEachPlayer(Box::new(ForEach {
        binding,
        seats,
        body: vec![Effect::If {
            cond: super::flow::condition(c)?,
            then: vec![Effect::KeepPlayer(me)],
            otherwise: Vec::new(),
        }],
    }));
    let mut batch_arms = super::ability::effects_of(objs_op)?;
    let deal_one = super::ability::effects_of(player_op)?;
    // Wrong lowering (`matching-players-ignored`): damages every player, not only matching ones.
    let body = if crate::toggle::on("matching-players-ignored") {
        deal_one
    } else {
        vec![Effect::If {
            cond: Cond::Kept(me),
            then: deal_one,
            otherwise: Vec::new(),
        }]
    };
    batch_arms.push(Effect::ForEachPlayer(Box::new(ForEach {
        binding,
        seats,
        body,
    })));
    let mut out = vec![keep];
    out.extend(super::ability::unions::batch(batch_arms));
    Ok(out)
}

/// Whether the amount `x` counts permanents only, which none of [`BY_KEPT`] but a token
/// changes for the next player: it is the same number for each of them.
pub(super) fn still(x: &Value) -> bool {
    holds_word(x, "Permanent") && !["Card", "Spell"].iter().any(|k| holds_word(x, k))
}

/// Whether some member of `v` is the word `w`, read without a mark.
pub(super) fn holds_word(v: &Value, w: &str) -> bool {
    match v {
        Value::Str(s) => s == w,
        Value::Arr(xs) => xs.iter().any(|x| holds_word(x, w)),
        Value::Obj(kv) => kv.iter().any(|(_, x)| holds_word(x, w)),
        _ => false,
    }
}

/// The loops of [`kept`] and [`found_first`]: `act` is what the loop's player does.
fn kept_loops(
    act: Vec<Effect>,
    (outer, n): (Option<&Value>, i64),
    (not, c): (bool, &Value),
    earlier: bool,
) -> Result<Vec<Effect>, Refusal> {
    kept_loops_with(act, (None, outer, n), (not, c), earlier)
}

/// [`kept_loops`] with an optional extra player (`also`, from `Union[One(p), Matching(..)]`).
fn kept_loops_with(
    act: Vec<Effect>,
    (also, outer, n): (Option<&Value>, Option<&Value>, i64),
    (not, c): (bool, &Value),
    earlier: bool,
) -> Result<Vec<Effect>, Refusal> {
    let binding = binding(&Value::Int(n))?;
    let seats = outer.map_or(Ok(Seats::All), seats)?;
    let me = PlayerRef::Bound(binding);
    let each = |cond: Cond, then: Vec<Effect>| {
        let when = Effect::If {
            cond,
            then,
            otherwise: Vec::new(),
        };
        Effect::ForEachPlayer(Box::new(ForEach {
            binding,
            seats,
            body: vec![when],
        }))
    };
    let is = |cond: Cond, not: bool| if not { Cond::Not(Box::new(cond)) } else { cond };
    let found = is(super::flow::condition(c)?, not);
    let cond = match also {
        Some(p) => Cond::Any(vec![Cond::SamePlayer(me, player_ref(p)?), found]),
        None => found,
    };
    // Wrong lowering (`matching-players-ignored`): acts for every player, not only matching ones.
    if crate::toggle::on("matching-players-ignored") {
        return Ok(vec![Effect::ForEachPlayer(Box::new(ForEach {
            binding,
            seats,
            body: act,
        }))]);
    }
    // What was chosen is settled with the last answer, or the reveal: nothing the loop does changes who is one of them.
    if earlier || secret::is_settled_test(c) {
        let act = if earlier && also.is_some() {
            shuffle_if_searched(act)
        } else {
            act
        };
        return Ok(vec![each(cond, act)]);
    }
    Ok(vec![
        each(cond, vec![Effect::KeepPlayer(me)]),
        each(Cond::Kept(me), act),
    ])
}

/// Turns a `Shuffle` over `Union(One(You), Kept)` into `ShuffleIfSearched` so a player barred from
/// searching does not shuffle (CR 101.2, 701.23a, 701.24a).
fn shuffle_if_searched(mut act: Vec<Effect>) -> Vec<Effect> {
    if let [Effect::Library(lib)] = act.as_mut_slice()
        && let gx_ir::library::Library::Shuffle(ps) = **lib
    {
        **lib = gx_ir::library::Library::ShuffleIfSearched(ps);
    }
    act
}

/// Whether the condition `c` asks something of the player `n` that one player can be asked, before
/// any of them acts (CR 608.2h).
fn found_first_of(c: &Value, n: i64) -> bool {
    let asked = || super::flow::condition(c).ok().map(|_| ());
    holds(c, "Bound") && only_bound(c, n) && crate::fields::attempt(asked).is_some()
}

/// Whether every loop's player `v` names is that of the binding `n`.
fn only_bound(v: &Value, n: i64) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().all(|x| only_bound(x, n)),
        Value::Obj(_) if raw_kind(v) == Some("Bound") => {
            raw(v, "args").and_then(Value::int) == Some(n)
        }
        Value::Obj(kv) => kv.iter().all(|(_, x)| only_bound(x, n)),
        _ => true,
    }
}

/// [`matching`] of a set read without a mark; the outer set is `None` for a bare `Matching`.
fn matching_raw(set: &Value) -> Option<(Option<&Value>, &Value)> {
    let is = |v: &Value| raw_kind(v) == Some("Matching");
    if is(set) {
        return Some((None, raw(set, "args")?));
    }
    let Value::Arr(xs) = raw(set, "args").filter(|_| raw_kind(set) == Some("Intersection"))? else {
        return None;
    };
    match &xs[..] {
        [m, o] | [o, m] if is(m) && !is(o) => Some((Some(o), raw(m, "args")?)),
        // "Each opponent who can't", of each player or each opponent: the loop's players again.
        [o, inner] => matching_raw(inner)
            .filter(|(of, _)| of.is_none_or(|of| of == o || raw_kind(of) == Some("All")))
            .map(|(_, m)| (Some(o), m)),
        _ => None,
    }
}

/// The kind of a node, read without a mark.
fn raw_kind(v: &Value) -> Option<&str> {
    raw(v, "kind")?.str()
}

/// The binding of the one `Matching` a set is, or is an intersection with.
fn binding_of(set: &Value) -> Option<i64> {
    match (raw_kind(set)?, raw(set, "args")?) {
        ("Matching", m) => raw(m, "binding")?.int(),
        ("Intersection", Value::Arr(xs)) => xs.iter().find_map(binding_of),
        _ => None,
    }
}

/// Whether some node of `v` has the kind `k`, read without a mark.
pub(super) fn holds(v: &Value, k: &str) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(|x| holds(x, k)),
        Value::Obj(kv) => raw_kind(v) == Some(k) || kv.iter().any(|(_, x)| holds(x, k)),
        _ => false,
    }
}

/// Whether `e` leaves every creature attacking as it was: life, a draw, a mill,
/// a token that is not attacking, a tap or an untap.
fn keeps_combat(e: &Effect) -> bool {
    matches!(
        e,
        Effect::GainLife(..)
            | Effect::LoseLife(..)
            | Effect::Draw(..)
            | Effect::Mill(..)
            | Effect::CreateTokens(..)
            | Effect::Tap(..)
            | Effect::Untap(..)
    )
}

/// The condition of a bare `Matching` `m` of the loop `a`: the loop's player
/// controlled one of the objects an earlier move made, as it last existed
/// (CR 608.2c, 608.2h): `Count(MovedBefore(i, Controller(Bound))) > 0`. The
/// body reads the same count, so the guard only skips a seat it would not act
/// for, and no pass in the body changes the moved set. Any other `Matching`
/// refuses by kind.
fn moved_by(m: &Value, a: &Value) -> Result<Cond, Refusal> {
    let deny = || shape("player set Matching");
    let bound = binding(a.get("binding").unwrap_or(&Value::Null))?;
    if binding(m.get("binding").unwrap_or(&Value::Null))? != bound {
        return Err(deny());
    }
    let c = m.get("condition").ok_or_else(deny)?;
    let theirs = |set: &ObjSet| match set {
        ObjSet::MovedBefore(_, f) => **f == Filter::Controller(Relation::Bound(bound)),
        ObjSet::MovedWhere(_, f) => **f == Filter::Owner(Relation::Bound(bound)),
        // Only the wrong lowering `per-player-reads-all-players` writes it.
        ObjSet::Moved(_) => crate::toggle::on("per-player-reads-all-players"),
        _ => false,
    };
    let some = |c: &Cond| matches!(c, Cond::Compare(Num::Count(set), Cmp::Gt, Num::Fixed(0)) if theirs(set));
    let c = super::flow::condition(c).map_err(|_| deny())?;
    let ok = match &c {
        Cond::Not(c) => some(c),
        c => some(c),
    };
    if ok { Ok(c) } else { Err(deny()) }
}

/// Whether `e` leaves every player's poison counters as they are.
fn keeps_poison(e: &Effect) -> bool {
    match e {
        Effect::GainLife(..) | Effect::LoseLife(..) | Effect::Draw(..) | Effect::Mill(..) => true,
        Effect::Library(l) => matches!(**l, Library::ExilePlayable { .. }),
        _ => false,
    }
}

/// A `PlayerSet` as the seats the engine's loop visits, or its refusal.
pub(super) fn seats(v: &Value) -> Result<Seats, Refusal> {
    let you = |p: &Value| kind(p) == Some("AbilityController");
    let each = |v: &Value| -> Result<Vec<Seats>, Refusal> {
        v.arr().unwrap_or(&[]).iter().map(seats).collect()
    };
    match kind(v) {
        Some("All") => Ok(Seats::All),
        Some("OpponentsOf" | "OthersThan") if you(args(v)) => Ok(Seats::Opponents),
        // A union is every seat any member has; an intersection only those every member has.
        Some("Union") => {
            let s = each(args(v))?;
            if s.is_empty() {
                return Err(shape("player set Union"));
            }
            Ok(if s.contains(&Seats::All) {
                Seats::All
            } else {
                Seats::Opponents
            })
        }
        Some("Intersection") => {
            let s = each(args(v))?;
            if s.is_empty() {
                return Err(shape("player set Intersection"));
            }
            Ok(if s.contains(&Seats::Opponents) {
                Seats::Opponents
            } else {
                Seats::All
            })
        }
        other => Err(shape(&format!("player set {}", other.unwrap_or("?")))),
    }
}
