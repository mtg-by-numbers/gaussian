//! The counted attack declaration's lowering (M1Z-14; CR 508.1, 508.3a,
//! 508.3d): `Batch { count, event: Attack { by: set, defenders: Any } }` lowers
//! to `TriggerEvent::AttacksWith`, "one or more" when the count is null; any
//! other count, defender, `per` or `including` refuses by shape, and a batch
//! whose `by` is null keeps today's lowering.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{CardType, Filter, PlayerRef, PlayerSet, Relation};
use gx_front::ir::flow::Cond;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

/// An enchantment whose one trigger waits for `event` and draws a card.
fn card(event: &str) -> FaceRec {
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Enchantment"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":2}}]}},"abilities":[{{"kind":"Triggered","args":{{"event":{event},"body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"Draw","args":{{"amount":{{"kind":"Constant","args":1}},"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}}}}}}}]}}}}}}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(body.as_bytes()).expect("card json"),
    }
}

/// The batch event with these members.
fn batch(count: &str, by: &str, defenders: &str, per: &str, including: &str) -> String {
    format!(
        r#"{{"Batch":{{"count":{count},"event":{{"Attack":{{"attackers":{{"kind":"CardType","args":"Creature"}},"by":{by},"defenders":{defenders}}}}},"including":{including},"per":"{per}"}}}}"#
    )
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const OTHERS: &str = r#"{"kind":"OthersThan","args":{"kind":"AbilityController"}}"#;
const TWO: &str = r#"["GreaterOrEqual",{"kind":"Constant","args":2}]"#;

/// The lowered trigger event, or the refusal.
fn event(ev: &str) -> Result<TriggerEvent, String> {
    let c = lower::lower(&card(ev))?;
    match &c.abilities[..] {
        [Ability::Triggered { event, .. }] => Ok(event.clone()),
        other => panic!("one trigger expected, got {other:?}"),
    }
}

fn with(players: PlayerSet, min: u8) -> TriggerEvent {
    TriggerEvent::AttacksWith {
        players,
        attackers: Filter::Type(CardType::Creature),
        min,
    }
}

/// CR 508.1, 508.3a: "you attack with two or more creatures" and "another
/// player attacks with two or more creatures" (every other seat, CR 102.3).
#[test]
fn a_counted_declaration_lowers_with_its_player_and_count() {
    assert_eq!(
        event(&batch(TWO, YOU, r#""Any""#, "Whole", "null")),
        Ok(with(PlayerSet::One(PlayerRef::You), 2))
    );
    assert_eq!(
        event(&batch(TWO, OTHERS, r#""Any""#, "Whole", "null")),
        Ok(with(PlayerSet::Opponents(PlayerRef::You), 2))
    );
}

/// CR 508.3d: with no count, "whenever you attack with one or more" is a
/// count of one.
#[test]
fn no_count_is_one_or_more() {
    assert_eq!(
        event(&batch("null", YOU, r#""Any""#, "Whole", "null")),
        Ok(with(PlayerSet::One(PlayerRef::You), 1))
    );
}

/// CR 508.3e: "attacks one or more of your opponents" is an attack with a creature that attacks one of them;
/// their planeswalkers count only where the words name them.
#[test]
fn an_attack_on_your_opponents_tests_whom_each_creature_attacks() {
    let all = r#"{"kind":"All"}"#;
    let on = |k: &str| {
        let who = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
        event(&batch(
            "null",
            all,
            &format!(r#"{{"{k}":{who}}}"#),
            "Whole",
            "null",
        ))
    };
    let want = |at: Filter| {
        Ok(TriggerEvent::AttacksWith {
            players: PlayerSet::All,
            attackers: Filter::AllOf(vec![Filter::Type(CardType::Creature), at]),
            min: 1,
        })
    };
    let one = Relation::Opponent;
    assert_eq!(on("Players"), want(Filter::AttackingPlayer(one)));
    assert_eq!(
        on("PlayersAndPlaneswalkers"),
        want(Filter::AttackingPlayerOrWalker(one))
    );
}

/// CR 508.3c: "you attack with [a creature]" is that creature of yours attacking; with "this creature
/// and/or your commander" it is one event for both.
#[test]
fn attacking_with_a_creature_is_its_attack() {
    let on = |f: &str| {
        event(&format!(
            r#"{{"Attack":{{"attackers":{f},"by":{YOU},"defenders":"Any"}}}}"#
        ))
    };
    let commander = r#"{"kind":"State","args":"Commander"}"#;
    let Ok(TriggerEvent::Attacks(Filter::AllOf(v))) = on(commander) else {
        panic!("{:?}", on(commander));
    };
    assert_eq!(v.last(), Some(&Filter::Controller(Relation::You)));
    let me = r#"{"kind":"SameObject","args":{"kind":"Source"}}"#;
    let either = format!(r#"{{"kind":"AnyOf","args":[{commander},{me}]}}"#);
    let Ok(TriggerEvent::AttacksWith { players, min, .. }) = on(&either) else {
        panic!("{:?}", on(&either));
    };
    assert_eq!((players, min), (PlayerSet::One(PlayerRef::You), 1));
}

/// CR 508.3d, 603.2: "with creatures with total power 6 or greater" is an attack, with the power as a
/// condition of the event alone; any other quality of the group refuses.
#[test]
fn an_attack_of_total_power_is_a_condition_of_the_event() {
    let on = |form: &str| {
        let least = r#"["GreaterOrEqual",{"kind":"Constant","args":6}]"#;
        lower::lower(&card(&format!(
            r#"{{"AttacksAsGroup":{{"attackers":{{"kind":"CardType","args":"Creature"}},"by":{YOU},"group":{{"kind":"Term","args":{{"family":"GroupFilter","form":"{form}","operands":[{{"kind":"Comparison","args":{least}}}]}}}}}}}}"#
        )))
    };
    let c = on("TotalPowerIs").expect("lowers");
    let [Ability::Triggered { event, body }] = &c.abilities[..] else {
        panic!("{:?}", c.abilities);
    };
    assert_eq!(*event, with(PlayerSet::One(PlayerRef::You), 1));
    let lead = &body.effects[0];
    assert!(
        matches!(lead, Effect::Intervening(Cond::OnEvent(_))),
        "{lead:?}"
    );
    assert_eq!(
        on("AllShareType").err(),
        Some("shape:attacks as group".into())
    );
}

/// CR 508.3a, 603.2c: an attack with exactly two is asked of the whole declaration.
#[test]
fn an_exact_count_is_asked_of_the_whole_attack() {
    let exactly = r#"["Equal",{"kind":"Constant","args":2}]"#;
    let got = event(&batch(exactly, YOU, r#""Any""#, "Whole", "null"));
    let test = gx_front::ir::ability::WholeAttack::Exactly(2);
    assert!(matches!(&got, Ok(TriggerEvent::AttacksWhole { test: t, .. }) if *t == test), "{got:?}");
}

/// Any other count, defender, `per` or `including` refuses by shape.
#[test]
fn every_other_shape_refuses() {
    let zero = r#"["GreaterOrEqual",{"kind":"Constant","args":0}]"#;
    let you_def = r#"{"Players":{"kind":"One","args":{"kind":"AbilityController"}}}"#;
    for (ev, why) in [
        (
            batch(zero, YOU, r#""Any""#, "Whole", "null"),
            "attacks with count",
        ),
        (
            batch(TWO, YOU, you_def, "Whole", "null"),
            "attacks with defenders",
        ),
        (
            batch(TWO, YOU, r#""Any""#, "Defender", "null"),
            "attacks with batch",
        ),
        (
            batch(TWO, YOU, r#""Any""#, "Whole", r#"{"kind":"Source"}"#),
            "attacks with batch",
        ),
    ] {
        let err = event(&ev).expect_err("refused");
        assert!(err.contains(why), "{err} does not name {why}");
    }
}

/// A batch whose `by` is null lowers in `m1p_combat` for `GreaterOrEqual`
/// counts (`PlayerSet::All`), while an `Equal` count still refuses `batch count`.
#[test]
fn a_batch_with_no_attacking_player_lowers_ge_and_refuses_equal() {
    assert_eq!(
        event(&batch(TWO, "null", r#""Any""#, "Whole", "null")),
        Ok(with(PlayerSet::All, 2))
    );
    let exactly = r#"["Equal",{"kind":"Constant","args":2}]"#;
    let err = event(&batch(exactly, "null", r#""Any""#, "Whole", "null")).expect_err("refused");
    assert!(err.contains("batch count"), "{err}");
}

/// CR 603.2d, 508.3a: "a creature attacking causes a triggered ability ... to trigger" names an
/// attack on anyone, once for each creature the text says.
#[test]
fn an_attack_on_anyone_is_a_cause_of_an_additional_trigger() {
    let rule = format!(
        r#"{{"kind":"TriggerRule","args":{{"abilities":{{"kind":"AbilityOf","args":{{"kind":"ControlledBy","args":{YOU}}}}},"cause":{{"Attack":{{"attackers":{{"kind":"CardType","args":"Creature"}},"defenders":"Any"}}}},"rule":"TriggersAgain"}}}}"#
    );
    let mut face = card("{}");
    face.card = json::parse(
        format!(
            r#"{{"characteristics":{{"card_types":["Enchantment"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":2}}]}},"abilities":[{rule}]}}"#
        )
        .as_bytes(),
    )
    .expect("card json");
    let c = lower::lower(&face).expect("lowers");
    let read = format!("{:?}", c.abilities);
    let cause = TriggerEvent::Attacks(Filter::Type(CardType::Creature));
    assert!(read.contains(&format!("{cause:?}")), "{read}");
}
