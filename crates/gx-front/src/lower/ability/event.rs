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
use crate::lower::flow::condition;
use crate::lower::{args, kind};
use gx_ir::ability::{AbilitySort, Alone, ObjectDeed, PlayedFrom, PlayerDeed, Step, TriggerEvent};
use gx_ir::effect::Mana;
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet, Relation, StackAbility, Zone};

/// A `TurnPoint` name as a [`Step`].
fn step(p: Option<&str>) -> Result<Step, Refusal> {
    Ok(match p {
        Some("UpkeepBegins") => Step::Upkeep,
        Some("DrawStepBegins") => Step::Draw,
        Some("FirstMainPhaseBegins") => Step::PrecombatMain,
        Some("CombatBegins") => Step::BeginCombat,
        Some("SecondMainPhaseBegins") => Step::SecondMain,
        Some("PostcombatMainPhaseBegins") => Step::PostcombatMain,
        Some("EndStepBegins") => Step::End,
        Some("DeclareAttackersStepBegins") => Step::DeclareAttackers,
        Some("CombatEnds") => Step::EndCombat,
        // Wrong compile (CR 514.3a, 513.1): the end step before it.
        Some("CleanupStepBegins") if crate::toggle::on("cleanup-step-is-the-end-step") => Step::End,
        Some("CleanupStepBegins") => Step::Cleanup,
        // The next main phase, marked by the `m1p_delayed` lane (never in parsed card data).
        Some(crate::lower::lanes::m1p_delayed::NEXT_MAIN) => Step::NextMain,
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

/// The count `n` of an `NthEachTurn` test, and whether it hears every occurrence from the `n`th on:
/// "equal to 2" is the second alone, "not equal to 1" is each one after the first.
fn nth_count(test: &Value) -> Result<(u8, bool), Refusal> {
    let a = field(test, "args");
    let n = crate::lower::constant(field(a, "value"));
    let after = match (field(test, "kind").str(), field(a, "comparison").str()) {
        (Some("Compare"), Some("Equal")) => false,
        (Some("Compare"), Some("NotEqual")) if n == Some(1) => true,
        _ => return Err(shape("nth each turn test")),
    };
    match n.and_then(|n| u8::try_from(n).ok()) {
        Some(n) if n >= 1 => Ok((n + u8::from(after), after)),
        _ => Err(shape("nth each turn count")),
    }
}

/// Whether the first batch of `inner` each turn is told from the later ones: tokens created, or cards discarded or
/// put into a graveyard; whose and which cards are counted is the compiler's to say (CR 603.2, 603.2c, 701.9a, 404.1).
fn first_batch(inner: &TriggerEvent) -> bool {
    match inner {
        TriggerEvent::CreatesToken { players, objects } => others(*players) && any_token(objects),
        TriggerEvent::Discarded { .. } => true,
        TriggerEvent::ZoneChange { from, to, .. } => from.is_none() && *to == Zone::Graveyard,
        _ => false,
    }
}

/// Whether `players` is you, each player or your opponents.
fn others(players: PlayerSet) -> bool {
    matches!(
        players,
        PlayerSet::One(PlayerRef::You) | PlayerSet::All | PlayerSet::Opponents(PlayerRef::You)
    )
}

/// Whether `f` is any token.
fn any_token(f: &Filter) -> bool {
    matches!(f, Filter::Any | Filter::Token)
}

/// "The Nth time this turn" around an event (CR 603.2): the engine counts
/// draws card by card (CR 121.2) for one player or several, spells cast per
/// player (CR 601.2) of any kind the compile path counts, life lost (CR 119.3, a first time only) and gained (CR 119.9, the
/// controller's), and the source's own first attack of the
/// turn (CR 508.1) and first time as a target (CR 601.2c); any other event refuses.
fn nth(ev: TriggerEvent, n: u8) -> Result<TriggerEvent, Refusal> {
    let you = |p: PlayerSet| p == PlayerSet::One(PlayerRef::You);
    match &ev {
        TriggerEvent::Draws(p) if others(*p) => {}
        // CR 603.2, 701.25d: a surveil's first time only, which the compiler says.
        TriggerEvent::GainsLife(p) | TriggerEvent::Surveils(p) if you(*p) => {}
        TriggerEvent::LosesLife(p) if n == 1 && others(*p) => {}
        // CR 603.2, 701.16a: each time they investigate counts, whatever became of the token.
        TriggerEvent::Does(PlayerDeed::Investigates, p) if n == 1 && you(*p) => {}
        // CR 702.29c: the first card a player cycles, which no batch holds more than one of.
        TriggerEvent::Discarded {
            players,
            cycled: true,
            ..
        } if n == 1 && you(*players) => {}
        TriggerEvent::Cast { .. } => {}
        // CR 111.2, 603.2: "the Nth time you create a token each turn" is
        // counted by the seat's tokens-created tally, one per token (any
        // token only); "one or more tokens" has only a first time.
        TriggerEvent::CreatesToken { players, objects }
            if others(*players) && any_token(objects) => {}
        TriggerEvent::Batch(inner) if n == 1 && first_batch(inner) => {}
        // CR 603.2, 508.1: "the first time this creature attacks each turn",
        // counted by the object's own declared attacks (CR 508.4). CR 603.2, 701.26a: "this
        // becomes tapped for the first time each turn". CR 503.1, 500.9: a player's first upkeep
        // each turn. CR 601.2c: "the first time this becomes the target each turn"; whose spells
        // and abilities are counted is the compiler's to say.
        TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source))
        | TriggerEvent::BecomesTapped(Filter::SameObject(ObjRef::Source))
        | TriggerEvent::Step {
            step: Step::Upkeep, ..
        }
        | TriggerEvent::BecomesTarget {
            objects: Filter::SameObject(ObjRef::Source),
            ..
        } if n == 1 => {}
        _ => return Err(shape("nth each turn")),
    }
    Ok(TriggerEvent::NthEachTurn(Box::new(ev), n))
}

/// `FirstForObjectEachTurn` around `a` (CR 603.2): the first time each turn for each object, whatever the
/// others did. The engine remembers it of a permanent that became tapped (CR 701.26a).
fn first_for_object(a: &Value) -> Result<TriggerEvent, Refusal> {
    // CR 702.171b: a permanent stays saddled until the turn ends, so the first time is when it was not.
    if let Some(o) = a.get("Object")
        && field(o, "event").str() == Some("BecomesSaddled")
    {
        return Ok(TriggerEvent::BecomesSaddled(filter(field(o, "objects"))?));
    }
    match trigger_event(a)? {
        ev @ (TriggerEvent::BecomesTapped(_) | TriggerEvent::CountersPut { .. }) => {
            Ok(TriggerEvent::NthEachTurn(Box::new(ev), 1))
        }
        _ => Err("EventSpec::FirstForObjectEachTurn".to_owned()),
    }
}

/// A trigger on the first tap of such a permanent in a turn (CR 603.2): the event `ev` with
/// the test of what its object is, one member of its condition, as the objects of the tap. What was
/// tapped before is remembered of every permanent, so the test is asked of this tap alone. `None` for any
/// other event.
pub(super) fn tested_object(ev: &Value) -> Option<Value> {
    let f = ev.get("Filtered")?;
    let tap = f
        .get("event")?
        .get("FirstForObjectEachTurn")?
        .get("Object")?;
    let tests = args(f.get("condition").filter(|c| kind(c) == Some("AllOf"))?).arr()?;
    let is = |c: &&Value| {
        kind(c) == Some("ObjectMatches")
            && args(c).get("object").and_then(kind) == Some("EventSubject")
    };
    let [object] = tests.iter().filter(is).collect::<Vec<_>>()[..] else {
        return None;
    };
    let mut rest = tests.iter().filter(|c| !is(c));
    let (Some(cond), None) = (rest.next(), rest.next()) else {
        return None;
    };
    if kind(tap.get("objects")?) != Some("Any") {
        return None;
    }
    let one = |k: &str, v: Value| Value::Obj(vec![(k.into(), v)]);
    use crate::lower::anyof::with;
    let tap = with(tap, "objects", args(object).get("filter")?);
    let tap = one("FirstForObjectEachTurn", one("Object", tap));
    Some(one(
        "Filtered",
        with(&with(f, "event", &tap), "condition", cond),
    ))
}

/// A trigger on a cast that asks whether the spell is the second creature spell of the turn: the
/// event of the controller's casts and the condition `c` as the `NthEachTurn` of the casts of such spells.
/// Which spell of the turn it was stays true while the ability waits, so the check as it resolves
/// always passes (CR 603.2, 603.4, 601.2i). `None` for any other event or condition.
pub(super) fn nth_cast_subject(ev: &Value, c: &Value) -> Option<Value> {
    use crate::lower::anyof::with;
    let cast = ev.get("Spell")?;
    let (a, you) = (args(c), |p: Option<&Value>| {
        p.is_some_and(|p| kind(p) == Some("One") && kind(args(p)) == Some("AbilityController"))
    });
    let nth = a.get("filter").filter(|f| kind(f) == Some("NthCast"))?;
    let of = args(nth);
    (kind(c) == Some("ObjectMatches")
        && a.get("object").and_then(kind) == Some("EventSubject")
        && cast.get("event").and_then(Value::str) == Some("Cast")
        && cast.get("spells").and_then(kind) == Some("Any")
        && you(cast.get("players"))
        && you(of.get("by"))
        && of.get("scope").and_then(Value::str) == Some("Turn"))
    .then_some(())?;
    let node = |k: &str, v: Value| {
        Value::Obj(vec![
            ("kind".into(), Value::Str(k.into())),
            ("args".into(), v),
        ])
    };
    let test = Value::Obj(vec![
        ("comparison".into(), Value::Str("Equal".into())),
        ("value".into(), of.get("ordinal")?.clone()),
    ]);
    let spell = Value::Obj(vec![(
        "Spell".into(),
        with(cast, "spells", of.get("spells")?),
    )]);
    let nth = Value::Obj(vec![
        ("count".into(), Value::Str("PerPlayer".into())),
        ("event".into(), spell),
        ("test".into(), node("Compare", test)),
    ]);
    Some(Value::Obj(vec![("NthEachTurn".into(), nth)]))
}

/// An `NthEachTurn` event `a`: the Nth occurrence of its inner event, except
/// "expend N", which is a total of mana (CR 700.14), not a count of events.
fn nth_event(a: &Value) -> Result<TriggerEvent, Refusal> {
    let (n, after) = nth_count(field(a, "test"))?;
    let inner = field(a, "event");
    // CR 603.2: "a player's first each turn" counts each player's own; "the first of a turn"
    // counts all players' together, whose spells are the sum of the seats' own.
    match field(a, "count").str() {
        Some("PerPlayer") => {}
        Some("AllPlayers") if !after => {
            return match trigger_event(inner)? {
                ev @ TriggerEvent::Cast {
                    players: PlayerSet::All,
                    ..
                } => Ok(TriggerEvent::NthOfTurn(Box::new(ev), n)),
                _ => Err(shape("nth of a turn")),
            };
        }
        _ => return Err(shape("nth each turn: whose count")),
    }
    if after {
        return match trigger_event(inner)? {
            ev @ TriggerEvent::Cast { .. } => Ok(TriggerEvent::FromNthEachTurn(Box::new(ev), n)),
            _ => Err(shape("nth each turn test")),
        };
    }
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

/// A spell is countered (CR 701.6a, 603.10e): one a player cast, or this spell, which is
/// the source on the stack. A spell cast from a named zone refuses.
fn countered(objects: &Value) -> Result<TriggerEvent, Refusal> {
    if kind(objects) == Some("Cast") {
        let c = args(objects);
        if !null(c.get("from")) {
            return Err(shape("countered from"));
        }
        if null(c.get("by")) {
            return Err(shape("countered by"));
        }
        return Ok(TriggerEvent::Countered {
            players: player_set(field(c, "by"))?,
            spells: Filter::Any,
        });
    }
    // CR 701.6a: any spell, a copy too, which no player cast.
    if kind(objects) == Some("Any") {
        return Ok(TriggerEvent::Countered {
            players: PlayerSet::All,
            spells: Filter::Any,
        });
    }
    let this = kind(objects) == Some("Source")
        || (kind(objects) == Some("SameObject") && kind(args(objects)) == Some("Source"));
    this.then_some(TriggerEvent::Countered {
        players: PlayerSet::All,
        spells: Filter::SameObject(ObjRef::Source),
    })
    .ok_or_else(|| shape("countered objects"))
}

/// `{"State":{"condition":...}}` (CR 603.8): any condition the engine can ask, read as every other
/// one is ([`condition`]); `gx-compile::layout::statetrig` refuses what no state row asks.
fn state_event(a: &Value) -> Result<TriggerEvent, Refusal> {
    condition(field(a, "condition")).map(|c| TriggerEvent::State(Box::new(c)))
}

/// Who attacks, of a batch around an attack that names them (CR 508.3a).
fn attack_by(b: &Value) -> Option<&Value> {
    let by = field(b, "event").get("Attack")?.get("by")?;
    let other = crate::lower::lanes::m1p_combat::single_defender_batch(b).is_some()
        || crate::lower::lanes::m1p_combat::per_player(b);
    (!by.is_null() && !other).then_some(by)
}

/// The least number of attackers: null is "one or more", else
/// `["GreaterOrEqual", Constant n]` with `n` from 1 to 255.
fn least_attackers(count: &Value) -> Result<u8, Refusal> {
    if count.is_null() {
        return Ok(1);
    }
    let pair = count.arr().unwrap_or(&[]);
    let n = match pair {
        [cmp, n] if cmp.str() == Some("GreaterOrEqual") && kind(n) == Some("Constant") => {
            args(n).int()
        }
        _ => None,
    };
    n.and_then(|n| u8::try_from(n).ok())
        .filter(|n| *n >= 1)
        .ok_or_else(|| shape("attacks with count"))
}

/// The counted declaration (CR 508.1, 508.3a): who attacks, what each counted
/// attacker is, and how many at least.
fn attacks_with(b: &Value, a: &Value) -> Result<TriggerEvent, Refusal> {
    if field(b, "per").str() != Some("Whole") || !field(b, "including").is_null() {
        return Err(shape("attacks with batch"));
    }
    let attackers = filter(field(a, "attackers"))?;
    // CR 508.3e: "attacks one or more of your opponents" is an attack with a creature that attacks
    // one; a planeswalker of theirs is one only where the words say so.
    let attackers = match field(a, "defenders") {
        d if d.str() == Some("Any") => attackers,
        // Wrong lowering (scenario mutant): an attack on anyone is heard.
        _ if crate::toggle::on("opponents-attacked-hears-every-attack") => attackers,
        d => match d.obj() {
            Some([(k, who)]) if player_set(who) == Ok(PlayerSet::Opponents(PlayerRef::You)) => {
                let at = match k.as_str() {
                    "Players" => Filter::AttackingPlayer(Relation::Opponent),
                    "PlayersAndPlaneswalkers" => {
                        Filter::AttackingPlayerOrWalker(Relation::Opponent)
                    }
                    _ => return Err(shape("attacks with defenders")),
                };
                super::super::filter::and(attackers, at)
            }
            _ => return Err(shape("attacks with defenders")),
        },
    };
    Ok(TriggerEvent::AttacksWith {
        players: player_set(field(a, "by"))?,
        attackers,
        min: least_attackers(field(b, "count"))?,
    })
}

/// The mana type the `mana` operand names: `ManaProduceC` alone is the
/// colourless shape this lane lowers (CR 106.1b). A term of any other family
/// or form — `ManaProduce` of a colour, of any type — is a later shape, never
/// an approximation of this one.
fn produced(m: &Value) -> Result<Mana, Refusal> {
    let a = args(m);
    let term = kind(m) == Some("Term")
        && field(a, "family").str() == Some("ManaProduce")
        && field(a, "form").str() == Some("ManaProduceC");
    if !term {
        return Err(shape("tapped for mana kind"));
    }
    Ok(Mana::C)
}

/// `{"TappedForManaOf":{"by":...,"mana":...,"objects":...}}` (CR 106.12a):
/// the tapper's set, the permanent's filter and the mana type produced.
fn tapped_for_mana(a: &Value) -> Result<TriggerEvent, Refusal> {
    Ok(TriggerEvent::TappedForMana {
        by: player_set(field(a, "by"))?,
        objects: filter(field(a, "objects"))?,
        produced: produced(field(a, "mana"))?,
    })
}

/// The word of an ability on the stack that says it was a permanent tapped for mana ([`tapped_no_mana_back`]).
const TAPPED: &str = "TappedForMana";

/// The event of a trigger `x` on a permanent being tapped for mana that is no mana ability, since it has a target or
/// no way to add mana (CR 605.1b): the activation of an ability of that sort (CR 106.12, 106.12a), which such a
/// trigger waits on the stack for. `None` for any other trigger.
pub(super) fn tapped_no_mana_back(x: &Value, ev: &Value) -> Option<Value> {
    fn adds(v: &Value) -> bool {
        match v {
            Value::Obj(m) => kind(v) == Some("AddMana") || m.iter().any(|(_, x)| adds(x)),
            Value::Arr(xs) => xs.iter().any(adds),
            _ => false,
        }
    }
    let one = |k: &str, v: Value| Value::Obj(vec![(k.into(), v)]);
    let node = |k: &str, a: Value| {
        Value::Obj(vec![
            ("args".into(), a),
            ("kind".into(), Value::Str(k.into())),
        ])
    };
    let said = |e: &Value, word: &str| field(e, "event").str() == Some(word);
    let (objects, players) = match (ev.get("Player"), ev.get("Object")) {
        (Some(e), _) if said(e, "TapsForMana") => (e.get("objects")?, e.get("players")?.clone()),
        (_, Some(e)) if said(e, TAPPED) => {
            let all = Value::Obj(vec![("kind".into(), Value::Str("All".into()))]);
            (e.get("objects")?, all)
        }
        _ => return None,
    };
    let targets = field(field(x, "announcement"), "targets").arr();
    // Wrong lowering (scenario mutant): one that adds no mana is a mana ability too.
    if targets.is_none_or(<[_]>::is_empty) && adds(field(x, "body")) {
        return None;
    }
    let abilities = Value::Arr(vec![
        node("OnStack", one("Keyword", Value::Str(TAPPED.into()))),
        node("AbilityOf", objects.clone()),
    ]);
    let event = Value::Obj(vec![
        ("abilities".into(), node("AllOf", abilities)),
        ("players".into(), players),
    ]);
    Some(one("Activated", event))
}

/// `v` with "that player adds" read as "you add": the player who is the event's subject.
fn adder_is_you(v: &Value) -> Value {
    match v {
        Value::Obj(m) if kind(v) == Some("AddMana") => {
            let players = field(args(v), "players");
            let that = kind(players) == Some("One") && kind(args(players)) == Some("EventSubject");
            let you = Value::Obj(vec![(
                "kind".into(),
                Value::Str("AbilityController".into()),
            )]);
            let you = crate::lower::anyof::with(players, "args", &you);
            let made = crate::lower::anyof::with(args(v), "players", &you);
            match that {
                true => crate::lower::anyof::with(v, "args", &made),
                false => Value::Obj(m.clone()),
            }
        }
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| (k.clone(), adder_is_you(x)))
                .collect(),
        ),
        Value::Arr(a) => Value::Arr(a.iter().map(adder_is_you).collect()),
        other => other.clone(),
    }
}

/// `lower` of `x`, the body of a trigger on `ev`, with "its controller" or "that player" read as
/// "you" when `ev` is a permanent being tapped for mana (CR 106.12a, 605.4a): the row runs for the
/// seat that tapped, so the one who adds the mana is the ability's controller.
/// Once the rewritten copy lowers, each member of `x` is read where the
/// lowering read its counterpart in the copy : "its controller" counts
/// as read only where the copy's "you" was.
pub(in crate::lower) fn tapper_lowered<T, E>(
    x: &Value,
    ev: &Value,
    lower: impl FnOnce(&Value) -> Result<T, E>,
) -> Result<T, E> {
    let said = |of: &str, what: &str| field(field(ev, of), "event").str() == Some(what);
    // "Its controller adds", or "that player adds" where the event names who taps.
    let read = match (
        said("Object", "TappedForMana"),
        said("Player", "TapsForMana"),
    ) {
        (true, _) => crate::lower::enter::subject_is_you,
        (_, true) => adder_is_you,
        _ => return lower(x),
    };
    let items = x.obj().unwrap_or_default();
    let copy = Value::Obj(items.iter().map(|(k, v)| (k.clone(), read(v))).collect());
    let since = crate::fields::mark();
    let lowered = lower(&copy);
    if lowered.is_ok() {
        crate::fields::read_rewritten(since, x, &copy);
    }
    lowered
}

/// One `BecomesTarget` event spec.
fn becomes_target(b: &Value) -> Result<TriggerEvent, Refusal> {
    for (k, _) in b.obj().unwrap_or(&[]) {
        if !["kind", "objects", "by"].contains(&k.as_str()) {
            return Err(format!("shape:becomes target {k}"));
        }
    }
    let by = field(b, "by");
    let sort = match field(b, "kind").str() {
        Some("SpellOrAbility") => None,
        // CR 112.1: "of a spell".
        Some("Spell") => Some(Filter::Spell),
        // CR 113.3: "of an ability", activated or triggered.
        Some("Ability") => Some(Filter::StackAbility(StackAbility::Any)),
        _ => return Err(shape("becomes target kind")),
    };
    let (by, of) = match sort {
        None => (targeting_players(by)?, Filter::Any),
        Some(sort) if kind(by) == Some("Filter") => (
            PlayerSet::All,
            crate::lower::filter::and(sort, filter(args(by))?),
        ),
        Some(_) => return Err(shape("becomes target by")),
    };
    let objects = filter(field(b, "objects"))?;
    Ok(TriggerEvent::BecomesTarget { objects, by, of })
}

/// "Whenever a player activates an ability" (CR 602.2). A mana ability is heard too (CR 605.1a), unless the
/// shape says that it is none, or says what no mana ability is, a loyalty ability or one with a target. A
/// source that may be a card anywhere is refused, but for one that only its name tells.
fn activated(a: &Value) -> Result<TriggerEvent, Refusal> {
    #[derive(Default)]
    struct Said {
        no_mana: bool,
        sort: Option<AbilitySort>,
        targets: Option<Filter>,
        source: Vec<Filter>,
    }
    fn read(v: &Value, s: &mut Said) -> Result<(), Refusal> {
        let on_stack = |v: &Value, t| kind(v) == Some("OnStack") && args(v).str() == Some(t);
        let aims = |v: &Value| kind(v) == Some("TargetsAny");
        match kind(v) {
            Some("Any") => Ok(()),
            Some("AllOf") => (args(v).arr().unwrap_or(&[]).iter()).try_for_each(|x| read(x, s)),
            Some("Not") if on_stack(args(v), "Mana") => {
                s.no_mana = true;
                Ok(())
            }
            _ if on_stack(v, "Loyalty") => {
                s.sort = Some(AbilitySort::Loyalty);
                Ok(())
            }
            Some("OnStack") if s.sort.is_none() && named_sort(args(v)).is_some() => {
                s.sort = named_sort(args(v));
                Ok(())
            }
            Some("AbilityOf") => {
                s.source.push(filter(args(v))?);
                Ok(())
            }
            Some("AnyOf") if args(v).arr().is_some_and(|x| x.iter().all(aims)) => {
                s.targets = Some(filter(v)?);
                Ok(())
            }
            _ if aims(v) => {
                s.targets = Some(filter(v)?);
                Ok(())
            }
            _ => Err(shape("activated ability")),
        }
    }
    let mut s = Said::default();
    read(field(a, "abilities"), &mut s)?;
    // CR 605.1a: a loyalty ability or one with a target is none; any other may be, and is heard.
    let mana = !s.no_mana && s.sort != Some(AbilitySort::Loyalty) && s.targets.is_none();
    let source = (s.source.into_iter()).fold(Filter::Any, crate::lower::filter::and);
    let there = |f: &Filter| match f {
        Filter::Any | Filter::SameObject(_) | Filter::Zone(Zone::Battlefield) => true,
        // CR 113.7a, 201.2: a name is read of the source wherever it is, or as the ability keeps it.
        Filter::ChosenName => true,
        Filter::AllOf(v) => v.contains(&Filter::Zone(Zone::Battlefield)),
        _ => false,
    };
    if s.sort.is_none() && !there(&source) {
        return Err(shape("activated ability of a source anywhere"));
    }
    Ok(TriggerEvent::Activated {
        players: player_set(field(a, "players"))?,
        source,
        sort: s.sort,
        mana: mana && s.targets.is_none(),
        targets: s.targets,
    })
}

/// The sort of activated ability `t`, a trait of an object on the stack, names by its keyword.
fn named_sort(t: &Value) -> Option<AbilitySort> {
    match t.get("Keyword")?.str()? {
        "Boast" => Some(AbilitySort::Boast),
        "Exhaust" => Some(AbilitySort::Exhaust),
        "PowerUp" => Some(AbilitySort::PowerUp),
        "Outlast" => Some(AbilitySort::Outlast),
        TAPPED => Some(AbilitySort::TappedForMana),
        _ => None,
    }
}

/// The arguments of the triggered ability `x` and its event with "if it isn't a mana ability" said by the
/// event alone, `None` for any other trigger. What an ability is does not change, so the second look of an
/// intervening "if" (CR 603.4) can find nothing new.
pub(super) fn not_a_mana_ability(x: &Value, ev: &Value) -> Option<(Value, Value)> {
    let heard = ev.get("Activated")?;
    let c = x.get("intervening_if").filter(|c| !null(Some(c)))?;
    let of_it = kind(c) == Some("ObjectMatches")
        && kind(field(args(c), "object")) == Some("EventStackObject");
    if !of_it {
        return None;
    }
    let both = Value::Arr(vec![
        field(heard, "abilities").clone(),
        field(args(c), "filter").clone(),
    ]);
    let all = Value::Obj(vec![
        ("args".into(), both),
        ("kind".into(), Value::Str("AllOf".into())),
    ]);
    let event = Value::Obj(vec![
        ("abilities".into(), all),
        ("players".into(), field(heard, "players").clone()),
    ]);
    let without = (x.obj()?.iter()).filter(|(k, _)| k != "intervening_if");
    Some((
        Value::Obj(without.cloned().collect()),
        Value::Obj(vec![("Activated".into(), event)]),
    ))
}

/// The `by` term: any controller, or one set of players that control it.
fn targeting_players(v: &Value) -> Result<PlayerSet, Refusal> {
    let t = args(v);
    if kind(v) != Some("Term") || t.get("family").and_then(Value::str) != Some("SpellsAndAbilities")
    {
        return Err("shape:becomes target by".into());
    }
    let ops = t.get("operands").and_then(Value::arr).unwrap_or(&[]);
    match (t.get("form").and_then(Value::str), ops) {
        (Some("AnySpellOrAbility"), []) => Ok(PlayerSet::All),
        (Some("ControlledByAPlayer"), [op]) if kind(op) == Some("Players") => {
            match player_set(args(op))? {
                s @ (PlayerSet::One(PlayerRef::You) | PlayerSet::Opponents(PlayerRef::You)) => {
                    Ok(s)
                }
                _ => Err("shape:becomes target players".into()),
            }
        }
        _ => Err("shape:becomes target by".into()),
    }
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

/// "Whenever `players` tap an untapped permanent" (CR 701.26a). A tapped permanent cannot become
/// tapped, so "untapped" is said of the time before the event and is no test on what was tapped.
fn taps_permanent(players: PlayerSet, objects: Filter) -> Result<TriggerEvent, Refusal> {
    let Filter::AllOf(mut all) = objects else {
        return Err(shape("tap of a permanent not said to be untapped"));
    };
    let before = all.len();
    all.retain(|f| !matches!(f, Filter::Not(x) if **x == Filter::Tapped));
    if all.len() + 1 != before {
        return Err(shape("tap of a permanent not said to be untapped"));
    }
    let objects = Filter::AllOf(all);
    Ok(TriggerEvent::Taps { players, objects })
}

/// Where the land of the event `name` is played from (CR 305.1).
fn played_from(name: &str) -> PlayedFrom {
    match name {
        "PlaysLandFromExile" => PlayedFrom::Exile,
        "PlaysLandNotFromHand" => PlayedFrom::NotHand,
        _ => PlayedFrom::Anywhere,
    }
}

/// "When you reveal a [card] this way" (CR 607.2d): the source's own rule has `players` reveal the first card
/// they draw, one that passes `others`.
fn reveals_drawn(players: &PlayerSet, others: Filter) -> Result<TriggerEvent, Refusal> {
    if *players != PlayerSet::One(PlayerRef::You) {
        return Err(shape("who reveals a drawn card"));
    }
    Ok(TriggerEvent::ActsOn {
        deed: ObjectDeed::RevealsDrawn,
        objects: Filter::SameObject(ObjRef::Source),
        others,
    })
}

/// The event of a player (`EventSpec::Player`'s `a`), or `None` for one read elsewhere.
fn player_event(a: &Value) -> Result<Option<TriggerEvent>, Refusal> {
    let objects = || filter(field(a, "objects"));
    let players = || player_set(field(a, "players"));
    let Some(event) = field(a, "event").str() else {
        return Ok(None);
    };
    if let Some(deed) = deed_of(event) {
        return Ok(Some(TriggerEvent::Does(deed, crime_players(a)?)));
    }
    // CR 701.62b: once for each time, about the cards it put into the graveyard.
    if event == "ManifestsDread" {
        let one = TriggerEvent::Does(PlayerDeed::ManifestsDread, crime_players(a)?);
        return Ok(Some(TriggerEvent::Batch(Box::new(one))));
    }
    Ok(Some(match event {
        // CR 603.9, 603.10f: "whenever a player loses the game".
        "LosesGame" => {
            if !null(a.get("objects")) {
                return Err(shape("player event objects"));
            }
            TriggerEvent::PlayerLoses(players()?)
        }
        // CR 700.13: "whenever you commit a crime"; the set is who commits it.
        "CommitsCrime" => TriggerEvent::CommitsCrime(crime_players(a)?),
        // CR 700.17: "whenever you face a dilemma"; the set is who faces it.
        "FacesDilemma" => TriggerEvent::FacesDilemma(crime_players(a)?),
        // CR 701.22d, 701.25d: "whenever you scry", "whenever you surveil".
        "Scries" => TriggerEvent::Scries(crime_players(a)?),
        "Surveils" => TriggerEvent::Surveils(crime_players(a)?),
        "RevealsFirstCardDrawn" => reveals_drawn(&players()?, objects()?)?,
        // CR 701.21a: "whenever you sacrifice a permanent"; its objects are what that must be.
        "Sacrifices" => TriggerEvent::Sacrifices {
            players: players()?,
            objects: objects()?,
        },
        "CreatesToken" => creates_token(a)?,
        // CR 305.1: "whenever a player plays a land".
        "PlaysLand" | "PlaysLandFromExile" | "PlaysLandNotFromHand" => TriggerEvent::PlaysLand {
            players: players()?,
            objects: objects()?,
            from: played_from(event),
        },
        // CR 115.1: "whenever you become the target"; its objects say of what.
        "BecomesTarget" => TriggerEvent::PlayerBecomesTarget {
            players: players()?,
            of: objects()?,
        },
        // CR 701.17a: "whenever a player mills a nonland card", one card at a time.
        "MillsCard" => TriggerEvent::Mills {
            players: players()?,
            cards: objects()?,
            by_player: false,
        },
        // CR 701.17a, 603.2c: "whenever a player mills one or more cards" (of any kind), once for each.
        "Mills" => {
            let players = players()?;
            let cards = match field(a, "objects") {
                Value::Null => Filter::Any,
                f => filter(f)?,
            };
            TriggerEvent::Batch(Box::new(TriggerEvent::Mills {
                by_player: players != PlayerSet::One(PlayerRef::You),
                players,
                cards,
            }))
        }
        "TapsPermanent" => taps_permanent(players()?, objects()?)?,
        // CR 701.52a: who rolls visits what they control.
        "VisitsAttraction" => crate::lower::attraction::visited(players()?, objects()?)?,
        // CR 123.3: a player puts a sticker on what they own.
        e if e.ends_with("Sticker") => crate::lower::sticker::put_event(e, a)?,
        // CR 708.7: "whenever you turn a permanent face up".
        "TurnsFaceUp" if objects()? == Filter::Any => TriggerEvent::TurnsFaceUp {
            players: players()?,
            objects: Filter::Any,
        },
        // CR 121.2: cards are drawn one at a time, so "a card" is each of them.
        "GainsLife" | "LosesLife" | "Draws" | "DrawsCard" | "GetsEnergy" => {
            player_only(event, players()?, a)?
        }
        // "Enters under your control": a move onto the battlefield whose
        // object filter names its controller (CR 603.6a).
        "EntersUnderControl" if players()? == PlayerSet::All => TriggerEvent::ZoneChange {
            from: None,
            to: gx_ir::filter::Zone::Battlefield,
            objects: objects()?,
        },
        // CR 106.12a: one player's tap ("whenever you tap a land for mana").
        "TapsForMana" => TriggerEvent::TappedForMana {
            by: players()?,
            objects: objects()?,
            produced: Mana::Any,
        },
        _ => return Ok(None),
    }))
}

/// What a player does of their own that `event` names, with no object (`crime_players` says who).
fn deed_of(event: &str) -> Option<PlayerDeed> {
    Some(match event {
        // CR 701.54d, 701.34a, 309.7: who is tempted, proliferates or completes a dungeon.
        "RingTempts" => PlayerDeed::RingTempts,
        "Proliferates" => PlayerDeed::Proliferates,
        // CR 701.24e: "whenever a player shuffles their library".
        "Shuffles" => PlayerDeed::Shuffles,
        // CR 705.2: "whenever you win a coin flip".
        "WinsCoinFlip" => PlayerDeed::WinsFlip,
        // CR 706.1: "whenever you roll one or more dice", once for each instruction to roll.
        "RollsDice" => PlayerDeed::RollsDice,
        "SearchesLibrary" => PlayerDeed::SearchesLibrary,
        "Discovers" => PlayerDeed::Discovers,
        "Investigates" => PlayerDeed::Investigates,
        // CR 701.59a: "whenever you collect evidence", for an instruction or a cost.
        "CollectsEvidence" => PlayerDeed::CollectsEvidence,
        // CR 701.61a: "whenever you forage", likewise.
        "Forages" => PlayerDeed::Forages,
        // CR 706.1: "whenever you roll a 6", each die.
        "RollsADie" => PlayerDeed::RollsADie,
        "RollsToVisit" => PlayerDeed::RollsToVisit,
        "OpensAttraction" => PlayerDeed::OpensAttraction,
        "ClaimsPrize" => PlayerDeed::ClaimsPrize,
        "WinsClash" => PlayerDeed::WinsClash,
        "GivesGift" => PlayerDeed::GivesGift,
        "ChoosesRingBearer" => PlayerDeed::ChoosesRingBearer,
        "BecomesMonarch" => PlayerDeed::BecomesMonarch,
        "CompletesDungeon" => PlayerDeed::CompletesDungeon,
        _ => return None,
    })
}

/// `players` casting one of `spells` (CR 601.2i). The chosen player and the player the source is
/// attached to are read by the spell's own filter, as its controller (CR 607.2d, 303.4).
fn cast(players: PlayerSet, spells: Filter) -> TriggerEvent {
    let whose = match players {
        PlayerSet::One(PlayerRef::Chosen) => Relation::ChosenPlayer,
        PlayerSet::One(PlayerRef::EnchantedBy(ObjRef::Source)) => Relation::EnchantedPlayer,
        players => return TriggerEvent::Cast { players, spells },
    };
    TriggerEvent::Cast {
        players: PlayerSet::All,
        spells: Filter::AllOf(vec![spells, Filter::Controller(whose)]),
    }
}

/// The event `name` that is about one object and says no more (CR 603.2).
fn object_event(name: &str) -> Option<fn(Filter) -> TriggerEvent> {
    Some(match name {
        "Attacks" => TriggerEvent::Attacks,
        "Blocks" => TriggerEvent::Blocks,
        // CR 509.3c: once per combat for the attacker, at the declaration.
        "BecomesBlocked" => TriggerEvent::BecomesBlocked,
        // CR 508.3f, 509.3g: once per combat at the declaration of blockers.
        "AttacksAndIsNotBlocked" => TriggerEvent::AttacksUnblocked,
        // CR 506.5: the only creature declared as an attacker.
        "AttacksAlone" => |f| TriggerEvent::AttacksAlone(f, Alone::Combat),
        "BecomesTapped" => TriggerEvent::BecomesTapped,
        "BecomesUntapped" => TriggerEvent::BecomesUntapped,
        "Transforms" => TriggerEvent::Transforms,
        "Mutates" => TriggerEvent::Mutates,
        "LeavesBattlefield" => TriggerEvent::Leaves,
        "LeavesWithoutDying" => TriggerEvent::LeavesAlive,
        // CR 603.10b: "when this phases out"; looks back at the permanent.
        "PhasesOut" => TriggerEvent::PhasesOut,
        // CR 702.26a, 702.26c, 603.10: "when this phases in"; post-event check.
        "PhasesIn" => TriggerEvent::PhasesIn,
        // CR 702.112b, 702.100b: it became renowned, it evolved.
        "BecomesRenowned" => TriggerEvent::BecomesRenowned,
        "Evolves" => TriggerEvent::Evolves,
        // CR 702.159a: the event `lower::attraction` gives a visit ability.
        crate::lower::attraction::VISITED => TriggerEvent::Visited,
        // CR 701.37a: "when this creature becomes monstrous".
        "BecomesMonstrous" => TriggerEvent::BecomesMonstrous,
        // CR 701.50f: "whenever a creature you control connives".
        "Connives" => TriggerEvent::Connives,
        // CR 701.44b: "whenever a creature you control explores".
        "Explores" => TriggerEvent::Explores,
        // CR 702.122e: "whenever this Vehicle becomes crewed".
        // CR 702.170a: "when this card becomes plotted".
        "Plotted" => TriggerEvent::BecomesPlotted,
        "Crewed" => TriggerEvent::Crewed,
        _ => return None,
    })
}

/// The event `name` between the objects of `a` and its others (CR 603.2), or its refusal.
fn pair_event(name: &str, a: &Value) -> Result<TriggerEvent, Refusal> {
    let objects = || filter(field(a, "objects"));
    let others = || filter(field(a, "others"));
    Ok(match name {
        // CR 701.3a: "whenever an Aura becomes attached to this creature".
        "BecomesAttachedTo" => TriggerEvent::BecomesAttached {
            objects: objects()?,
            hosts: others()?,
        },
        // CR 701.3d: "whenever this Equipment becomes unattached from a permanent", whatever that is.
        "BecomesUnattachedFrom" if kind(field(a, "others")) == Some("Any") => {
            TriggerEvent::BecomesUnattached(objects()?)
        }
        // CR 701.27f: what a permanent transforms into is asked of it once it has.
        "TransformsInto" if crate::toggle::on("transforms-into-anything") => {
            TriggerEvent::Transforms(objects()?)
        }
        "TransformsInto" => {
            TriggerEvent::Transforms(super::super::filter::and(objects()?, others()?))
        }
        "Crews" | "Saddles" | "Enlists" => TriggerEvent::ActsOn {
            deed: match name {
                "Crews" => ObjectDeed::Crews,
                "Saddles" => ObjectDeed::Saddles,
                _ => ObjectDeed::Enlists,
            },
            objects: objects()?,
            others: others()?,
        },
        _ => return Err(format!("PairEvent::{name}")),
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
    if k == "Player"
        && let Some(event) = player_event(a)?
    {
        return Ok(event);
    }
    let objects = || filter(field(a, "objects"));
    let players = || player_set(field(a, "players"));
    let ev = field(a, "event").str();
    if k == "Object"
        && let Some(of) = ev.and_then(object_event)
    {
        return objects().map(of);
    }
    Ok(match (k.as_str(), ev) {
        ("ZoneChange", _) => exiled_card(TriggerEvent::ZoneChange {
            from: match a.get("from") {
                None | Some(Value::Null) => None,
                Some(z) => Some(zone(z.str())?),
            },
            to: zone(field(a, "to").str())?,
            objects: objects()?,
        })?,
        ("ZoneChangeFromElsewhere", _) => from_elsewhere(a)?,
        ("Turn", _) => TriggerEvent::Step {
            step: step(field(a, "point").str())?,
            players: players()?,
        },
        // CR 603.10e: a spell is countered.
        ("Object", Some("Countered")) => countered(field(a, "objects"))?,
        (
            "Pair",
            Some(
                name @ ("BecomesAttachedTo"
                | "BecomesUnattachedFrom"
                | "Crews"
                | "Saddles"
                | "Enlists"
                | "TransformsInto"),
            ),
        ) => pair_event(name, a)?,
        // CR 603.10a, 404.1: "whenever a card leaves your graveyard"; the
        // graveyard's owner is the `InZone` member of the objects.
        ("Object", Some("LeavesGraveyard")) => graveyard_leaver(field(a, "objects"))?,
        ("Spell", Some("Cast")) => cast(
            players()?,
            super::super::cast_filter::cast(field(a, "spells"))?,
        ),
        // CR 707.10: a copy put on the stack, by the player who controls it.
        ("Spell", Some("Copy")) => copies(a)?,
        ("State", _) => state_event(a)?,
        ("BecomesTarget", _) => becomes_target(a)?,
        ("Activated", _) => activated(a)?,
        ("TappedForManaOf", _) => tapped_for_mana(a)?,
        // CR 106.12a, 605.1b: every player's tap, any type of mana.
        ("Object", Some("TappedForMana")) => TriggerEvent::TappedForMana {
            by: PlayerSet::All,
            objects: objects()?,
            produced: Mana::Any,
        },
        // CR 717.2a: "When this Class becomes level N"; the level is a
        // constant 2 or 3 and the object is the Class itself.
        ("ClassLevel", _) => class_level(a)?,
        // CR 715.2a: a chapter ability's chapter number.
        ("SagaChapter", _) => crate::lower::saga::event(a)?,
        ("Batch", _) => batch(a)?,
        // CR 122.6: counters put on an object, or taken off it.
        ("Counters", _) => crate::lower::counter::heard::event(a, true)?,
        ("NthCounter", _) => crate::lower::counter::heard::nth(a)?,
        // CR 603.2: "the first time each turn" and "the Nth time each turn"
        // around a player event's own points or cards.
        ("FirstEachTurn", None) => nth(trigger_event(a)?, 1)?,
        ("NthEachTurn", None) => nth_event(a)?,
        ("FirstForObjectEachTurn", None) => first_for_object(a)?,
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

/// "Put into a graveyard from anywhere other than the battlefield", "enters from anywhere other than a hand"
/// (CR 603.6a, 603.6c): a move from anywhere of an object that left none of the excepted zones.
fn from_elsewhere(a: &Value) -> Result<TriggerEvent, Refusal> {
    let to = zone(field(a, "to").str())?;
    if !matches!(to, Zone::Graveyard | Zone::Battlefield) {
        return Err(shape("zone change from elsewhere"));
    }
    let except = field(a, "except").arr().filter(|v| !v.is_empty());
    let mut objects = filter(field(a, "objects"))?;
    for z in except.ok_or_else(|| shape("zone change from elsewhere"))? {
        let left = Filter::Not(Box::new(Filter::Zone(zone(z.str())?)));
        objects = crate::lower::filter::and(objects, left);
    }
    Ok(TriggerEvent::ZoneChange {
        from: None,
        to,
        objects,
    })
}

/// Replaces `Not(Token)` with `Card` inside a card-zone trigger filter so "a card" / "one or more
/// cards" triggers share the single `status::CARD` check (CR 108.2b, 111.6, 707.10a, 731.3).
fn nontoken_as_card(f: Filter) -> Filter {
    match f {
        Filter::Not(x) if *x == Filter::Token => Filter::Card,
        Filter::AllOf(v) => Filter::AllOf(v.into_iter().map(nontoken_as_card).collect()),
        Filter::AnyOf(v) => Filter::AnyOf(v.into_iter().map(nontoken_as_card).collect()),
        other => other,
    }
}

/// A move into exile, a library, a graveyard, or a hand from a card-only zone names cards, never
/// tokens or spell copies (CR 108.2b, 111.6, 707.10a, 731.3); every such row uses `Filter::Card`
/// (`status::CARD`). "Put into exile" from anywhere refuses any filter other than `Any`: a
/// permanent's row looks back and a card's does not (CR 603.10a), and the event does not say
/// which it is.
fn exiled_card(ev: TriggerEvent) -> Result<TriggerEvent, Refusal> {
    let TriggerEvent::ZoneChange { from, to, objects } = ev else {
        return Ok(ev);
    };
    let objects = match (from, to) {
        (None, Zone::Exile) => {
            if objects != Filter::Any {
                return Err(shape("put into exile from anywhere"));
            }
            Filter::Card
        }
        (Some(Zone::Battlefield), Zone::Exile)
            if objects == Filter::Not(Box::new(Filter::Token)) =>
        {
            Filter::Card
        }
        (None, Zone::Graveyard) => nontoken_as_card(objects),
        (None, Zone::Library) if objects == Filter::Any => Filter::Card,
        (Some(Zone::Graveyard | Zone::Library), Zone::Exile)
        | (Some(Zone::Graveyard), Zone::Hand) => crate::lower::filter::and(objects, Filter::Card),
        _ => objects,
    };
    Ok(TriggerEvent::ZoneChange { from, to, objects })
}

/// "One or more cards are put into exile from your library and/or your graveyard" (CR 603.2c): one event
/// over the zones, each object of one of them, so a batch from both triggers once. `None` for any other
/// event.
fn from_either(ev: &Value) -> Option<Result<TriggerEvent, Refusal>> {
    let moves = ev.get("AnyOf")?.arr()?;
    let one = |v: &Value| match trigger_event(v) {
        Ok(TriggerEvent::ZoneChange {
            from: Some(from),
            to: Zone::Exile,
            objects,
        }) => Some(super::super::filter::and(objects, Filter::Zone(from))),
        _ => None,
    };
    let objects = moves.iter().map(one).collect::<Option<Vec<_>>>()?;
    Some(Ok(TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Exile,
        objects: Filter::AnyOf(objects),
    }))
}

/// CR 603.2c: a "one or more" batch trigger (whole-batch, uncounted), or "whenever [a player]
/// attacks with N or more", which names who attacks.
fn batch(a: &Value) -> Result<TriggerEvent, Refusal> {
    if attack_by(a).is_some() {
        return attacks_with(a, field(field(a, "event"), "Attack"));
    }
    if let Some(c) = crate::lower::counter::heard::batched(a) {
        return crate::lower::counter::heard::event(c, false);
    }
    let per = field(a, "per").str();
    // CR 509.3a, 509.3d: the pairs of one creature, "blocks one or more black creatures", are all
    // the pairs of the batch when the creature is this one.
    let pairs = field(a, "event").get("Pair");
    let own = pairs.is_some_and(|p| {
        let o = field(p, "objects");
        kind(o) == Some("SameObject") && kind(args(o)) == Some("Source")
    });
    if per != Some("Whole") && !(per == Some("Subject") && own) {
        return Err(format!("BatchPer::{}", per.unwrap_or("?")));
    }
    if !null(a.get("count")) {
        return Err(shape("batch count"));
    }
    if !null(a.get("including")) {
        return Err(shape("batch including"));
    }
    // CR 603.2c: "one or more counters are put on one or more creatures".
    if let Some(c) = field(a, "event").get("Counters") {
        let each_object = crate::lower::counter::heard::event(c, false)?;
        return Ok(TriggerEvent::Batch(Box::new(each_object)));
    }
    let inner = match from_either(field(a, "event")) {
        Some(ev) => ev?,
        None => trigger_event(field(a, "event"))?,
    };
    match inner {
        // CR 603.2c: "one or more players discard one or more cards", once for them all.
        TriggerEvent::Batch(mut one) if per == Some("Whole") => match &mut *one {
            TriggerEvent::Discarded { by_player, .. } if *by_player => {
                *by_player = false;
                Ok(TriggerEvent::Batch(one))
            }
            _ => Err(shape("nested batch")),
        },
        TriggerEvent::Batch(_) => Err(shape("nested batch")),
        inner => Ok(TriggerEvent::Batch(Box::new(inner))),
    }
}

/// "At the end of combat on your turn" as the grammar spells it: the step of any player, with the test
/// that the turn is yours. It is your step, as "at the beginning of your upkeep" is (CR 503.1a, 511.2),
/// so an intervening "if" may stand beside it. `None` for any other `Filtered` event `f`.
pub fn own_step(f: &Value) -> Option<Result<TriggerEvent, Refusal>> {
    let (cond, turn) = (field(f, "condition"), field(f, "event").get("Turn")?);
    let yours =
        kind(cond) == Some("PlayerIsActive") && kind(args(cond)) == Some("AbilityController");
    (yours && kind(field(turn, "players")) == Some("All")).then(|| {
        Ok(TriggerEvent::Step {
            step: step(field(turn, "point").str())?,
            players: PlayerSet::One(PlayerRef::You),
        })
    })
}

/// The draw of "your first card during each of your draw steps", which the grammar spells as the first of the
/// turn in a draw step: a card drawn in the upkeep before it is not the first of the step (CR 504.1). `None`
/// for any other `Filtered` event `f`.
pub fn first_of_own_step(f: &Value) -> Option<&Value> {
    let nth = field(f, "event").get("NthEachTurn")?;
    let cond = field(f, "condition");
    let test_node = field(nth, "test");
    let test = args(test_node);
    let val = field(test, "value");
    let first = kind(test_node) == Some("Compare")
        && field(test, "comparison").str() == Some("Equal")
        && kind(val) == Some("Constant")
        && args(val).int() == Some(1);
    let draw = field(nth, "event").get("Player")?;
    let yours = kind(args(field(draw, "players"))) == Some("AbilityController");
    let drawn = matches!(field(draw, "event").str(), Some("Draws" | "DrawsCard"));
    let step = kind(cond) == Some("Window") && args(cond).str() == Some("DrawStep");
    let own = field(nth, "count").str() == Some("PerPlayer") && yours && drawn;
    (step && first && own).then(|| field(nth, "event"))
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
        .or_else(|| own_step(v.get("Filtered")?))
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
