//! The cmdr family's stubs (`gx_front::lower::cmdr`): its hooks return `None`, so
//! commander-identity mana (CR 903.4f) and the commander as an object state refuse as
//! before. The cmdr family edits this file alone.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, cmdr, filter};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

#[test]
fn cmdr_registers_no_kinds_yet() {
    assert!(cmdr::KINDS.is_empty());
    assert_eq!(cmdr::VERSION, "cmdr/0");
}

#[test]
fn cmdr_hooks_are_stubs() {
    assert!(cmdr::mana(&json(r#""CommanderIdentity""#)).is_none());
    assert!(cmdr::state(&json(r#"{"kind":"State","args":"Commander"}"#)).is_none());
}

#[test]
fn cmdr_sites_keep_todays_refusals() {
    let e = json(
        r#"{"kind":"AddMana","args":{"players":{"kind":"One","args":{"kind":"AbilityController"}},
            "restriction":null,"mana":"CommanderIdentity"}}"#,
    );
    assert_eq!(refusal(ability::effect(&e)), "ManaProduction::?");
    let f = json(r#"{"kind":"State","args":"Commander"}"#);
    assert_eq!(refusal(filter::filter(&f)), "ObjectFilter::State");
}
