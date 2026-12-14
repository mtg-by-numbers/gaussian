//! The cmdr family (`gx_front::lower::cmdr`): commander-identity mana (CR 903.4f)
//! and the commander as an object state (CR 903.3) lower; another state keeps
//! its refusal. The cmdr family edits this file alone.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, cmdr, families, filter};
use gx_ir::effect::{Effect, Mana};
use gx_ir::filter::Filter;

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
    assert_eq!(
        cmdr::KINDS,
        [
            "ManaProduction::CommanderIdentity",
            "ObjectState::Commander",
            "Ability::DeckRule",
            "DeckRule::Partner",
            "DeckRule::ChooseBackground",
            "DeckRule::DoctorsCompanion",
            "DeckRule::CanBeCommander",
            "DeckRule::AnyNumberOfCopies",
            "DeckRule::UpToCopies",
            "PartnerKind::Any",
            "PartnerKind::CharacterSelect",
            "PartnerKind::FatherAndSon",
            "PartnerKind::FriendsForever",
            "PartnerKind::Survivors",
            "PartnerKind::With",
        ]
    );
    assert!(families::lowered("ManaProduction::CommanderIdentity"));
    assert!(families::lowered("ManaProduction::CouldProduce"));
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
fn the_state_hook_lowers_the_commander_only() {
    let c = json(r#"{"kind":"State","args":"Commander"}"#);
    assert_eq!(cmdr::state(&c), Some(Ok(Filter::Commander)));
    assert_eq!(filter::filter(&c), Ok(Filter::Commander));
    let t = json(r#"{"kind":"State","args":"Tapped"}"#);
    assert!(cmdr::state(&t).is_none());
    assert_eq!(refusal(filter::filter(&t)), "ObjectFilter::State");
}

/// CR 113.6n: a card's own "any number" and "up to N" deck copies lower to
/// its deck-copy ability; a count outside a byte, or none, is refused.
#[test]
fn a_cards_own_copy_limit_lowers() {
    use gx_ir::ability::Ability;
    let rule = |s: &str| cmdr::deck_rule(&json(&format!(r#"{{"kind":"DeckRule","args":{s}}}"#)));
    assert_eq!(rule(r#""AnyNumberOfCopies""#), Some(Ok(Ability::DeckCopies(None))));
    let up = |n: u32| rule(&format!(r#"{{"UpToCopies":{{"kind":"Constant","args":{n}}}}}"#));
    assert_eq!(up(7), Some(Ok(Ability::DeckCopies(Some(7)))));
    assert!(matches!(up(300), Some(Err(_))) && matches!(up(0), Some(Err(_))));
}
