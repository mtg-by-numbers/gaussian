//! Lowering for Graft (CR 702.58): entry counters (`Ability::Enter`) and an
//! enters trigger on another creature with an intervening "if" and optional
//! single-counter move (CR 702.58a, 702.58b).

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::index::Index;
use gx_front::lower::mech::kw3::{self, graft};
use gx_front::lower::{self, lanes::m1_l25::counter_id};
use gx_front::ogram::{self, FaceRec, Release};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::{Counter, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

const GRAFT_CREATURE: &str = "c7c37369-47f8-4027-a016-a2055307dd24";
const GRAFT_LAND: &str = "92acb789-0e42-465c-ac16-40fefec48805";

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn graft_lowers_to_entry_counters_and_enters_trigger() {
    assert!(kw3::lowers("Graft"));
    let v = json(
        r#"{"kind":"WithPresentation","args":{"label":null,"reminder":true,"ability":{"kind":"Mechanic","args":{"amount":{"kind":"Constant","args":3},"cost":null,"filter":null,"mechanic":"Graft"}}}}"#,
    );
    let abs = graft::abilities(&v).expect("taken").expect("lowers");
    assert_eq!(abs.len(), 2);
    let Ability::Enter(entry) = &abs[0] else {
        panic!("expected Ability::Enter, got {:?}", abs[0]);
    };
    assert_eq!(entry.counters, vec![(Counter::PlusOne, Num::Fixed(3))]);

    let Ability::Triggered { event, body } = &abs[1] else {
        panic!("expected Ability::Triggered, got {:?}", abs[1]);
    };
    assert_eq!(
        *event,
        TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
            ]),
        }
    );
    assert_eq!(
        body.effects,
        vec![
            Effect::Intervening(Cond::Is(
                ObjRef::Source,
                Filter::Counters {
                    kind: counter_id(Counter::PlusOne),
                    cmp: Cmp::Ge,
                    value: Num::Fixed(1),
                },
            )),
            Effect::May(vec![Effect::MoveCounters {
                from: ObjRef::Source,
                to: ObjRef::EventSubject,
                counter: Counter::PlusOne,
                count: Some(Num::Fixed(1)),
            }]),
        ]
    );
}

#[test]
fn graft_refuses_invalid_shapes_and_keeps_instances_separate() {
    for sample in [
        r#"{"kind":"Mechanic","args":{"mechanic":"Graft","filter":null,"amount":null,"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Graft","filter":null,"amount":{"kind":"Constant","args":0},"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Graft","filter":{"kind":"CardType","args":"Creature"},"amount":{"kind":"Constant","args":2},"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Graft","filter":null,"amount":{"kind":"Constant","args":2},"cost":{"parts":[{"Mana":[{"Generic":1}]}]}}}"#,
    ] {
        assert_eq!(
            graft::abilities(&json(sample)),
            Some(Err("engine:mechanic Graft".to_owned()))
        );
    }
    let g1 = r#"{"kind":"Mechanic","args":{"mechanic":"Graft","filter":null,"amount":{"kind":"Constant","args":1},"cost":null}}"#;
    let g2 = r#"{"kind":"Mechanic","args":{"mechanic":"Graft","filter":null,"amount":{"kind":"Constant","args":2},"cost":null}}"#;
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":[],"color_indicator":[],"mana_cost":[{{"Generic":2}},{{"Color":"Green"}}],"power_toughness":[0,0]}},"abilities":[{g1},{g2}]}}"#
    );
    let rec = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000003628".into(),
        name: "Stub Standin".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json(&body),
    };
    assert_eq!(lower::lower(&rec).expect("lowers").abilities.len(), 4);
}

#[test]
fn real_graft_faces_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("graft: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    let creature = ix.lower_one(GRAFT_CREATURE).unwrap().expect("creature");
    assert_eq!(creature.card.abilities.len(), 2);
    let land = ix.lower_one(GRAFT_LAND).unwrap().expect("land");
    assert!(
        land.card
            .abilities
            .iter()
            .any(|a| matches!(a, Ability::Triggered { .. }))
    );
}
