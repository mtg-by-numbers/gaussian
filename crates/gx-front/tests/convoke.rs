//! Convoke and improvise lower to `Ability::Casting(Casting::Convoke)` and
//! `Ability::Casting(Casting::Improvise)` while non-null cost, amount or
//! filter stay refused as `engine:mechanic Convoke` / `engine:mechanic Improvise`
//! (CR 702.51a, 702.126a).

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::mech;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn convoke_lowers() {
    assert!(mech::MECHANICS.contains(&"Convoke"));
    let v = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Convoke","filter":null,"amount":null,"cost":null}}"#,
    );
    assert_eq!(
        mech::ability(&v),
        Some(Ok(Ability::Casting(Box::new(Casting::Convoke))))
    );
}

#[test]
fn improvise_lowers() {
    assert!(mech::MECHANICS.contains(&"Improvise"));
    let v = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Improvise","filter":null,"amount":null,"cost":null}}"#,
    );
    assert_eq!(
        mech::ability(&v),
        Some(Ok(Ability::Casting(Box::new(Casting::Improvise))))
    );
}

#[test]
fn convoke_and_improvise_with_parameters_stay_refused() {
    for (name, want) in [
        ("Convoke", "engine:mechanic Convoke"),
        ("Improvise", "engine:mechanic Improvise"),
    ] {
        let with_cost = json(&format!(
            r#"{{"kind":"Mechanic","args":{{"mechanic":"{name}","filter":null,"amount":null,"cost":{{"parts":[{{"Mana":[{{"Generic":1}}]}}]}}}}}}"#
        ));
        assert_eq!(mech::ability(&with_cost), Some(Err(want.to_owned())));

        let with_amount = json(&format!(
            r#"{{"kind":"Mechanic","args":{{"mechanic":"{name}","filter":null,"amount":{{"kind":"Constant","args":1}},"cost":null}}}}"#
        ));
        assert_eq!(mech::ability(&with_amount), Some(Err(want.to_owned())));

        let with_filter = json(&format!(
            r#"{{"kind":"Mechanic","args":{{"mechanic":"{name}","filter":{{"kind":"CardType","args":"Artifact"}},"amount":null,"cost":null}}}}"#
        ));
        assert_eq!(mech::ability(&with_filter), Some(Err(want.to_owned())));
    }
}
