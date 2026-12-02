//! Printed `Toxic N` lowers to `Ability::Keyword(Keyword::Toxic(N))` when `N`
//! is a constant in `1..=255` with null cost and filter, and refuses otherwise
//! as `engine:mechanic Toxic` (CR 702.164a).

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::mech;
use gx_ir::ability::Ability;
use gx_ir::keyword::Keyword;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn a_printed_toxic_lowers_to_the_keyword() {
    assert!(mech::MECHANICS.contains(&"Toxic"));
    let v = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Toxic","filter":null,"amount":{"kind":"Constant","args":2},"cost":null}}"#,
    );
    assert_eq!(
        mech::ability(&v),
        Some(Ok(Ability::Keyword(Keyword::Toxic(2))))
    );
}

#[test]
fn a_toxic_without_a_constant_amount_refuses() {
    for sample in [
        r#"{"kind":"Mechanic","args":{"mechanic":"Toxic","filter":null,"amount":null,"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Toxic","filter":null,"amount":{"kind":"Constant","args":0},"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Toxic","filter":null,"amount":{"kind":"Constant","args":256},"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Toxic","filter":null,"amount":{"kind":"X","args":null},"cost":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Toxic","filter":{"kind":"CardType","args":"Creature"},"amount":{"kind":"Constant","args":1},"cost":null}}"#,
    ] {
        let v = json(sample);
        assert_eq!(
            mech::ability(&v),
            Some(Err("engine:mechanic Toxic".to_owned())),
            "sample should refuse: {sample}"
        );
    }
}
