//! Loyalty abilities lower and compile (CR 606): a planeswalker face's
//! `+N`, `0` and `-N` loyalty costs become the engine's `LOYALTY_ADD` and
//! `LOYALTY_REMOVE` legs (CR 606.4, 118.3; the legs carry CR 606.3's timing
//! and CR 606.6's payability), and its printed loyalty becomes the intrinsic
//! entry with that many loyalty counters (CR 306.5b). A `-X` loyalty cost is
//! the `LOYALTY_REMOVE_X` leg (CR 606.4, 107.3a).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::counter as ids;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_prog::spell::{Leg, leg};

fn face_rec(card_json: &str) -> FaceRec {
    let v = json::parse(card_json.as_bytes()).expect("valid json");
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: v,
    }
}

/// One activated ability with loyalty cost `cost` (a cost-amount JSON) that
/// makes its controller draw a card.
fn ability(cost: &str) -> String {
    format!(
        r#"{{"kind": "Activated", "args": {{
            "announcement": {{"modes": null, "targets": []}},
            "body": {{"instructions": [{{"kind": "Effect", "args": {{"result": 4294967295,
                "operation": {{"kind": "Draw", "args": {{
                    "amount": {{"args": 1, "kind": "Constant"}},
                    "players": {{"args": {{"kind": "AbilityController"}}, "kind": "One"}}}}}}}}}}]}},
            "cost": {{"parts": [{{"Loyalty": {cost}}}]}},
            "limits": {{"activators": null, "condition": null, "keyword": null,
                "modifiers": [], "once": false, "once_each_turn": false, "sorcery": true}},
            "origin": "Ordinary"}}}}"#
    )
}

/// A planeswalker face with printed loyalty `loyalty` and these abilities.
fn walker(loyalty: &str, abilities: &[String]) -> String {
    format!(
        r#"{{"characteristics": {{"card_types": ["Planeswalker"], "supertypes": ["Legendary"],
            "subtypes": [], "mana_cost": [{{"Generic": 3}}], "power_toughness": null,
            "loyalty": {loyalty}}},
            "abilities": [{}]}}"#,
        abilities.join(",")
    )
}

fn constant(n: i64) -> String {
    format!(r#"{{"args": {n}, "kind": "Constant"}}"#)
}

fn compile(face: &str) -> Result<layout::Row, String> {
    let card = lower::lower(&face_rec(face))?;
    layout::compile(&card, &Subtypes::default())
}

/// CR 606.4, 118.3: `+1`, `0` and `-3` are one loyalty leg each, with the
/// amount in `n`; the abilities keep sorcery timing (CR 606.3).
#[test]
fn plus_zero_and_minus_costs_compile_to_loyalty_legs() {
    let face = walker(
        &constant(4),
        &[
            ability(&constant(1)),
            ability(&constant(0)),
            ability(&constant(-3)),
        ],
    );
    let row = compile(&face).expect("the walker compiles");
    let legs: Vec<&[Leg]> = row.abilities.iter().map(|a| a.legs.as_slice()).collect();
    let one = |kind, n| Leg {
        kind,
        n,
        filter: gx_prog::filter::Filter::ANY,
    };
    assert_eq!(
        legs,
        [
            &[one(leg::LOYALTY_ADD, 1)][..],
            &[one(leg::LOYALTY_ADD, 0)][..],
            &[one(leg::LOYALTY_REMOVE, 3)][..],
        ]
    );
    assert!(row.abilities.iter().all(|a| a.sorcery && !a.tap && !a.mana));
}

/// CR 306.5b: the face enters with its printed loyalty in loyalty counters.
#[test]
fn the_printed_loyalty_is_the_entry_counters() {
    let row = compile(&walker(&constant(5), &[ability(&constant(1))])).expect("compiles");
    assert_eq!(row.enter.counters[0], (ids::LOYALTY, 5, false));
    assert_eq!(row.enter.counters[1].0, 0, "one counter pair");
}

/// CR 606.4, 107.3a: a `-X` loyalty cost is one `LOYALTY_REMOVE_X` leg
/// removing one counter per announced X; an X printed loyalty refuses at
/// lowering.
#[test]
fn minus_x_is_the_announced_x_leg_and_x_loyalty_refuses() {
    let minus_x = r#"{"args": [{"args": -1, "kind": "Constant"}, {"kind": "AnnouncedX"}], "kind": "Multiply"}"#;
    let row = compile(&walker(&constant(4), &[ability(minus_x)])).expect("-X compiles");
    let legs: Vec<&[Leg]> = row.abilities.iter().map(|a| a.legs.as_slice()).collect();
    let want = Leg {
        kind: gx_prog::spell_legs::LOYALTY_REMOVE_X,
        n: 1,
        filter: gx_prog::filter::Filter::ANY,
    };
    assert_eq!(legs, [&[want][..]]);
    assert!(row.abilities.iter().all(|a| a.sorcery && !a.tap && !a.mana));
    let got = compile(&walker(
        r#"{"kind": "AnnouncedX"}"#,
        &[ability(&constant(1))],
    ))
    .err();
    assert_eq!(got.as_deref(), Some("shape:printed loyalty"));
}

/// A loyalty ability whose effect adds two mana in any combination of colours,
/// spendable on one kind of spell (stand-in subtype).
fn mana_loyalty(cost: &str) -> String {
    format!(
        r#"{{"kind": "Activated", "args": {{
            "announcement": {{"modes": null, "targets": []}},
            "body": {{"instructions": [{{"kind": "Effect", "args": {{"result": 4294967295,
                "operation": {{"kind": "AddMana", "args": {{
                    "mana": {{"Repeat": {{
                        "amount": {{"args": 2, "kind": "Constant"}},
                        "choice": "EachUnit",
                        "production": {{"ChooseOne": [
                            {{"Amount": {{"amount": {{"args": 1, "kind": "Constant"}}, "color": "White"}}}},
                            {{"Amount": {{"amount": {{"args": 1, "kind": "Constant"}}, "color": "Blue"}}}},
                            {{"Amount": {{"amount": {{"args": 1, "kind": "Constant"}}, "color": "Black"}}}},
                            {{"Amount": {{"amount": {{"args": 1, "kind": "Constant"}}, "color": "Red"}}}},
                            {{"Amount": {{"amount": {{"args": 1, "kind": "Constant"}}, "color": "Green"}}}}
                        ]}}}}}},
                    "players": {{"args": {{"kind": "AbilityController"}}, "kind": "One"}},
                    "restriction": {{"CastSpell": {{"args": "Dragon", "kind": "Subtype"}}}}}}}}}}}}]}},
            "cost": {{"parts": [{{"Loyalty": {cost}}}]}},
            "limits": {{"activators": null, "condition": null, "keyword": null,
                "modifiers": [], "once": false, "once_each_turn": false, "sorcery": true}},
            "origin": "Ordinary"}}}}"#
    )
}

/// CR 605.1a, 606.1: a loyalty ability is never a mana ability, whatever its
/// effect adds; it compiles to a stack ability with its loyalty leg and sorcery
/// timing, next to a sibling of equal cost (CR 606.3).
#[test]
fn a_loyalty_ability_that_adds_mana_is_not_a_mana_ability() {
    let face = walker(
        &constant(4),
        &[ability(&constant(1)), mana_loyalty(&constant(1))],
    );
    let row = compile(&face).expect("the walker compiles");
    assert_eq!(row.abilities.len(), 2);
    let adds = &row.abilities[1];
    assert!(!adds.adds.is_empty(), "the second ability adds mana");
    assert!(!adds.mana, "a loyalty ability is not a mana ability");
    assert!(adds.sorcery && !adds.tap);
    assert_eq!(adds.legs.len(), 1);
    assert_eq!(adds.legs[0].kind, leg::LOYALTY_ADD);
}

/// CR 605.1a: in the card pool, no compiled loyalty ability is a mana ability,
/// and at least one of them adds mana (so the check has something to read).
#[test]
fn every_pool_loyalty_ability_is_a_stack_ability() {
    use gx_front::ogram;
    let Some(dir) = ogram::default_dir() else {
        println!("loyalty_costs: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached_shared(&rel).expect("the release lowers");
    let st = Subtypes::default();
    let (mut seen, mut adding, mut ids) = (0, 0, Vec::new());
    for l in all.iter() {
        st.next_judged();
        let Ok(row) = layout::compile(&l.card, &st) else {
            continue;
        };
        for a in &row.abilities {
            let loyal = a.legs.iter().any(|g| {
                matches!(g.kind, leg::LOYALTY_ADD | leg::LOYALTY_REMOVE)
                    || g.kind == gx_prog::spell_legs::LOYALTY_REMOVE_X
            });
            if !loyal {
                continue;
            }
            seen += 1;
            assert!(!a.mana, "{}: a loyalty ability is a mana ability", l.oracle_id);
            if !a.adds.is_empty() {
                adding += 1;
                ids.push(l.oracle_id.clone());
            }
        }
    }
    println!("loyalty abilities {seen}, adding mana {adding}: {ids:?}");
    assert!(seen > 0 && adding > 0);
}
