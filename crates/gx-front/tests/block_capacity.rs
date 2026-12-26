//! How many creatures a creature can block (`RuleChange::BlockCapacity`, CR 509.1a):
//! `Additional` of a constant lowers to its count, `Unlimited` to any number, and any other shape
//! refuses by name. The samples are hand-written in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower::rule::change;
use gx_ir::change::Change;
use gx_ir::rule::Rule;

fn lowered(body: &str) -> Result<Change, String> {
    let v = format!(r#"{{"kind":"Rule","args":{{"BlockCapacity":{body}}}}}"#);
    change(&parse(v.as_bytes()).expect("sample JSON parses")).expect("a rule change")
}

fn additional(n: &str) -> Result<Change, String> {
    lowered(&format!(r#"{{"Additional":{n}}}"#))
}

/// CR 509.1a: one more, seven more, and any number.
#[test]
fn a_count_lowers_to_that_many_more_and_unlimited_to_any_number() {
    for n in [1, 7, 254] {
        let got = additional(&format!(r#"{{"kind":"Constant","args":{n}}}"#));
        assert_eq!(got, Ok(Change::Rule(Box::new(Rule::BlockExtra(n)))));
    }
    assert_eq!(
        lowered(r#""Unlimited""#),
        Ok(Change::Rule(Box::new(Rule::BlockExtra(u8::MAX))))
    );
}

/// A counted number, none at all, and the byte that stands for any number refuse.
#[test]
fn any_other_shape_refuses_by_name() {
    let refused = Err("shape:block capacity".to_owned());
    for n in [
        r#"{"kind":"Constant","args":0}"#,
        r#"{"kind":"Constant","args":255}"#,
        r#"{"kind":"CountObjects","args":{"kind":"Any"}}"#,
    ] {
        assert_eq!(additional(n), refused, "{n}");
    }
    assert_eq!(lowered(r#""Least""#), refused);
}
