//! A rule whose subject is a player compiles to the face's `player_rules`
//! (CR 402.2) and no layer part. Every player rule has its reader now; a
//! player rule under an object scope, another seat's rule and a fifth rule on
//! one face refuse by their own reason.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_front::ir::change::Change;
use gx_front::ir::filter::{ObjSet, PlayerRef, PlayerSet, Zone};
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
        meld: None,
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

/// CR 702.11c: the seat's hexproof is one rule, with no filter.
#[test]
fn player_hexproof_compiles_to_one_rule() {
    let r = rules(&card(
        YOU,
        &[&player_rule(r#"{"GrantKeyword":"Hexproof"}"#)],
    ));
    assert_eq!(
        r,
        vec![PlayerRule {
            kind: kind::HEXPROOF,
            ..PlayerRule::NONE
        }]
    );
}

/// CR 305.2: the count rides in `n`.
#[test]
fn an_additional_land_compiles_to_its_count() {
    let r = rules(&card(
        YOU,
        &[&player_rule(
            r#"{"AdditionalLandPlays":{"Exactly":{"kind":"Constant","args":2}}}"#,
        )],
    ));
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].kind, kind::EXTRA_LANDS);
    assert_eq!(r[0].n, 2);
}

/// Zero more lands is no rule the reader would count.
#[test]
fn zero_additional_lands_refuses() {
    let stat = StaticAbility {
        scope: IrScope::Players(PlayerSet::One(PlayerRef::You)),
        changes: vec![Change::Rule(Box::new(Rule::ExtraLands(0)))],
        cond: None,
    };
    let mut out = Vec::new();
    assert_eq!(
        gx_compile::player_rule::row(&stat, &Subtypes::default(), &mut out).expect_err("refused"),
        "engine:extra lands"
    );
}

/// CR 601.3e: the spell filter is the compiled one, tested on a spell's
/// printed characteristics.
#[test]
fn a_flash_grant_compiles_its_filter() {
    let r = rules(&card(
        YOU,
        &[&player_rule(
            r#"{"SpellTiming":{"spells":{"kind":"CardType","args":"Creature"},"timing":"Flash"}}"#,
        )],
    ));
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].kind, kind::FLASH_FOR);
    assert!(!r[0].filter.is_any(), "the creature filter is compiled");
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

/// CR 101.2: the stack-scoped prohibition of a counter is a face fact, not a
/// static row. The face is a creature, so no spell ability is needed.
#[test]
fn cant_be_countered_is_a_face_fact() {
    let json = format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Bear"],
                "mana_cost": [{{"Generic": 0}}],
                "power_toughness": [2, 2]
            }},
            "abilities": [{{
                "kind": "Keyword",
                "args": {{"kind": "Flash"}}
            }}, {{
                "kind": "Scoped",
                "args": {{
                    "zones": ["Stack"],
                    "condition": null,
                    "ability": {{
                        "kind": "Static",
                        "args": {{
                            "kind": "Ordinary",
                            "affected": {AFFECTED},
                            "changes": [{{"kind": "Rule", "args": {{"Prohibit": "Counter"}}}}]
                        }}
                    }}
                }}
            }}]
        }}"#
    );
    let row = compile(&json).expect("compiles");
    assert!(row.cant_be_countered);
    assert!(row.statics.is_empty());
}

/// The source spell on the stack, as the release writes it.
const AFFECTED: &str = r#"{"Objects":{"kind":"Zone","args":{"kind":"Spell","scope":{"Shared":"Stack"},"filter":{"kind":"SameObject","args":{"kind":"Source"}}}}}"#;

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

/// "Untap this during each other player's untap step" and the same of "all artifacts you control"
/// are rules of the seat whose filters say what untaps (CR 502.3); of permanents that are not its
/// controller's there is no such rule.
#[test]
fn untap_in_each_other_players_step_keeps_what_untaps() {
    use gx_front::ir::filter::{CardType, Filter, Relation};
    let rule = |scope: IrScope| {
        let stat = StaticAbility {
            scope,
            changes: vec![Change::Rule(Box::new(Rule::UntapEachOtherStep))],
            cond: None,
        };
        let mut out = Vec::new();
        gx_compile::player_rule::row(&stat, &Subtypes::default(), &mut out)
            .map(|taken| (taken, out))
    };
    let yours = |fs: Vec<Filter>| {
        IrScope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(fs),
        })
    };
    let (taken, own) = rule(IrScope::This).expect("compiles");
    assert!(taken && own.len() == 1 && own[0].kind == kind::UNTAP_OTHERS);
    let of = |t| rule(yours(vec![Filter::Type(t), Filter::Controller(Relation::You)]));
    let artifacts = of(CardType::Artifact).expect("compiles").1;
    let lands = of(CardType::Land).expect("compiles").1;
    assert!(!own[0].filter.is_any() && !artifacts[0].filter.is_any());
    assert_ne!(artifacts, lands);
    assert_ne!(own, artifacts);
    let all = rule(yours(vec![Filter::Controller(Relation::You)])).expect("compiles");
    assert!(all.1[0].filter.is_any());
    let anyones = rule(yours(vec![Filter::Type(CardType::Artifact)]));
    assert_eq!(anyones, Ok((false, Vec::new())));
}
