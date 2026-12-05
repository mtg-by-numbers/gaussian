//! `ObjectState::Commander` in an object filter (CR 903.3, 903.3d): the state
//! leaf lowers to `Filter::Commander`, every other state keeps the leaf's kind
//! refusal, and "a commander you own" lowers to the release's two-leaf
//! conjunction. The commander-state lowering edits this file alone.
//!
//! The JSON literals are invented samples, never card text.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{cmdr, families, filter};
use gx_ir::filter::{Filter, Relation};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

/// The state leaf as the release writes it.
const COMMANDER: &str = r#"{"kind":"State","args":"Commander"}"#;

/// "A commander you own": two leaves that already lower, joined by `AllOf`.
const OWNED_COMMANDER: &str = r#"{"kind":"AllOf","args":[
    {"kind":"State","args":"Commander"},
    {"kind":"OwnedBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}"#;

#[test]
fn the_cmdr_family_registers_the_commander_state() {
    assert!(cmdr::KINDS.contains(&"ObjectState::Commander"));
    assert_eq!(cmdr::VERSION, "cmdr/4");
    assert!(cmdr::KINDS.contains(&"DeckRule::CanBeCommander"));
    assert!(cmdr::KINDS.contains(&"Ability::DeckRule"));
    assert!(families::lowered("ObjectState::Commander"));
}

/// CR 903.3: the state leaf lowers to the filter the commander atom tests.
#[test]
fn the_commander_state_lowers_to_its_filter() {
    let v = json(COMMANDER);
    assert_eq!(filter::filter(&v), Ok(Filter::Commander));
    assert_eq!(cmdr::state(&v), Some(Ok(Filter::Commander)));
}

/// Every other state keeps today's leaf refusal (`Kicked` belongs to the flow
/// family, CR 702.33f; `Tapped` is CR 110.5).
#[test]
fn other_states_keep_their_refusal() {
    for name in ["Tapped", "Kicked", "Suspended"] {
        let v = json(&format!(r#"{{"kind":"State","args":"{name}"}}"#));
        assert!(cmdr::state(&v).is_none(), "{name}");
        assert_eq!(refusal(filter::filter(&v)), "ObjectFilter::State", "{name}");
    }
}

/// CR 903.3d: "a commander you own" is one conjunction of the two leaves.
#[test]
fn the_owned_commander_lowers_to_its_conjunction() {
    assert_eq!(
        filter::filter(&json(OWNED_COMMANDER)),
        Ok(Filter::AllOf(vec![
            Filter::Commander,
            Filter::Owner(Relation::You)
        ]))
    );
}
