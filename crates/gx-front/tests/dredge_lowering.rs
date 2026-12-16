//! The `Dredge` mechanic (CR 702.52a) lowers to `Keyword::Dredge(N)` for a
//! constant N of at least one, and refuses `engine:dredge amount` otherwise.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::keyword::Keyword;
use gx_front::json::parse;
use gx_front::lower::mech;

fn lower(amount: &str) -> Result<Ability, String> {
    let src = format!(
        r#"{{"kind":"Mechanic","args":{{"mechanic":"Dredge","amount":{amount},"cost":null,"filter":null}}}}"#
    );
    let v = parse(src.as_bytes()).expect("sample JSON parses");
    mech::ability(&v).expect("a mechanic ability")
}

#[test]
fn constant_amount_lowers_to_the_keyword() {
    for n in [1u8, 2, 3, 6] {
        let a = lower(&format!(r#"{{"kind":"Constant","args":{n}}}"#));
        assert_eq!(a, Ok(Ability::Keyword(Keyword::Dredge(n))), "dredge {n}");
    }
}

#[test]
fn other_amounts_refuse() {
    for amount in [
        r#"{"kind":"Constant","args":0}"#,
        r#"{"kind":"Constant","args":300}"#,
        r#"{"kind":"Variable","args":"X"}"#,
    ] {
        assert_eq!(lower(amount), Err("engine:dredge amount".to_owned()), "{amount}");
    }
}

#[test]
fn dredge_is_a_listed_mechanic() {
    assert!(mech::MECHANICS.contains(&"Dredge"));
}
