//! "If you attacked with creatures with total power N or greater this combat"
//! (`Condition::PlayerDid` of `PlayerHistory::AttackedWithTotalPower` in
//! `ObjectWindow::ThisCombat` for `AbilityController`, CR 603.4, 508.1, 508.4)
//! lowers in `m1p_history` to `Cond::OnEvent` over the sum of powers of
//! attacking creatures the controller controls. Another window, another player
//! or a non-constant number refuses by shape; `exempt` lifts the three kinds
//! only when every `PlayerDid` in the ability has this exact shape.
//!
//! All samples are invented JSON literals: no card text.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json::{Value, parse};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::effect::Effect;
use gx_ir::filter::{CardType, Filter, ObjSet, Prop, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// Minimal schema matching `schema-239.json` for a triggered ability whose
/// intervening "if" is a `PlayerDid` condition (or `AllOf` of them).
fn mini_schema() -> Value {
    parse(
        br#"{"schema":{"types":{
            "Ability":{"Enum":{"adjacent":true,"variants":[
                ["Triggered",{"Named":[["event",{"Named":"EventSpec"}],["intervening_if",{"Option":{"Named":"Condition"}}],["limits",{"Named":"Limits"}],["announcement",{"Named":"Announcement"}],["body",{"Named":"Program"}]]}],
                ["WithPresentation",{"Named":[["ability",{"Box":{"Named":"Ability"}}],["label",{"Option":{"Named":"String"}}],["reminder",{"Named":"bool"}]]}]
            ]}},
            "Limits":{"Struct":{"Named":[["per_turn",{"Option":{"Named":"u32"}}],["total",{"Option":{"Named":"u32"}}]]}},
            "Announcement":{"Struct":{"Named":[["modes",{"Option":{"Named":"u32"}}],["targets",{"Vec":{"Named":"u32"}}]]}},
            "Program":{"Struct":{"Named":[["instructions",{"Vec":{"Named":"Instruction"}}]]}},
            "Instruction":{"Enum":{"adjacent":true,"variants":[["Effect",{"Named":[["result",{"Named":"u32"}],["operation",{"Named":"Operation"}]]}]]}},
            "Operation":{"Enum":{"adjacent":true,"variants":[["GainLife",{"Named":[["players",{"Named":"PlayerSet"}],["amount",{"Named":"Expr"}]]}]]}},
            "EventSpec":{"Enum":{"adjacent":false,"variants":[["Object",{"Named":[["event",{"Named":"ObjectEvent"}],["objects",{"Named":"ObjectFilter"}]]}]]}},
            "ObjectEvent":{"Enum":{"adjacent":false,"variants":[["Attacks","Unit"]]}},
            "ObjectFilter":{"Enum":{"adjacent":true,"variants":[["SameObject",{"Tuple":[{"Named":"ObjectRef"}]}]]}},
            "ObjectRef":{"Enum":{"adjacent":true,"variants":[["Source","Unit"]]}},
            "PlayerSet":{"Enum":{"adjacent":true,"variants":[["One",{"Tuple":[{"Named":"PlayerRef"}]}]]}},
            "PlayerRef":{"Enum":{"adjacent":true,"variants":[["AbilityController","Unit"],["ActivePlayer","Unit"]]}},
            "Condition":{"Enum":{"adjacent":true,"variants":[
                ["AllOf",{"Tuple":[{"Vec":{"Named":"Condition"}}]}],
                ["PlayerDid",{"Named":[["player",{"Named":"PlayerRef"}],["event",{"Named":"PlayerHistory"}],["window",{"Named":"ObjectWindow"}]]}]
            ]}},
            "PlayerHistory":{"Enum":{"adjacent":false,"variants":[
                ["AttackedWithTotalPower",{"Tuple":[{"Named":"Comparison"},{"Named":"Expr"}]}],
                ["PlayedLandNotFromHand","Unit"]
            ]}},
            "ObjectWindow":{"Enum":{"adjacent":false,"variants":[["ThisCombat","Unit"],["ThisTurn","Unit"]]}},
            "Comparison":{"Enum":{"adjacent":false,"variants":[["GreaterOrEqual","Unit"]]}},
            "Expr":{"Enum":{"adjacent":true,"variants":[["Constant",{"Tuple":[{"Named":"i64"}]}],["AnnouncedX","Unit"]]}}
        }}}"#,
    )
    .expect("mini schema parses")
}

/// A creature with a single attack trigger carrying `intervening_if`.
fn face(intervening_if: &str) -> FaceRec {
    let card = format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Creature"], "supertypes": [], "subtypes": [],
                "mana_cost": [{{"Color": "Red"}}], "power_toughness": [0, 1]
            }},
            "abilities": [{{"kind": "Triggered", "args": {{
                "announcement": {{"modes": null, "targets": []}},
                "body": {{"instructions": [{{"kind": "Effect", "args": {{
                    "result": 0,
                    "operation": {{"kind": "GainLife", "args": {{
                        "players": {{"kind": "One", "args": {{"kind": "AbilityController"}}}},
                        "amount": {{"kind": "Constant", "args": 1}}
                    }}}}
                }}}}]}},
                "event": {{"Object": {{"event": "Attacks", "objects": {{"kind": "SameObject", "args": {{"kind": "Source"}}}}}}}},
                "intervening_if": {intervening_if},
                "limits": {{"per_turn": null, "total": null}}
            }}}}]
        }}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test Runner".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json(&card),
    }
}

fn player_did(player: &str, window: &str, number: &str) -> String {
    format!(
        r#"{{"kind": "PlayerDid", "args": {{
            "event": {{"AttackedWithTotalPower": ["GreaterOrEqual", {number}]}},
            "player": {player},
            "window": "{window}"
        }}}}"#
    )
}

const YOU: &str = r#"{"kind": "AbilityController"}"#;
const ACTIVE: &str = r#"{"kind": "ActivePlayer"}"#;
const SIX: &str = r#"{"kind": "Constant", "args": 6}"#;
const ANNOUNCED_X: &str = r#"{"kind": "AnnouncedX"}"#;

#[test]
fn total_power_this_combat_lowers_to_an_event_time_sum() {
    let f = face(&player_did(YOU, "ThisCombat", SIX));
    let card = lower::lower(&f).expect("lowers");
    let [Ability::Triggered { body, .. }] = card.abilities.as_slice() else {
        panic!("one triggered ability: {:?}", card.abilities);
    };
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(CardType::Creature),
            Filter::Attacking,
            Filter::Controller(Relation::You),
        ]),
    };
    let want = Cond::OnEvent(Box::new(Cond::Compare(
        Num::Expr(Box::new(Expr::Sum(Prop::Power, set))),
        Cmp::Ge,
        Num::Fixed(6),
    )));
    assert_eq!(body.effects.first(), Some(&Effect::Intervening(want)));
}

#[test]
fn another_window_refuses_by_shape() {
    let f = face(&player_did(YOU, "ThisTurn", SIX));
    let err = lower::lower(&f).expect_err("ThisTurn refuses");
    assert!(err.starts_with("shape:player did"), "{err}");
}

#[test]
fn another_player_refuses_by_shape() {
    let f = face(&player_did(ACTIVE, "ThisCombat", SIX));
    let err = lower::lower(&f).expect_err("another player refuses");
    assert!(err.starts_with("shape:player did"), "{err}");
}

#[test]
fn a_non_constant_number_refuses_by_shape() {
    let f = face(&player_did(YOU, "ThisCombat", ANNOUNCED_X));
    let err = lower::lower(&f).expect_err("non-constant number refuses");
    assert!(err.starts_with("shape:player did"), "{err}");
}

#[test]
fn the_kinds_are_exempt_only_for_this_shape() {
    let s = mini_schema();
    let schema = Schema::new(&s).expect("schema");

    // The exact shape passes judge (all three kinds exempted).
    let good = face(&player_did(YOU, "ThisCombat", SIX));
    lower::judge(&schema, &good).expect("matching PlayerDid lowers through judge");

    // A second PlayerDid of another history in the same ability keeps
    // Condition::PlayerDid in the refusal.
    let other_pd = format!(
        r#"{{"kind": "PlayerDid", "args": {{
            "event": "PlayedLandNotFromHand",
            "player": {YOU},
            "window": "ThisTurn"
        }}}}"#
    );
    let both = format!(
        r#"{{"kind": "AllOf", "args": [{}, {other_pd}]}}"#,
        player_did(YOU, "ThisCombat", SIX),
    );
    let refused = lower::judge(&schema, &face(&both)).expect_err("mixed PlayerDid refuses");
    assert!(
        refused.iter().any(|r| r == "Condition::PlayerDid"),
        "{refused:?}"
    );
}
