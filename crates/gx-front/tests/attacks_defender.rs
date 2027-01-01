//! The attack-event family (`gx_front::lower::atkdef`; CR 508.3a, 603.2, 608.2h):
//! "whenever a creature attacks you", alone or "or a planeswalker you
//! control", lowers to `TriggerEvent::AttacksDefender`; every other shape of
//! the `Attack` event refuses by shape, and the body of such a trigger reads
//! "its controller" as `PlayerRef::ControllerOf(ObjRef::EventSubject)` so the
//! attacking creature's controller is read at resolution time (or via LKI if
//! it departed).

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::effect::{Effect, Players, Target, TargetKind};
use gx_front::ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Relation, Zone};
use gx_front::ir::flow::Cond;
use gx_front::ir::value::{Cmp, Value as Num};
use gx_front::json::{Value, parse};
use gx_front::lower::{ability, anyof};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The ability's own controller, as the release writes "you".
const YOU: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;

/// `ControllerOf(EventSubject)`: "its controller", the object the event names.
const ITS_CONTROLLER: &str = r#"{"args":{"kind":"EventSubject"},"kind":"ControllerOf"}"#;

/// "Whenever a creature attacks <defenders>", with body `body`.
fn attacked(defenders: &str, body: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Triggered","args":{{
            "intervening_if":null,"limits":{{}},
            "announcement":{{"modes":null,"targets":[]}},
            "body":{{"instructions":[{body}]}},
            "event":{{"Attack":{{
                "attackers":{{"args":"Creature","kind":"CardType"}},
                "by":null,
                "defenders":{defenders}}}}}}}}}"#
    ))
}

/// One body instruction: `LoseLife` naming player set `players`.
fn lose_life(players: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"operation":{{"kind":"LoseLife",
            "args":{{"amount":{{"kind":"Constant","args":1}},"players":{players}}}}}}}}}"#
    )
}

fn triggered(ability_json: &Value) -> (TriggerEvent, Vec<Effect>) {
    match ability::ability(ability_json).expect("the ability lowers") {
        Ability::Triggered { event, body } => (event, body.effects),
        other => panic!("not a trigger: {other:?}"),
    }
}

fn refusal(ability_json: &Value) -> String {
    ability::ability(ability_json).expect_err("refused")
}

/// CR 508.3a: "whenever a creature attacks you".
#[test]
fn attacks_you_lowers_to_the_attackers_filter() {
    let (event, effects) = triggered(&attacked(
        &format!(r#"{{"Players":{YOU}}}"#),
        &lose_life(YOU),
    ));
    assert_eq!(
        event,
        TriggerEvent::AttacksDefender {
            attackers: Filter::Type(CardType::Creature),
            walkers: false,
        }
    );
    assert_eq!(
        effects,
        [Effect::LoseLife(
            PlayerSet::One(PlayerRef::You),
            Num::Fixed(1)
        )]
    );
}

/// CR 508.3a: "or a planeswalker you control" is the second wording.
#[test]
fn attacks_you_or_a_planeswalker_lowers_with_walkers() {
    let (event, _) = triggered(&attacked(
        &format!(r#"{{"PlayersAndPlaneswalkers":{YOU}}}"#),
        &lose_life(YOU),
    ));
    assert_eq!(
        event,
        TriggerEvent::AttacksDefender {
            attackers: Filter::Type(CardType::Creature),
            walkers: true,
        }
    );
}

/// CR 508.3a, 608.2h: "its controller" on an attack trigger reads the
/// attacking creature's controller at resolution time (or LKI if departed),
/// not the active player at trigger time.
#[test]
fn its_controller_reads_the_attacking_creature() {
    let (_, effects) = triggered(&attacked(
        &format!(r#"{{"PlayersAndPlaneswalkers":{YOU}}}"#),
        &lose_life(&format!(r#"{{"args":{ITS_CONTROLLER},"kind":"One"}}"#)),
    ));
    assert_eq!(
        effects,
        [Effect::LoseLife(
            PlayerSet::One(PlayerRef::ControllerOf(ObjRef::EventSubject)),
            Num::Fixed(1)
        )]
    );
}

/// Outside a single-object trigger, `ControllerOf(EventSubject)` keeps its
/// kind refusal: a step trigger has no object event subject.
#[test]
fn its_controller_outside_an_attack_trigger_still_refuses() {
    let other = json(&format!(
        r#"{{"kind":"Triggered","args":{{
            "intervening_if":null,"limits":{{}},
            "announcement":{{"modes":null,"targets":[]}},
            "body":{{"instructions":[{}]}},
            "event":{{"Turn":{{"point":"UpkeepBegins","players":{{"kind":"All"}}}}}}}}}}"#,
        lose_life(&format!(r#"{{"args":{ITS_CONTROLLER},"kind":"One"}}"#))
    ));
    assert_eq!(refusal(&other), "ObjectRef::EventSubject");
}

/// CR 508.3a: a test on the attacking player is another event.
#[test]
fn an_attack_by_named_player_refuses() {
    let v = json(&format!(
        r#"{{"kind":"Triggered","args":{{
            "intervening_if":null,"limits":{{}},
            "announcement":{{"modes":null,"targets":[]}},
            "body":{{"instructions":[{}]}},
            "event":{{"Attack":{{
                "attackers":{{"args":"Creature","kind":"CardType"}},
                "by":{YOU},
                "defenders":{{"Players":{YOU}}}}}}}}}}}"#,
        lose_life(YOU)
    ));
    assert_eq!(refusal(&v), "shape:attack by");
}

/// CR 508.3a, 508.7a: "attacks one of your opponents" is the plain attack of a creature that
/// attacks one; the player it was declared attacking refuses by name.
#[test]
fn an_attack_on_an_opponent_tests_whom_it_attacks() {
    let opponents = r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#;
    let that = r#"{"args":{"kind":"EventSubject"},"kind":"One"}"#;
    let creature = || Filter::Type(CardType::Creature);
    for (k, at) in [
        ("Players", Filter::AttackingPlayer(Relation::Opponent)),
        (
            "PlayersAndPlaneswalkers",
            Filter::AttackingPlayerOrWalker(Relation::Opponent),
        ),
    ] {
        let on = |who: &str| attacked(&format!(r#"{{"{k}":{opponents}}}"#), &lose_life(who));
        let (event, _) = triggered(&on(YOU));
        assert_eq!(
            event,
            TriggerEvent::Attacks(Filter::AllOf(vec![creature(), at]))
        );
        // "That player" is the one attacked (CR 508.3a): the event says whose it is.
        let (event, effects) = triggered(&on(that));
        assert!(event.names_attacked(), "{event:?}");
        let subject = PlayerSet::One(PlayerRef::EventSubject);
        assert_eq!(effects, [Effect::LoseLife(subject, Num::Fixed(1))]);
    }
}

/// Any player's creature may attack you, so "a player" is not "an opponent" (CR 802.2): it is you or one.
#[test]
fn another_defender_set_refuses() {
    let (event, _) = triggered(&attacked(r#"{"Players":{"kind":"All"}}"#, &lose_life(YOU)));
    assert_eq!(event, TriggerEvent::Attacks(any_player()));
    for defenders in [
        r#"{"PlayersAndPlaneswalkers":{"kind":"All"}}"#,
        r#"{"Objects":{"kind":"Any"}}"#,
    ] {
        let v = attacked(defenders, &lose_life(YOU));
        assert_eq!(refusal(&v), "shape:attack defenders", "{defenders}");
    }
    // CR 508.3a: whomever it attacks, a creature attacking is heard.
    let (event, _) = triggered(&attacked(r#""Any""#, &lose_life(YOU)));
    assert_eq!(event, TriggerEvent::Attacks(Filter::Type(CardType::Creature)));
}

/// A creature that attacks a player, whoever that is.
fn any_player() -> Filter {
    Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::AnyOf(vec![
            Filter::AttackingPlayer(Relation::You),
            Filter::AttackingPlayer(Relation::Opponent),
        ]),
    ])
}

/// An unread key on the event refuses rather than being dropped.
#[test]
fn an_unread_event_key_refuses() {
    let v = json(&format!(
        r#"{{"kind":"Triggered","args":{{
            "intervening_if":null,"limits":{{}},
            "announcement":{{"modes":null,"targets":[]}},
            "body":{{"instructions":[{}]}},
            "event":{{"Attack":{{
                "attackers":{{"args":"Creature","kind":"CardType"}},
                "by":null,"mode":"Each",
                "defenders":{{"Players":{YOU}}}}}}}}}}}"#,
        lose_life(YOU)
    ));
    assert_eq!(refusal(&v), "shape:attack key");
}

/// CR 508.3a, 508.3b, 603.2c: whole-batch and single-defender ("you") attack
/// batches lower to `Batch(AttacksDefender)`, counted `by: null` batches lower
/// to `AttacksWith`, and counted defender batches to `AttacksEachDefender`.
#[test]
fn batch_around_attacks_defender_lowers_whole_and_single_defender() {
    let mk = |per: &str, count: &str, by: &str, def: &str| {
        json(&format!(
            r#"{{"kind":"Triggered","args":{{"intervening_if":null,"limits":{{}},"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{}]}},"event":{{"Batch":{{"per":"{per}","count":{count},"including":null,"event":{{"Attack":{{"attackers":{{"args":"Creature","kind":"CardType"}},"by":{by},"defenders":{def}}}}}}}}}}}}}"#,
            lose_life(YOU)
        ))
    };
    let you_def = format!(r#"{{"Players":{YOU}}}"#);
    let opp = r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#;
    let want = TriggerEvent::Batch(Box::new(TriggerEvent::AttacksDefender {
        attackers: Filter::Type(CardType::Creature),
        walkers: false,
    }));
    for (per, by) in [("Whole", "null"), ("Defender", "null"), ("Defender", opp)] {
        assert_eq!(triggered(&mk(per, "null", by, &you_def)).0, want);
    }
    let two = r#"["GreaterOrEqual",{"kind":"Constant","args":2}]"#;
    assert_eq!(
        triggered(&mk("Whole", two, "null", r#""Any""#)).0,
        TriggerEvent::AttacksWith {
            players: PlayerSet::All,
            attackers: Filter::Type(CardType::Creature),
            min: 2,
        }
    );
    // Every player attacked is `tests/attacks_player.rs`'s (#4403).
    assert_eq!(
        triggered(&mk("Defender", "null", "null", r#"{"Players":{"kind":"All"}}"#)).0,
        TriggerEvent::AttacksPlayer {
            attackers: Filter::Type(CardType::Creature),
            min: 1,
        }
    );
    // CR 508.3b, 603.2c: two or more that attack one defender, here you.
    assert_eq!(
        triggered(&mk("Defender", two, "null", &you_def)).0,
        TriggerEvent::AttacksEachDefender {
            attackers: Filter::Type(CardType::Creature),
            min: 2,
            players: PlayerSet::One(PlayerRef::You),
            walkers: false,
        }
    );
}

/// An attack trigger may carry a target (CR 603.1): the target list is
/// lowered with the same event, so it compiles to the declared spec.
#[test]
fn an_attack_trigger_with_a_target_lowers() {
    let v = json(&format!(
        r#"{{"kind":"Triggered","args":{{
            "intervening_if":null,"limits":{{}},
            "announcement":{{"modes":null,"targets":[{{
                "slot":0,
                "kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},
                "filter":{{"kind":"CardType","args":"Creature"}},
                "count":{{"Exactly":{{"kind":"Constant","args":1}}}},
                "chooser":null,"constraints":[],"distribute":null,"players":null
            }}]}},
            "body":{{"instructions":[{}]}},
            "event":{{"Attack":{{
                "attackers":{{"args":"Creature","kind":"CardType"}},
                "by":null,
                "defenders":{{"PlayersAndPlaneswalkers":{YOU}}}}}}}}}}}"#,
        lose_life(YOU)
    ));
    let Ability::Triggered { body, .. } = ability::ability(&v).expect("lowers") else {
        panic!("not a trigger");
    };
    assert_eq!(
        body.targets,
        [Target {
            kind: TargetKind::Object(Zone::Battlefield),
            filter: Filter::Type(CardType::Creature),
            players: Players::All,
        }]
    );
}

/// CR 603.2c: "whenever a creature attacks or a creature attacks you" could
/// match one declaration twice, so the pair is never lowered as two
/// alternatives ([`gx_front::lower::anyof`] reads one engine event for both).
#[test]
fn an_any_of_a_plain_attack_and_a_defender_refuses() {
    // The parser writes an any-of event as one `AnyOf` key holding the
    // alternatives.
    let any = format!(
        r#"{{"AnyOf":[
            {{"Object":{{"event":"Attacks",
                "objects":{{"args":"Creature","kind":"CardType"}}}}}},
            {{"Attack":{{
                "attackers":{{"args":"Creature","kind":"CardType"}},
                "by":null,
                "defenders":{{"Players":{YOU}}}}}}}]}}"#
    );
    let v = json(&format!(
        r#"{{"kind":"Triggered","args":{{
            "intervening_if":null,"limits":{{}},
            "announcement":{{"modes":null,"targets":[]}},
            "body":{{"instructions":[{}]}},
            "event":{any}}}}}"#,
        lose_life(YOU)
    ));
    let err = anyof::abilities(&v)
        .expect("taken")
        .expect_err("the pair overlaps");
    assert_eq!(err, "shape:any of overlap");
}

/// CR 508.3a, 508.1b, 506.2, 603.2: an attack by the source at a player who
/// controls at least N of a filter lowers to `Attacks(Source)` plus a
/// declaration-time `Cond::DefenderCount`, and one by any creature to an attack on a
/// player with the same condition; a `by` or a planeswalker defender set still refuses.
#[test]
fn defender_count_attack_lowers_and_rejects_other_shapes() {
    let matching = r#"{"args":{"binding":0,"condition":{"args":{
        "left":{"args":{"args":{
            "filter":{"args":[
                {"args":"Land","kind":"CardType"},
                {"args":{"args":{"args":0,"kind":"Bound"},"kind":"One"},"kind":"ControlledBy"}
            ],"kind":"AllOf"},
            "kind":"Permanent","scope":{"Shared":"Battlefield"}
        },"kind":"Zone"},"kind":"CountObjects"},
        "test":{"args":{"comparison":"GreaterOrEqual","value":{"args":8,"kind":"Constant"}},"kind":"Compare"}
    },"kind":"Compare"}},"kind":"Matching"}"#;
    let mk = |attackers: &str, by: &str, defenders: &str| {
        json(&format!(
            r#"{{"kind":"Triggered","args":{{
                "intervening_if":null,"limits":{{}},
                "announcement":{{"modes":null,"targets":[]}},
                "body":{{"instructions":[{}]}},
                "event":{{"Attack":{{"attackers":{attackers},"by":{by},"defenders":{defenders}}}}}}}}}"#,
            lose_life(YOU)
        ))
    };
    let me = r#"{"args":{"kind":"Source"},"kind":"SameObject"}"#;
    let players = format!(r#"{{"Players":{matching}}}"#);
    let (event, effects) = triggered(&mk(me, "null", &players));
    assert_eq!(event, TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)));
    let want = Filter::AllOf(vec![
        Filter::Zone(Zone::Battlefield),
        Filter::AllOf(vec![
            Filter::Permanent,
            Filter::AllOf(vec![
                Filter::Type(CardType::Land),
                Filter::Controller(Relation::You),
            ]),
        ]),
    ]);
    assert_eq!(
        effects.first(),
        Some(&Effect::Intervening(Cond::OnEvent(Box::new(
            Cond::DefenderCount(want, Cmp::Ge, Num::Fixed(8))
        ))))
    );
    // A `by` or a planeswalker set still refuses.
    assert_eq!(refusal(&mk(me, YOU, &players)), "shape:attack by");
    let any = r#"{"args":"Creature","kind":"CardType"}"#;
    let (event, effects) = triggered(&mk(any, "null", &players));
    assert_eq!(event, TriggerEvent::Attacks(any_player()));
    assert!(matches!(effects.first(), Some(Effect::Intervening(Cond::OnEvent(_)))), "{effects:?}");
    let walkers = format!(r#"{{"PlayersAndPlaneswalkers":{matching}}}"#);
    assert_eq!(refusal(&mk(me, "null", &walkers)), "PlayerSet::Matching");
}
