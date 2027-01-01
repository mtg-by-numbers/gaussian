//! Front-end lowering of "the first time each turn" and "the Nth time each
//! turn" (`EventSpec::FirstEachTurn`, `EventSpec::NthEachTurn`, CR 603.2): the
//! player event it wraps plus its count, and the shapes it refuses — an event
//! whose occurrences the engine does not count per card or per gain, a player
//! set other than "you", and a count that is not an equal-to.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet};
use gx_front::ir::flow::Cond;
use gx_front::json::parse;
use gx_front::lower::ability::trigger_event;

fn ev(s: &str) -> Result<TriggerEvent, String> {
    let v = parse(s.as_bytes()).expect("sample JSON parses");
    trigger_event(&v)
}

/// The release's "you draw a card".
const DRAWS_YOU: &str = r#"{"Player":{"event":"Draws","objects":null,
    "players":{"args":{"kind":"AbilityController"},"kind":"One"}}}"#;

/// The release's "you gain life".
const GAINS_YOU: &str = r#"{"Player":{"event":"GainsLife","objects":null,
    "players":{"args":{"kind":"AbilityController"},"kind":"One"}}}"#;

/// `{"NthEachTurn":{...}}` with `test` the release's `Compare` node, each player's own counted.
fn nth(event: &str, comparison: &str, value: &str) -> String {
    format!(
        r#"{{"NthEachTurn":{{"count":"PerPlayer","event":{event},"test":{{"args":{{"comparison":"{comparison}",
            "value":{{"args":{value},"kind":"Constant"}}}},"kind":"Compare"}}}}}}"#
    )
}

/// CR 603.2: "whenever you draw your second card each turn" is the draw event
/// with a count of two.
#[test]
fn a_second_draw_each_turn_lowers() {
    assert_eq!(
        ev(&nth(DRAWS_YOU, "Equal", "2")),
        Ok(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::Draws(PlayerSet::One(PlayerRef::You))),
            2
        ))
    );
}

/// CR 603.2, 119.9: "whenever you gain life for the first time each turn" is
/// the gain event with a count of one.
#[test]
fn a_first_life_gain_each_turn_lowers() {
    assert_eq!(
        ev(&format!(r#"{{"FirstEachTurn":{GAINS_YOU}}}"#)),
        Ok(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::GainsLife(PlayerSet::One(PlayerRef::You))),
            1
        ))
    );
}

/// CR 603.2: "whenever you cast your second spell each turn" and "whenever a
/// player casts their second spell each turn" lower with an unfiltered spell
/// filter; a filtered spell cast (which the seat's cast tally cannot count
/// separately) and an uncounted event still refuse.
#[test]
fn cast_nth_each_turn_lowers_unfiltered_and_refuses_filtered_or_other() {
    let cast_you = r#"{"Spell":{"event":"Cast","players":{"args":{"kind":"AbilityController"},"kind":"One"},
        "spells":{"kind":"Any"}}}"#;
    assert_eq!(
        ev(&nth(cast_you, "Equal", "2")),
        Ok(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::Cast {
                players: PlayerSet::One(PlayerRef::You),
                spells: gx_front::ir::filter::Filter::Any,
            }),
            2
        ))
    );
    let cast_all = r#"{"Spell":{"event":"Cast","players":{"kind":"All"},
        "spells":{"kind":"Any"}}}"#;
    assert_eq!(
        ev(&nth(cast_all, "Equal", "2")),
        Ok(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::Cast {
                players: PlayerSet::All,
                spells: gx_front::ir::filter::Filter::Any,
            }),
            2
        ))
    );
    let cast_creature = r#"{"Spell":{"event":"Cast","players":{"args":{"kind":"AbilityController"},"kind":"One"},
        "spells":{"args":"Creature","kind":"CardType"}}}"#;
    assert_eq!(
        ev(&nth(cast_creature, "Equal", "2")),
        Ok(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::Cast {
                players: PlayerSet::One(PlayerRef::You),
                spells: Filter::Type(gx_front::ir::filter::CardType::Creature),
            }),
            2
        ))
    );
    // Another creature's attack has no per-object count: it refuses by name.
    let others = r#"{"Object":{"event":"Attacks","objects":{"kind":"Any"}}}"#;
    assert_eq!(
        ev(&format!(r#"{{"FirstEachTurn":{others}}}"#)),
        Err("shape:nth each turn".to_owned())
    );
}

/// CR 603.2, 121.2: "whenever an opponent draws their second card each turn"
/// and the same for any player lower: the tally read is the drawing player's.
/// A gain by another player has no such tally and still refuses.
#[test]
fn another_players_draw_lowers_and_their_life_gain_refuses() {
    let draws = |p: &str| {
        format!(r#"{{"Player":{{"event":"Draws","objects":null,"players":{p}}}}}"#)
    };
    let opp = r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#;
    assert_eq!(
        ev(&nth(&draws(opp), "Equal", "2")),
        Ok(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::Draws(PlayerSet::Opponents(PlayerRef::You))),
            2
        ))
    );
    assert_eq!(
        ev(&nth(&draws(r#"{"kind":"All"}"#), "Equal", "2")),
        Ok(TriggerEvent::NthEachTurn(Box::new(TriggerEvent::Draws(PlayerSet::All)), 2))
    );
    let gains = r#"{"Player":{"event":"GainsLife","objects":null,"players":{"kind":"All"}}}"#;
    assert_eq!(ev(&nth(gains, "Equal", "1")), Err("shape:nth each turn".to_owned()));
}

/// CR 601.2i, 205.2a: "the first noncreature spell each turn" (and "the
/// fourth") by one player or any lowers to a cast of "not a creature", and
/// an enchantment spell to a cast of that kind, which the compile path watches.
#[test]
fn noncreature_and_enchantment_spells_lower() {
    let cast = |p: &str, f: &str| {
        format!(r#"{{"Spell":{{"event":"Cast","players":{p},"spells":{f}}}}}"#)
    };
    let you = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;
    let opp = r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#;
    let noncreature = r#"{"args":{"args":"Creature","kind":"CardType"},"kind":"Not"}"#;
    for (p, who, n) in [(you, PlayerSet::One(PlayerRef::You), 4u8), (opp, PlayerSet::Opponents(PlayerRef::You), 1)] {
        assert_eq!(
            ev(&nth(&cast(p, noncreature), "Equal", &n.to_string())),
            Ok(TriggerEvent::NthEachTurn(
                Box::new(TriggerEvent::Cast {
                    players: who,
                    spells: Filter::Not(Box::new(Filter::Type(
                        gx_front::ir::filter::CardType::Creature
                    ))),
                }),
                n
            ))
        );
    }
    // CR 603.2: "a player's first noncreature spell each turn" is one a player; "the first
    // noncreature spell of a turn" is one a turn, whoever casts it.
    let all = nth(&cast(r#"{"kind":"All"}"#, noncreature), "Equal", "1");
    assert_eq!(
        ev(&all),
        Ok(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::Cast {
                players: PlayerSet::All,
                spells: Filter::Not(Box::new(Filter::Type(
                    gx_front::ir::filter::CardType::Creature
                ))),
            }),
            1
        ))
    );
    let of_a_turn = |v: &str| ev(&v.replace("PerPlayer", "AllPlayers"));
    match (ev(&all), of_a_turn(&all)) {
        (Ok(TriggerEvent::NthEachTurn(x, 1)), Ok(TriggerEvent::NthOfTurn(y, 1))) => assert_eq!(x, y),
        other => panic!("{other:?}"),
    }
    // One count over some of the players, or of another event, is no card's and is not built.
    let yours = nth(&cast(you, noncreature), "Equal", "1");
    assert_eq!(of_a_turn(&yours), Err("shape:nth of a turn".to_owned()));
    assert_eq!(of_a_turn(&nth(DRAWS_YOU, "Equal", "1")), Err("shape:nth of a turn".to_owned()));
    // A record that does not say whose are counted is not read.
    let unsaid = all.replace(r#""count":"PerPlayer","#, "");
    assert_eq!(ev(&unsaid), Err("shape:nth each turn: whose count".to_owned()));
    let ench = r#"{"args":"Enchantment","kind":"CardType"}"#;
    assert_eq!(
        ev(&nth(&cast(you, ench), "Equal", "1")),
        Ok(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::Cast {
                players: PlayerSet::One(PlayerRef::You),
                spells: Filter::Type(gx_front::ir::filter::CardType::Enchantment),
            }),
            1
        ))
    );
}

/// CR 603.2: only "equal to" is a count of occurrences; "the third or later"
/// is not the Nth time.
#[test]
fn a_non_equal_test_refuses() {
    assert_eq!(
        ev(&nth(DRAWS_YOU, "GreaterThanOrEqual", "2")),
        Err("shape:nth each turn test".to_owned())
    );
    assert_eq!(
        ev(&nth(DRAWS_YOU, "Equal", "0")),
        Err("shape:nth each turn count".to_owned())
    );
}

/// The source's own attack, as the release writes "this creature attacks".
const ATTACKS_SELF: &str = r#"{"Object":{"event":"Attacks","objects":{"args":{"kind":"Source"},"kind":"SameObject"}}}"#;

/// CR 603.2, 508.1: "whenever this creature attacks for the first time each
/// turn" is the source's attack with a count of one; a second time has no
/// per-object count in the lowering and refuses.
#[test]
fn a_first_attack_each_turn_lowers_and_a_second_refuses() {
    assert_eq!(
        ev(&format!(r#"{{"FirstEachTurn":{ATTACKS_SELF}}}"#)),
        Ok(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source))),
            1
        ))
    );
    assert_eq!(
        ev(&nth(ATTACKS_SELF, "Equal", "2")),
        Err("shape:nth each turn".to_owned())
    );
}

/// The release's "a player with life equal to the greatest among all players".
const MOST_LIFE: &str = r#"{"args":{"binding":0,"condition":{"args":{"left":{"args":{"number":"Life",
    "player":{"args":0,"kind":"Bound"}},"kind":"PlayerNumber"},"test":{"args":{"comparison":"Equal",
    "value":{"args":{"aggregation":"Maximum","number":"Life","players":{"kind":"All"}},
    "kind":"AmongPlayers"}},"kind":"Compare"}},"kind":"Compare"}},"kind":"Matching"}"#;

/// A triggered ability with event `event`, intervening "if" `iff` and one
/// untap-all body instruction.
fn triggered(event: &str, iff: &str) -> gx_front::json::Value {
    parse(
        format!(
            r#"{{"kind":"Triggered","args":{{"announcement":{{"modes":null,"targets":[]}},
            "body":{{"instructions":[{{"args":{{"operation":{{"args":{{"objects":{{"args":{{"filter":
            {{"kind":"Attacking"}},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}},"kind":"Zone"}},
            "tapped":false}},"kind":"SetTapped"}},"result":4294967295}},"kind":"Effect"}}]}},
            "event":{event},"intervening_if":{iff},"limits":{{"per_turn":null,"total":null}}}}}}"#
        )
        .as_bytes(),
    )
    .expect("sample JSON parses")
}

fn lowered(a: &gx_front::json::Value) -> Result<(TriggerEvent, Vec<Effect>), String> {
    match gx_front::lower::ability::ability(a)? {
        Ability::Triggered { event, body } => Ok((event, body.effects)),
        other => panic!("not a trigger: {other:?}"),
    }
}

/// CR 702.105a, 603.4: "if it is attacking a player with the most life" is
/// dethrone's `DefenderHasMostLife`, the intervening "if" read again as the
/// ability resolves; the first-time event keeps its count.
#[test]
fn an_attack_at_the_leader_is_the_defender_most_life_test() {
    let iff = format!(
        r#"{{"args":{{"filter":{{"args":{{"Players":{MOST_LIFE}}},"kind":"AttackingDefender"}},
            "object":{{"kind":"Source"}}}},"kind":"ObjectMatches"}}"#
    );
    let ev = format!(r#"{{"FirstEachTurn":{ATTACKS_SELF}}}"#);
    let (event, effects) = lowered(&triggered(&ev, &iff)).expect("lowers");
    assert_eq!(
        event,
        TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source))),
            1
        )
    );
    assert_eq!(effects.first(), Some(&Effect::Intervening(Cond::DefenderHasMostLife)));
}

/// CR 702.105a, 508.1: the same player set in the attack event is tested once,
/// when the attack is declared (dethrone's own shape), and so is "the least life"; of any
/// creature it is asked of the player each one attacks.
#[test]
fn an_attack_event_at_the_leader_is_tested_at_the_declaration() {
    let event = |attackers: &str, defenders: &str| {
        format!(r#"{{"Attack":{{"attackers":{attackers},"by":null,"defenders":{defenders}}}}}"#)
    };
    let me = r#"{"args":{"kind":"Source"},"kind":"SameObject"}"#;
    let leader = format!(r#"{{"Players":{MOST_LIFE}}}"#);
    let (event_ok, effects) = lowered(&triggered(&event(me, &leader), "null")).expect("lowers");
    assert_eq!(event_ok, TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)));
    assert_eq!(
        effects.first(),
        Some(&Effect::Intervening(Cond::OnEvent(Box::new(
            Cond::DefenderHasMostLife
        ))))
    );
    let any = r#"{"args":"Creature","kind":"CardType"}"#;
    let (each, asked) = lowered(&triggered(&event(any, &leader), "null")).expect("lowers");
    assert!(each.names_attacked(), "{each:?}");
    let Some(Effect::Intervening(Cond::OnEvent(once))) = asked.first() else {
        panic!("{asked:?}");
    };
    assert!(format!("{once:?}").contains("Life(EventSubject)"), "{once:?}");
    let least = leader.replace("Maximum", "Minimum");
    let (event, effects) = lowered(&triggered(&event(me, &least), "null")).expect("lowers");
    assert!(event.names_attacked(), "{event:?}");
    let Some(Effect::Intervening(Cond::OnEvent(once))) = effects.first() else {
        panic!("not tested once: {effects:?}");
    };
    assert_ne!(**once, Cond::DefenderHasMostLife);
}

/// CR 603.2, 119.3, 102.1: "whenever you lose life for the first time each
/// turn" lowers; a second time has no tally and refuses.
#[test]
fn a_first_life_loss_each_turn_lowers() {
    let loses = r#"{"Player":{"event":"LosesLife","objects":null,
        "players":{"args":{"kind":"AbilityController"},"kind":"One"}}}"#;
    assert_eq!(
        ev(&format!(r#"{{"FirstEachTurn":{loses}}}"#)),
        Ok(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::LosesLife(PlayerSet::One(PlayerRef::You))),
            1
        ))
    );
    assert_eq!(ev(&nth(loses, "Equal", "2")), Err("shape:nth each turn".to_owned()));
}

/// "An opponent loses life for the first time during each of their turns"
/// (CR 102.1, 119.3): the opponents who are also the active player. The event
/// is the opponents' first loss and the ability's leading test is that the
/// event's player is the active player; the pair outside a first-time loss
/// refuses.
#[test]
fn an_opponents_first_loss_in_their_turn_adds_the_active_test() {
    let set = r#"{"args":[{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},
        {"args":{"kind":"Active"},"kind":"One"}],"kind":"Intersection"}"#;
    let loses =
        format!(r#"{{"Player":{{"event":"LosesLife","objects":null,"players":{set}}}}}"#);
    let (event, effects) =
        lowered(&triggered(&format!(r#"{{"FirstEachTurn":{loses}}}"#), "null")).expect("lowers");
    assert_eq!(
        event,
        TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::LosesLife(PlayerSet::Opponents(PlayerRef::You))),
            1
        )
    );
    assert_eq!(
        effects.first(),
        Some(&Effect::Intervening(Cond::OnEvent(Box::new(
            Cond::ActivePlayerIs(PlayerRef::EventSubject)
        ))))
    );
    // Not first-time, not a loss of life, or with an intervening "if" of its own.
    assert!(lowered(&triggered(&loses, "null")).is_err());
    assert!(lowered(&triggered(&nth(&loses, "Equal", "2"), "null")).is_err());
    let draws = loses.replace("LosesLife", "Draws");
    assert!(lowered(&triggered(&format!(r#"{{"FirstEachTurn":{draws}}}"#), "null")).is_err());
    let iff = r#"{"args":{"kind":"AbilityController"},"kind":"PlayerIsActive"}"#;
    assert!(lowered(&triggered(&format!(r#"{{"FirstEachTurn":{loses}}}"#), iff)).is_err());
}

/// CR 603.2, 603.2c: "whenever you discard one or more cards for the first time each turn" is the first
/// batch of discards; a discard counted card by card has no such count and refuses.
#[test]
fn a_first_batch_of_discards_each_turn_lowers() {
    let discard = |grouping: &str| {
        format!(
            r#"{{"FirstEachTurn":{{"Discard":{{"cards":{{"kind":"Any"}},"grouping":"{grouping}","kind":"Any",
                "players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},"source_only":false}}}}}}"#
        )
    };
    let one = TriggerEvent::Discarded {
        players: PlayerSet::One(PlayerRef::You),
        cards: Filter::Any,
        cycled: false, by_player: false,
    };
    assert_eq!(
        ev(&discard("Player")),
        Ok(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::Batch(Box::new(one))),
            1
        ))
    );
    assert_eq!(
        ev(&discard("Card")),
        Err("shape:nth each turn".to_owned())
    );
}

/// CR 603.2, 121.2: the first and the second draw of a turn are two occurrences, so "your first or
/// second" may be two abilities; the same place twice is one.
#[test]
fn two_places_of_one_count_are_disjoint() {
    let nth = |n| {
        let draws = TriggerEvent::Draws(PlayerSet::One(PlayerRef::You));
        TriggerEvent::NthEachTurn(Box::new(draws), n)
    };
    let overlap = gx_front::lower::anyof::overlap;
    assert!(!overlap(&nth(1), &nth(2)));
    assert!(overlap(&nth(2), &nth(2)));
}

/// CR 603.2, 701.26a: "if it's the first time that creature has become tapped this turn" counts each
/// permanent's own taps, and the test of what it is goes onto the event; the same words around another
/// event refuse, and so does "the first time each turn" of any permanent's tap.
#[test]
fn the_first_tap_of_each_permanent_lowers() {
    let creature = r#"{"args":"Creature","kind":"CardType"}"#;
    let tap = |event: &str| format!(r#"{{"Object":{{"event":"{event}","objects":{{"kind":"Any"}}}}}}"#);
    let first = |event: &str| format!(r#"{{"FirstForObjectEachTurn":{}}}"#, tap(event));
    let each = TriggerEvent::NthEachTurn(Box::new(TriggerEvent::BecomesTapped(Filter::Any)), 1);
    assert_eq!(ev(&first("BecomesTapped")), Ok(each));
    assert_eq!(
        ev(&first("BecomesUntapped")),
        Err("EventSpec::FirstForObjectEachTurn".to_owned())
    );
    assert_eq!(
        ev(&format!(r#"{{"FirstEachTurn":{}}}"#, tap("BecomesTapped"))),
        Err("shape:nth each turn".to_owned())
    );
    let tested = format!(
        r#"{{"Filtered":{{"condition":{{"args":[{{"args":{{"filter":{creature},"object":{{"kind":"EventSubject"}}}},
            "kind":"ObjectMatches"}},{{"args":{{"kind":"AbilityController"}},"kind":"PlayerIsActive"}}],"kind":"AllOf"}},
            "event":{}}}}}"#,
        first("BecomesTapped")
    );
    let Ok((event, _)) = lowered(&triggered(&tested, "null")) else {
        panic!("a triggered ability");
    };
    let TriggerEvent::NthEachTurn(inner, 1) = event else {
        panic!("a first time: {event:?}");
    };
    assert!(matches!(*inner, TriggerEvent::BecomesTapped(f) if f != Filter::Any));
}

/// CR 700.4, 603.6c: "leaves the battlefield without dying" is an event of its own.
#[test]
fn leaving_without_dying_lowers() {
    let left = r#"{"Object":{"event":"LeavesWithoutDying","objects":{"kind":"Any"}}}"#;
    assert_eq!(ev(left), Ok(TriggerEvent::LeavesAlive(Filter::Any)));
}

/// CR 603.2, 122.6: "for the first time each turn" of one or more counters put on an object, each object's own.
#[test]
fn the_first_counters_on_each_permanent_lower() {
    let first = |change: &str| {
        format!(
            r#"{{"FirstForObjectEachTurn":{{"Batch":{{"count":null,"including":null,"per":"Subject","event":
            {{"Counters":{{"by":null,"change":"{change}","kind":{{"Named":"ChargeCounter"}},"objects":{{"kind":"Any"}}}}}}}}}}}}"#
        )
    };
    let put = TriggerEvent::CountersPut {
        objects: Filter::Any,
        counter: Some(gx_front::ir::effect::Counter::Charge),
        by: None,
    };
    assert_eq!(ev(&first("Put")), Ok(TriggerEvent::NthEachTurn(Box::new(put), 1)));
    assert_eq!(
        ev(&first("Removed")),
        Err("EventSpec::FirstForObjectEachTurn".to_owned())
    );
}
