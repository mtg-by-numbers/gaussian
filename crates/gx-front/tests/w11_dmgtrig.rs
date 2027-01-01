//! The dmgtrig family (`gx_front::lower::dmgtrig`): "whenever this deals combat damage
//! to a player" and its relatives lower to a damage event (CR 603.2, 510.2, 120.3).
//! The family edits this file alone.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::dmgtrig::{DamageEvent, Per, Recipients, Subject};
use gx_front::ir::filter::{CardType, Colour, Filter, ObjRef, PlayerRef, PlayerSet};
use gx_front::json::{Value, parse};
use gx_front::lower::{ability, dmgtrig};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const SRC: &str = r#"{"kind":"SameObject","args":{"kind":"Source"}}"#;
const ANY: &str = r#"{"kind":"Any"}"#;
const PLAYERS: &str = r#"{"Players":{"kind":"All"}}"#;
const BODY: &str = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"Draw",
    "args":{"players":{"kind":"All"},"amount":{"kind":"Constant","args":1}}}}}]}"#;

/// A damage `EventSpec` with the given members.
fn spec(sources: &str, recipients: &str, kind: &str, grouping: &str, subject: &str) -> String {
    // As the card data says it: no word on the source is any source, a kind alone a permanent (CR 109.2).
    let of = if sources == ANY { "Any" } else { "Permanent" };
    format!(
        r#"{{"Damage":{{"grouping":"{grouping}","kind":"{kind}","recipients":{recipients},
        "source_kind":"{of}","sources":{sources},"subject":"{subject}"}}}}"#
    )
}

fn lower(ev: &str) -> Result<DamageEvent, String> {
    match dmgtrig::event(&json(ev)).expect("taken")? {
        TriggerEvent::Damage(d) => Ok(*d),
        e => panic!("not a damage event: {e:?}"),
    }
}

fn refusal(ev: &str) -> String {
    lower(ev).expect_err("refused")
}

/// CR 603.2, 510.2: "whenever this deals combat damage to a player".
#[test]
fn this_deals_combat_damage_to_a_player() {
    let d = lower(&spec(SRC, PLAYERS, "Combat", "SourceRecipient", "Source")).unwrap();
    assert_eq!(
        d,
        DamageEvent {
            sources: Filter::SameObject(ObjRef::Source),
            recipients: Recipients::Players(PlayerSet::All),
            kind: gx_ir::dmgtrig::DamageKind::Combat,
            subject: Subject::Source,
            per: Per::SourceRecipient,
        }
    );
}

/// "Whenever a creature you control deals damage to an opponent" and "to a creature".
#[test]
fn any_damage_to_an_opponent_and_to_objects() {
    let opp = r#"{"Players":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}"#;
    let d = lower(&spec(
        r#"{"kind":"CardType","args":"Creature"}"#,
        opp,
        "Any",
        "SourceRecipient",
        "Source",
    ))
    .unwrap();
    assert_eq!(d.kind, gx_ir::dmgtrig::DamageKind::Any);
    assert_eq!(
        d.sources,
        Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Creature)])
    );
    assert_eq!(
        d.recipients,
        Recipients::Players(PlayerSet::Opponents(PlayerRef::You))
    );
    let o = r#"{"Objects":{"kind":"CardType","args":"Creature"}}"#;
    let d = lower(&spec(SRC, o, "Combat", "SourceRecipient", "Source")).unwrap();
    assert_eq!(
        d.recipients,
        Recipients::Objects(Filter::Type(CardType::Creature))
    );
}

/// "Whenever this is dealt damage" is the recipient's side of the same event.
#[test]
fn this_is_dealt_damage() {
    let o = format!(r#"{{"Objects":{SRC}}}"#);
    let d = lower(&spec(ANY, &o, "Any", "SourceRecipient", "Recipient")).unwrap();
    assert_eq!(d.subject, Subject::Recipient);
    assert_eq!(d.sources, Filter::Any);
    assert_eq!(
        d.recipients,
        Recipients::Objects(Filter::SameObject(ObjRef::Source))
    );
}

#[test]
fn any_recipient_is_either() {
    let d = lower(&spec(SRC, r#""Any""#, "Any", "SourceRecipient", "Source")).unwrap();
    assert_eq!(d.recipients, Recipients::Either);
    let both = r#"{"ObjectsAndPlayers":{"objects":{"kind":"Any"},"players":{"kind":"All"}}}"#;
    let d = lower(&spec(SRC, both, "Any", "SourceRecipient", "Source")).unwrap();
    assert_eq!(d.recipients, Recipients::Either);
}

/// CR 603.2, 510.2: damage grouped by recipient ("whenever one or more creatures you
/// control deal combat damage to a player", "whenever this is dealt damage").
#[test]
fn grouped_by_recipient() {
    let d = lower(&spec(ANY, PLAYERS, "Combat", "Recipient", "Source")).unwrap();
    assert_eq!(d.per, Per::Recipient);
    let o = format!(r#"{{"Objects":{SRC}}}"#);
    let d = lower(&spec(ANY, &o, "Any", "Recipient", "Recipient")).unwrap();
    assert_eq!((d.per, d.subject), (Per::Recipient, Subject::Recipient));
}

/// CR 603.2c, 510.2: damage grouped by source ("whenever this creature deals
/// damage", "whenever a creature you control deals combat damage").
#[test]
fn grouped_by_source() {
    let d = lower(&spec(SRC, r#""Any""#, "Any", "Source", "Source")).unwrap();
    assert_eq!(
        (d.per, d.subject, d.kind, d.recipients),
        (
            Per::Source,
            Subject::Source,
            gx_ir::dmgtrig::DamageKind::Any,
            Recipients::Either
        )
    );
    let d = lower(&spec(
        r#"{"kind":"CardType","args":"Creature"}"#,
        r#""Any""#,
        "Combat",
        "Source",
        "Source",
    ))
    .unwrap();
    assert_eq!(
        (d.per, d.subject, d.kind, d.recipients),
        (
            Per::Source,
            Subject::Source,
            gx_ir::dmgtrig::DamageKind::Combat,
            Recipients::Either
        )
    );
}

/// A whole ability: "whenever this is dealt damage, you gain that much life" lowers
/// `EventAmount` to `Expr::EventAmount` (CR 603.2, 120.3); outside a damage trigger's
/// body it refuses by its kind as before.
#[test]
fn that_much_lowers_in_a_damage_trigger_only() {
    let gain = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"GainLife",
        "args":{"players":{"kind":"One","args":{"kind":"AbilityController"}},
        "amount":{"kind":"EventAmount"}}}}}]}"#;
    let o = format!(r#"{{"Objects":{SRC}}}"#);
    let ev = spec(ANY, &o, "Any", "Recipient", "Recipient");
    let a = |ev: &str| {
        json(&format!(
            r#"{{"kind":"Triggered","args":{{"intervening_if":null,"limits":{{}},
            "announcement":{{"modes":null,"targets":[]}},"body":{gain},"event":{ev}}}}}"#
        ))
    };
    let lowered = format!("{:?}", ability::ability(&a(&ev)).expect("lowers"));
    assert!(lowered.contains("EventAmount"), "{lowered}");
    let upkeep = r#"{"Turn":{"players":{"kind":"One","args":{"kind":"AbilityController"}},
        "point":"UpkeepBegins"}}"#;
    assert_eq!(
        ability::ability(&a(upkeep)).err(),
        Some("Expr::EventAmount".to_owned())
    );
    assert_eq!(
        gx_front::lower::filter::number(&json(r#"{"kind":"EventAmount"}"#)).err(),
        Some("Expr::EventAmount".to_owned())
    );
}

/// Refusals by name: a chosen target, an event object, other kinds and groupings.
#[test]
fn refusals_by_shape() {
    assert_eq!(
        refusal(&spec(SRC, PLAYERS, "Combat", "Turn", "Source")),
        "shape:damage grouping"
    );
    assert_eq!(
        refusal(&spec(SRC, PLAYERS, "Excess", "SourceRecipient", "Source")),
        "DamageKind::Excess"
    );
    assert_eq!(
        refusal(&spec(
            SRC,
            r#"{"Target":{"index":0,"slot":0}}"#,
            "Any",
            "SourceRecipient",
            "Recipient"
        )),
        "shape:damage refers to event"
    );
    let cand = r#"{"kind":"SameObject","args":{"kind":"Candidate"}}"#;
    assert!(
        refusal(&spec(
            ANY,
            &format!(r#"{{"Objects":{cand}}}"#),
            "Any",
            "SourceRecipient",
            "Recipient"
        ))
        .contains("ObjectRef")
    );
    let partial = r#"{"ObjectsAndPlayers":{"objects":{"kind":"CardType","args":"Creature"},"players":{"kind":"All"}}}"#;
    assert_eq!(
        refusal(&spec(SRC, partial, "Any", "SourceRecipient", "Source")),
        "shape:damage recipients"
    );
    // CR 112.1, 113.7: the source as a spell is one more test on it; any other source is read as it is.
    let spell = spec(
        r#"{"kind":"Color","args":"Red"}"#,
        PLAYERS,
        "Any",
        "SourceRecipient",
        "Source",
    )
    .replace("Permanent", "Spell");
    let sources = |json: &str| lower(json).expect("the event lowers").sources;
    let red = Filter::Colour(Colour::R);
    assert_eq!(
        sources(&spell),
        Filter::AllOf(vec![Filter::Spell, red.clone()])
    );
    assert_eq!(sources(&spell.replace("Spell", "Any")), red);
    assert_eq!(
        refusal(&spell.replace("Spell", "Emblem")),
        "shape:damage source kind"
    );
    let any = spec(ANY, PLAYERS, "Any", "SourceRecipient", "Source").replace("Permanent", "Any");
    assert!(lower(&any).is_ok(), "an untested source of any kind");
}

#[test]
fn other_events_are_left_alone() {
    assert!(
        dmgtrig::event(&json(
            r#"{"Object":{"event":"Attacks","objects":{"kind":"Any"}}}"#
        ))
        .is_none()
    );
}

/// A whole triggered ability lowers through `ability::ability` to a `Damage` event.
#[test]
fn the_ability_lowers_end_to_end() {
    let ev = spec(SRC, PLAYERS, "Combat", "SourceRecipient", "Source");
    let a = json(&format!(
        r#"{{"kind":"Triggered","args":{{"intervening_if":null,"limits":{{}},
            "announcement":{{"modes":null,"targets":[]}},"body":{BODY},"event":{ev}}}}}"#
    ));
    match ability::ability(&a).expect("lowers") {
        Ability::Triggered {
            event: TriggerEvent::Damage(d),
            ..
        } => assert_eq!(d.kind, gx_ir::dmgtrig::DamageKind::Combat),
        a => panic!("{a:?}"),
    }
}

/// CR 109.5, 603.2: "that player" of damage to an opponent is the damaged one; of damage to "you" it
/// is not, whatever the grouping, so the shape refuses.
#[test]
fn that_player_of_damage_to_you_refuses() {
    let lose = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"GainLife",
        "args":{"players":{"kind":"One","args":{"kind":"EventSubject"}},
        "amount":{"kind":"Constant","args":1}}}}}]}"#;
    let lowers = |of: &str, grouping: &str| {
        let to =
            format!(r#"{{"Players":{{"kind":"{of}","args":{{"kind":"AbilityController"}}}}}}"#);
        let ev = spec(ANY, &to, "Any", grouping, "Source");
        ability::ability(&json(&format!(
            r#"{{"kind":"Triggered","args":{{"intervening_if":null,"limits":{{}},
            "announcement":{{"modes":null,"targets":[]}},"body":{lose},"event":{ev}}}}}"#
        )))
    };
    for grouping in ["SourceRecipient", "Recipient"] {
        assert_eq!(
            lowers("One", grouping).err(),
            Some("shape:damage trigger names its player".to_owned())
        );
        let other = format!("{:?}", lowers("OpponentsOf", grouping).expect("lowers"));
        assert!(other.contains("EventSubject"), "{other}");
    }
}

/// CR 510.2, 603.2c, 608.2c: "those creatures" of a combat damage trigger grouped by
/// recipient about the source is the event group; every other use refuses by its kind.
#[test]
fn those_creatures_of_a_recipient_group() {
    let put = |set: &str| {
        format!(
            r#"{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"PutCounters",
            "args":{{"placements":[{{"amount":{{"kind":"Constant","args":1}},
            "kind":{{"PowerToughness":[1,1]}},"recipients":{{"kind":"Objects","args":{set}}},
            "selection":null}}]}}}}}}}}]}}"#
        )
    };
    let damage = r#"{"kind":"Damage","args":"Source"}"#;
    let ab = |body: &str, ev: &str| {
        json(&format!(
            r#"{{"kind":"Triggered","args":{{"intervening_if":null,"limits":{{}},
            "announcement":{{"modes":null,"targets":[]}},"body":{body},"event":{ev}}}}}"#
        ))
    };
    let by_recipient = spec(ANY, PLAYERS, "Combat", "Recipient", "Source");
    let lowered = ability::ability(&ab(&put(damage), &by_recipient)).expect("lowers");
    assert!(format!("{lowered:?}").contains("EventGroup"), "{lowered:?}");
    // The recipients of the damage, and any other grouping, stay refused by kind.
    let recipients = r#"{"kind":"Damage","args":"Recipients"}"#;
    assert_eq!(
        ability::ability(&ab(&put(recipients), &by_recipient)).err(),
        Some("ObjectSet::Damage".to_owned())
    );
    let one = spec(ANY, PLAYERS, "Combat", "SourceRecipient", "Source");
    assert_eq!(
        ability::ability(&ab(&put(damage), &one)).err(),
        Some("ObjectSet::Damage".to_owned())
    );
    let upkeep = r#"{"Turn":{"players":{"kind":"One","args":{"kind":"AbilityController"}},
        "point":"UpkeepBegins"}}"#;
    assert_eq!(
        ability::ability(&ab(&put(damage), upkeep)).err(),
        Some("ObjectSet::Damage".to_owned())
    );
}

/// CR 603.2, 120.3: a body that names the damaged object lowers about the
/// recipient; a tested source is the pair's other object, and a body that reads
/// a source which is not the ability's own refuses by name.
#[test]
fn that_creature_is_the_damaged_object() {
    const HIT: &str = r#"{"kind":"One","args":{"kind":"Damage","args":"Recipient"}}"#;
    const DEALER: &str = r#"{"kind":"One","args":{"kind":"EventSubject"}}"#;
    let destroy = |sets: &[&str]| {
        let ops: Vec<String> = sets
            .iter()
            .map(|s| {
                format!(
                    r#"{{"kind":"Effect","args":{{"operation":{{"kind":"Destroy",
                    "args":{{"objects":{s},"regeneration":true}}}}}}}}"#
                )
            })
            .collect();
        format!(r#"{{"instructions":[{}]}}"#, ops.join(","))
    };
    let creature = r#"{"Objects":{"kind":"CardType","args":"Creature"}}"#;
    let lower = |sources: &str, per: &str, sets: &[&str]| {
        let (ev, body) = (
            spec(sources, creature, "Combat", per, "Source"),
            destroy(sets),
        );
        ability::ability(&json(&format!(
            r#"{{"kind":"Triggered","args":{{"intervening_if":null,"limits":{{}},
            "announcement":{{"modes":null,"targets":[]}},"body":{body},"event":{ev}}}}}"#
        )))
    };
    let own = lower(SRC, "SourceRecipient", &[HIT, DEALER]).expect("lowers");
    let Ability::Triggered { event, body } = own else {
        panic!("a trigger");
    };
    let TriggerEvent::Damage(d) = event else {
        panic!("{event:?}");
    };
    assert_eq!(d.subject, Subject::Recipient);
    assert_eq!(d.sources, Filter::SameObject(ObjRef::Source));
    let said = format!("{:?}", body.effects);
    assert!(
        said.contains("EventGroup") && said.contains("One(Source)"),
        "{said}"
    );

    let beast = r#"{"kind":"Subtype","args":"Beast"}"#;
    let tested = lower(beast, "SourceRecipient", &[HIT]).expect("lowers");
    let Ability::Triggered { event, .. } = tested else {
        panic!("a trigger");
    };
    let TriggerEvent::PairOther(inner, other) = event else {
        panic!("{event:?}");
    };
    assert_eq!(other, Filter::Subtype("Beast".into()));
    assert!(matches!(&*inner, TriggerEvent::Damage(d) if d.sources == Filter::Any));

    let refused = |r: Result<Ability, String>| r.expect_err("refused");
    // CR 603.2, 608.2h: a source that may be any object is the event's other object, beside the
    // recipient or alone; damage of several sources names no one of them.
    let any = r#"{"kind":"Any"}"#;
    for (sources, sets) in [(beast, &[HIT, DEALER][..]), (any, &[DEALER][..])] {
        let Ability::Triggered { event, body } =
            lower(sources, "SourceRecipient", sets).expect("lowers")
        else {
            panic!("a trigger");
        };
        assert_eq!(
            sources == beast,
            matches!(event, TriggerEvent::PairOther(..))
        );
        let said = format!("{:?}", body.effects);
        assert!(said.contains("One(EventOther)"), "{said}");
        assert_eq!(sources == beast, said.contains("EventGroup"), "{said}");
    }
    assert_eq!(
        refused(lower(any, "Recipient", &[DEALER])),
        "shape:damage trigger names its source"
    );
    // A tested source keeps its event, which has no row in the compiler.
    let both = lower(beast, "SourceRecipient", &[DEALER]).expect("lowers");
    assert!(
        matches!(both, Ability::Triggered { event: TriggerEvent::Damage(d), .. }
        if d.subject == Subject::Source && d.sources == other)
    );
    assert_eq!(
        refused(lower(SRC, "Source", &[HIT])),
        "shape:damage recipients of one source"
    );
}

/// CR 603.2c, 120.2: "one or more creatures deal damage to one or more players" is a batch, and
/// noncombat damage is a kind of its own.
#[test]
fn a_batch_of_damage_and_noncombat_damage() {
    let ev = json(&spec(SRC, PLAYERS, "Noncombat", "Batch", "Source"));
    match dmgtrig::event(&ev).expect("taken").expect("lowers") {
        TriggerEvent::Batch(inner) => match *inner {
            TriggerEvent::Damage(d) => {
                assert_eq!(d.kind, gx_ir::dmgtrig::DamageKind::Noncombat);
                assert_eq!(d.per, Per::SourceRecipient);
            }
            e => panic!("{e:?}"),
        },
        e => panic!("{e:?}"),
    }
}

/// CR 603.2c, 608.2h: "equal to the number of opponents dealt damage this way" is the batch's own
/// number, "that much" damage of a batch is not read, and the number means nothing to any other
/// damage trigger.
#[test]
fn the_players_a_batch_was_dealt_to_are_counted_in_its_body_alone() {
    let count = r#"{"kind":"CountPlayers","args":{"kind":"DamageRecipients"}}"#;
    let gain = |grouping: &str, amount: &str| {
        let ev = spec(SRC, PLAYERS, "Combat", grouping, "Source");
        let body = format!(
            r#"{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"GainLife",
            "args":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},
            "amount":{amount}}}}}}}}}]}}"#
        );
        let a = json(&format!(
            r#"{{"kind":"Triggered","args":{{"intervening_if":null,"limits":{{}},
            "announcement":{{"modes":null,"targets":[]}},"body":{body},"event":{ev}}}}}"#
        ));
        ability::ability(&a).map(|a| format!("{a:?}"))
    };
    let counted = gain("Batch", count).expect("counts the players");
    assert!(counted.contains("EventAmount"), "{counted}");
    let elsewhere = gain("SourceRecipient", count).expect_err("one player each");
    assert_eq!(elsewhere, "Expr::CountPlayers");
    let much = gain("Batch", r#"{"kind":"EventAmount"}"#).expect_err("no total");
    assert_eq!(much, "Expr::EventAmount");
}
