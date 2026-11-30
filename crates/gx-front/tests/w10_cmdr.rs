//! The cmdr family (`gx_front::lower::cmdr`): commander-identity mana (CR 903.4f)
//! lowers; the commander as an object state refuses as before. The cmdr family
//! edits this file alone.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, cmdr, families, filter};
use gx_ir::effect::{Effect, Mana};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

const ADD: &str = r#"{"kind":"AddMana","args":{"players":{"kind":"One","args":{"kind":"AbilityController"}},
    "restriction":null,"mana":"CommanderIdentity"}}"#;

#[test]
fn cmdr_registers_its_kind() {
    assert_eq!(cmdr::KINDS, ["ManaProduction::CommanderIdentity"]);
    assert_eq!(cmdr::VERSION, "cmdr/1");
    assert!(families::lowered("ManaProduction::CommanderIdentity"));
    assert!(!families::lowered("ManaProduction::CouldProduce"));
}

/// CR 903.4, 903.4f: one mana of any colour in the commander's identity
/// lowers to a choice among all five colours limited by identity.
#[test]
fn commander_identity_mana_lowers_to_an_identity_choice() {
    let m = json(r#""CommanderIdentity""#);
    let want = Effect::AddManaChoice {
        colours: vec![Mana::W, Mana::U, Mana::B, Mana::R, Mana::G],
        amount: 1,
        identity: true,
    };
    assert_eq!(cmdr::mana(&m).unwrap(), Ok(want.clone()));
    assert_eq!(ability::effect(&json(ADD)), Ok(want));
}

/// Other productions stay with today's refusal, by name (CR 106.7).
#[test]
fn other_productions_keep_their_refusals() {
    assert!(cmdr::mana(&json(r#""CouldProduce""#)).is_none());
    let e = json(&ADD.replace("CommanderIdentity", "CouldProduce"));
    assert_eq!(refusal(ability::effect(&e)), "ManaProduction::?");
    let e = json(&ADD.replace(r#""restriction":null"#, r#""restriction":{"kind":"X"}"#));
    assert_eq!(refusal(ability::effect(&e)), "shape:add mana");
}

#[test]
fn the_state_hook_stays_a_stub() {
    assert!(cmdr::state(&json(r#"{"kind":"State","args":"Commander"}"#)).is_none());
    let f = json(r#"{"kind":"State","args":"Commander"}"#);
    assert_eq!(refusal(filter::filter(&f)), "ObjectFilter::State");
}
