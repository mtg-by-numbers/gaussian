//! Affinity for a card type or subtype lowers to
//! `Ability::Casting(Casting::Affinity(_))` or
//! `Ability::Casting(Casting::AffinitySubtype(_))`, any other filter lowers to
//! `Casting::ReduceByCount` over your permanents, while an unlowerable filter and
//! non-null amounts stay refused as `engine:mechanic Affinity` (CR 702.41a).

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::mech;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::filter::CardType;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn affinity_for_card_type_and_subtype_lower() {
    assert!(mech::MECHANICS.contains(&"Affinity"));
    let v = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Affinity","filter":{"kind":"CardType","args":"Artifact"},"amount":null,"cost":null}}"#,
    );
    assert_eq!(
        mech::ability(&v),
        Some(Ok(Ability::Casting(Box::new(Casting::Affinity(
            CardType::Artifact
        )))))
    );

    let subtype = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Affinity","filter":{"kind":"Subtype","args":"Island"},"amount":null,"cost":null}}"#,
    );
    assert_eq!(
        mech::ability(&subtype),
        Some(Ok(Ability::Casting(Box::new(Casting::AffinitySubtype(
            "Island".to_owned()
        )))))
    );
}

#[test]
fn affinity_for_a_compound_filter_counts_your_permanents() {
    use gx_ir::filter::{Filter, ObjSet, Relation, Zone};
    let v = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Affinity","filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Artifact"},{"kind":"CardType","args":"Creature"}]},"amount":null,"cost":null}}"#,
    );
    let Some(Ok(Ability::Casting(c))) = mech::ability(&v) else {
        panic!("not a casting ability");
    };
    let Casting::ReduceByCount(set) = *c else {
        panic!("not ReduceByCount");
    };
    let ObjSet::Zone {
        zone,
        players,
        filter: Filter::AllOf(parts),
    } = *set
    else {
        panic!("not a battlefield zone set");
    };
    assert_eq!(zone, Zone::Battlefield);
    assert_eq!(players, None);
    assert_eq!(parts[0], Filter::Controller(Relation::You));
    assert_eq!(
        parts[1],
        Filter::AllOf(vec![
            Filter::Type(CardType::Artifact),
            Filter::Type(CardType::Creature)
        ])
    );
}

#[test]
fn affinity_for_an_unlowerable_filter_or_with_amount_stays_refused() {
    let unknown = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Affinity","filter":{"kind":"NoSuchFilter","args":1},"amount":null,"cost":null}}"#,
    );
    assert_eq!(
        mech::ability(&unknown),
        Some(Err("engine:mechanic Affinity".to_owned()))
    );

    let with_amount = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Affinity","filter":{"kind":"CardType","args":"Artifact"},"amount":{"kind":"Constant","args":2},"cost":null}}"#,
    );
    assert_eq!(
        mech::ability(&with_amount),
        Some(Err("engine:mechanic Affinity".to_owned()))
    );
}
