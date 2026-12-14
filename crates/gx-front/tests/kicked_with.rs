//! "If it was kicked with its {cost} kicker" (`ObjectMatches(Source,
//! KickedWith([..mana terms..]))`) lowers to `Cond::KickedWith(n)`, `n` the
//! index of the face's kicker with that cost in card order (CR 702.33b,
//! 702.33f); a cost no kicker of the face has refuses by its kind.

gx_alloc::install!();

use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::flow::Cond;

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

/// A `ManaSymbol` term of the parser (`form` such as `ManaCostB`).
fn sym(form: &str) -> String {
    format!(r#"{{"args":{{"family":"ManaSymbol","form":"{form}","operands":[]}},"kind":"Term"}}"#)
}

/// A generic `ManaSymbol` term.
fn generic(n: u8) -> String {
    format!(
        r#"{{"args":{{"family":"ManaSymbol","form":"ManaCostGeneric","operands":[{{"args":{n},"kind":"Integer"}}]}},"kind":"Term"}}"#
    )
}

/// A sorcery with kicker {1}{B} then kicker {R} (the second wrapped in a
/// reminder presentation, as the parser prints it), that draws a card, and
/// draws two more if `cond` (the condition's JSON) holds.
fn sorcery(cond: &str) -> FaceRec {
    face_rec(&format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{{"Generic": 1}}, {{"Color": "Blue"}}],
                "power_toughness": null
            }},
            "abilities": [
                {{"kind": "Mechanic", "args": {{"mechanic": "Kicker",
                    "cost": {{"parts": [{{"Mana": [{{"Generic": 1}}, {{"Color": "Black"}}]}}]}},
                    "amount": null, "filter": null}}}},
                {{"kind": "WithPresentation", "args": {{"label": null, "reminder": true, "ability":
                    {{"kind": "Mechanic", "args": {{"mechanic": "Kicker",
                        "cost": {{"parts": [{{"Mana": [{{"Color": "Red"}}]}}]}},
                        "amount": null, "filter": null}}}}}}}},
                {{"kind": "Spell", "args": {{
                    "announcement": {{"modes": null, "targets": []}},
                    "body": {{"instructions": [
                        {{"kind": "Effect", "args": {{"result": 0, "operation": {{"kind": "Draw", "args": {{
                            "amount": {{"kind": "Constant", "args": 1}},
                            "players": {{"kind": "One", "args": {{"kind": "AbilityController"}}}}}}}}}}}},
                        {{"kind": "If", "args": {{
                            "condition": {cond},
                            "then": {{"instructions": [{{"kind": "Effect", "args": {{"result": 1, "operation": {{"kind": "Draw", "args": {{
                                "amount": {{"kind": "Constant", "args": 2}},
                                "players": {{"kind": "One", "args": {{"kind": "AbilityController"}}}}}}}}}}}}]}},
                            "otherwise": {{"instructions": []}}}}}}
                    ]}}}}}}
            ]
        }}"#
    ))
}

/// `ObjectMatches(Source, KickedWith(terms))`, its filter wrapped by `wrap`.
fn kicked_with(terms: &[String], not: bool) -> String {
    let f = format!(r#"{{"args":[{}],"kind":"KickedWith"}}"#, terms.join(","));
    let f = if not {
        format!(r#"{{"args":{f},"kind":"Not"}}"#)
    } else {
        f
    };
    format!(r#"{{"args":{{"filter":{f},"object":{{"kind":"Source"}}}},"kind":"ObjectMatches"}}"#)
}

/// The condition of the spell's `If`.
fn cond_of(f: &FaceRec) -> Result<Cond, String> {
    let card = lower::lower(f)?;
    for a in &card.abilities {
        if let Ability::Spell(b) = a {
            for e in &b.effects {
                if let Effect::If { cond, .. } = e {
                    return Ok(cond.clone());
                }
            }
        }
    }
    panic!("no If in the spell: {card:?}");
}

/// CR 702.33f: the {1}{B} kicker is the first (index 0), the {R} kicker the
/// second (index 1), whatever order the terms name the pips in.
#[test]
fn kicked_with_a_cost_names_its_kicker_index() {
    let first = sorcery(&kicked_with(&[generic(1), sym("ManaCostB")], false));
    assert_eq!(cond_of(&first), Ok(Cond::KickedWith(0)));
    let swapped = sorcery(&kicked_with(&[sym("ManaCostB"), generic(1)], false));
    assert_eq!(cond_of(&swapped), Ok(Cond::KickedWith(0)));
    let second = sorcery(&kicked_with(&[sym("ManaCostR")], false));
    assert_eq!(cond_of(&second), Ok(Cond::KickedWith(1)));
}

/// "If it wasn't kicked with its {R} kicker" is the negation.
#[test]
fn not_kicked_with_lowers_to_a_negation() {
    let f = sorcery(&kicked_with(&[sym("ManaCostR")], true));
    assert_eq!(cond_of(&f), Ok(Cond::Not(Box::new(Cond::KickedWith(1)))));
}

/// A cost no kicker of the face has, or a symbol that is not a fixed pip,
/// refuses by the filter's kind.
#[test]
fn a_cost_no_kicker_has_refuses() {
    for terms in [
        vec![sym("ManaCostG")],
        vec![generic(2), sym("ManaCostB")],
        vec![sym("ManaCostX")],
    ] {
        let f = sorcery(&kicked_with(&terms, false));
        assert_eq!(
            cond_of(&f),
            Err("ObjectFilter::KickedWith".to_owned()),
            "{terms:?}"
        );
    }
}
