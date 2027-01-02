//! A card whose own static grants a cast from its owner's graveyard while
//! they control a permanent with a subtype (CR 601.3, 113.6) lowers to
//! `Casting::If` around a bare `Casting::OwnFrom` and compiles to one casting
//! record, which the engine reads as a graveyard permission (`Casting::yard`),
//! and the condition beside it. The sample is
//! hand-written JSON in the parser's shape: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::filter::{Filter, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::{Filter as PFilter, atom};
use gx_prog::spell::leg;

/// The subtype the permission names: invented, never a card's own.
const SUB: &str = "Snark";

fn json(s: &str) -> json::Value {
    json::parse(s.as_bytes()).expect("sample JSON parses")
}

fn face() -> FaceRec {
    let card = json(&format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{{"Generic": 1}}],
                "power_toughness": [2, 1],
                "color_indicator": []
            }},
            "abilities": [{{
                "kind": "Scoped",
                "args": {{
                    "zones": ["Graveyard"],
                    "condition": {{"kind": "Compare", "args": {{
                        "left": {{"kind": "CountObjects", "args": {{"kind": "Zone", "args": {{
                            "scope": {{"Players": {{
                                "zone": "Battlefield",
                                "players": {{"kind": "One", "args": {{"kind": "AbilityController"}}}}
                            }}}},
                            "kind": "Permanent",
                            "filter": {{"kind": "Subtype", "args": "{SUB}"}}
                        }}}}}},
                        "test": {{"kind": "Compare", "args": {{
                            "comparison": "GreaterOrEqual",
                            "value": {{"kind": "Constant", "args": 1}}
                        }}}}
                    }}}},
                    "ability": {{"kind": "Static", "args": {{
                        "kind": "Ordinary",
                        "affected": {{"Players": {{"kind": "One", "args": {{"kind": "AbilityController"}}}}}},
                        "changes": [{{"kind": "PlayerRule", "args": {{"PlayPermission": {{
                            "action": "CastSpell",
                            "cards": {{"kind": "One", "args": {{"kind": "Source"}}}},
                            "filter": {{"kind": "Any"}},
                            "origins": ["Graveyard"]
                        }}}}}}]
                    }}}}
                }}
            }}]
        }}"#
    ));
    FaceRec {
        oracle_id: "test-compile-yard-cast".into(),
        face_index: 0,
        name: "Standin Revenant".into(),
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        printed_pt: "Known".into(),
        meld: None,
        pool: true,
        card,
    }
}

/// CR 601.3, 113.6: the lowered card compiles to one record and one number, whose filter in the
/// routine's pool names the subtype.
#[test]
fn the_graveyard_permission_is_one_record_with_its_number_beside_it() {
    let card = lower::lower(&face()).expect("the permission lowers");
    let st = Subtypes::default();
    let row = compile(&card, &st).expect("the permission compiles");
    let [record] = row.casting.records[..] else {
        panic!("not one record: {:?}", row.casting.records);
    };
    assert!(record.yard(), "not a graveyard permission: {record:?}");
    assert!(
        !record.flashback(),
        "it is not exiled when it leaves: {record:?}"
    );
    let [(0, ref number)] = row.casting.numbers[..] else {
        panic!("not one number: {:?}", row.casting.numbers);
    };
    let holds = matches!(number, Value::When(k, one)
        if matches!(**k, Cond::Compare(Value::Count(_), Cmp::Ge, Value::Fixed(1)))
            && **one == Value::Fixed(1));
    assert!(holds, "not 1 while a permanent is there: {number:?}");
    assert_eq!(row.casting.reads.len(), 1, "no op counts it");
    let id = st.id(SUB).expect("the subtype has an id");
    let f = PFilter::decode(&row.words).expect("the pool holds the filter");
    assert!(
        f.atoms.iter().any(|a| a.kind == atom::SUBTYPE && a.value == id as i16)
            || f.subs.contains(&id),
        "the subtype is not asked: {f:?}"
    );
}

/// CR 601.2f, 118.8: "in addition to its other costs" is one record for the mana cost and the part
/// together, with the {X} of that mana cost (CR 107.3a); CR 118.6: a card with no mana cost has no such record.
#[test]
fn a_part_to_pay_besides_joins_the_mana_cost() {
    let mut card = lower::lower(&face()).expect("the permission lowers");
    let discard = CostPart::Discard {
        count: 1,
        filter: Filter::Any,
        random: false,
    };
    let more = Casting::OwnFrom(Zone::Graveyard, Box::new(Cost {
        parts: vec![discard],
    }));
    card.abilities = vec![Ability::Casting(Box::new(more))];
    let st = Subtypes::default();
    let row = compile(&card, &st).expect("the permission compiles");
    let [record] = row.casting.records[..] else {
        panic!("not one record: {:?}", row.casting.records);
    };
    assert!(record.yard_cost() && !record.yard());
    assert_eq!(record.pips, [0, 0, 0, 0, 0, 0, 0, 1], "the printed {{1}}");
    assert_eq!((record.alt.kind, record.alt.n), (leg::DISCARD, 1));
    let costing = |cost: Option<ManaCost>| {
        let mut c = card.clone();
        c.cost = cost;
        compile(&c, &st)
    };
    let none = costing(None).err();
    assert_eq!(none.as_deref(), Some("engine:yard cost"));
    let x = card.cost.map(|m| ManaCost { x: 1, ..m });
    let row = costing(x).expect("a cost with {X} compiles");
    let [with_x] = row.casting.records[..] else {
        panic!("not one record: {:?}", row.casting.records);
    };
    assert_eq!((record.x, with_x.x, row.x), (0, 1, 1));
}
