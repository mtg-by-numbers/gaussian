//! A rule whose subject is a player compiles to the face's `player_rules`
//! (CR 402.2) and no layer part. The rules whose reader is not built yet, a
//! player rule under an object scope, another seat's rule and a fifth rule on
//! one face refuse by their own reason.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_front::ir::change::Change;
use gx_front::ir::filter::{ObjSet, PlayerSet, Zone};
use gx_front::ir::rule::Rule;
use gx_front::ir::statics::{Scope as IrScope, StaticAbility};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_prog::player_rule::{MAX_PER_FACE, PlayerRule, kind};

fn face_rec(card_json: &str) -> FaceRec {
    let v = gx_front::json::parse(card_json.as_bytes()).expect("valid json");
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        card: v,
    }
}

/// A card whose one static is `changed` over `affected`: an enchantment.
fn card(affected: &str, changes: &[&str]) -> String {
    format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Enchantment"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{{"Generic": 0}}]
            }},
            "abilities": [{{
                "kind": "Static",
                "args": {{
                    "kind": "Ordinary",
                    "affected": {affected},
                    "changes": [{}]
                }}
            }}]
        }}"#,
        changes.join(",")
    )
}

fn compile(json: &str) -> Result<Row, String> {
    let card = lower::lower(&face_rec(json))?;
    layout::compile(&card, &Subtypes::default())
}

/// "You", the static's controller.
const YOU: &str = r#"{"Players":{"kind":"One","args":{"kind":"AbilityController"}}}"#;

fn player_rule(rule: &str) -> String {
    format!(r#"{{"kind":"PlayerRule","args":{rule}}}"#)
}

fn rules(json: &str) -> Vec<PlayerRule> {
    compile(json).expect("compiles").player_rules
}

#[test]
fn an_unlimited_hand_size_compiles_to_one_rule() {
    let r = rules(&card(YOU, &[&player_rule(r#"{"HandSize":"Unlimited"}"#)]));
    assert_eq!(
        r,
        vec![PlayerRule {
            kind: kind::NO_MAX_HAND,
            ..PlayerRule::NONE
        }]
    );
}

/// The three rules whose reader is not built yet refuse by their own name,
/// never serve a row nothing reads (M1L-16b, M1L-16c, M1L-16e).
#[test]
fn a_rule_without_its_reader_refuses_by_name() {
    let refused = |rule: &str| compile(&card(YOU, &[&player_rule(rule)])).expect_err("refused");
    assert_eq!(
        refused(r#"{"AdditionalLandPlays":{"Exactly":{"kind":"Constant","args":2}}}"#),
        "engine:extra lands"
    );
    assert_eq!(
        refused(
            r#"{"SpellTiming":{"spells":{"kind":"CardType","args":"Creature"},"timing":"Flash"}}"#
        ),
        "engine:flash for"
    );
    assert_eq!(
        refused(r#"{"GrantKeyword":"Hexproof"}"#),
        "engine:player hexproof"
    );
}

/// A player rule is not a layer part: the static holds none, so the layer
/// walk has nothing to sweep.
#[test]
fn a_player_rule_is_no_layer_part() {
    let row =
        compile(&card(YOU, &[&player_rule(r#"{"HandSize":"Unlimited"}"#)])).expect("compiles");
    assert!(row.statics.is_empty());
    assert_eq!(row.player_rules.len(), 1);
}

/// A fifth rule on one face refuses: routine ids leave room for four.
#[test]
fn a_fifth_player_rule_refuses() {
    let rule = player_rule(r#"{"HandSize":"Unlimited"}"#);
    let five = vec![rule.as_str(); 5];
    assert_eq!(MAX_PER_FACE, 4);
    assert_eq!(
        compile(&card(YOU, &five)).expect_err("refused"),
        "engine:player rules"
    );
}

/// A player rule under an object scope is a layer part the engine cannot
/// make, so it refuses rather than drop the rule (a hand-built static).
#[test]
fn a_player_rule_under_an_object_scope_refuses() {
    let stat = StaticAbility {
        scope: this(),
        changes: vec![Change::Rule(Box::new(Rule::NoMaxHandSize))],
        cond: None,
    };
    let mut out = Vec::new();
    assert_eq!(
        gx_compile::statics::row(&stat, &Subtypes::default(), &mut out).expect_err("refused"),
        "engine:player rule scope"
    );
    assert!(out.is_empty());
}

/// A rule for every seat has no home: the reader walks the permanents one
/// seat controls (a hand-built static).
#[test]
fn a_rule_for_every_seat_refuses() {
    let stat = StaticAbility {
        scope: IrScope::Players(PlayerSet::All),
        changes: vec![Change::Rule(Box::new(Rule::NoMaxHandSize))],
        cond: None,
    };
    let mut out = Vec::new();
    assert_eq!(
        gx_compile::player_rule::row(&stat, &Subtypes::default(), &mut out).expect_err("refused"),
        "engine:player rule scope"
    );
    assert!(out.is_empty());
}

/// The source itself on the battlefield (an object scope).
fn this() -> IrScope {
    IrScope::Objects(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: gx_front::ir::filter::Filter::Type(gx_front::ir::filter::CardType::Creature),
    })
}
