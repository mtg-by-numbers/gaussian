//! A combat tax from card text compiles to one combat check (CR 508.1g-508.1h,
//! 509.1d): the 004 enchantment's `{2}` on attacking its controller's seat
//! becomes one `AttackCost`/`AttackingYou` check of generic 2 in the face's
//! `Row::combat`, the seat-and-planeswalkers shape `AttackingYouOrYours`, and a
//! block tax `BlockCost`/`AllCreatures`. Any other static scope refuses
//! `engine:combat tax scope`; a tax gated on any condition other than "as long
//! as this is untapped" or "as long as this is attacking" refuses
//! `engine:combat tax condition`, and the two the engine serves ride on the
//! check's `flags` (CR 611.3a); `{X}` `engine:combat tax cost`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_compile::statics::cond;
use gx_front::ir::change::Change;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::cost::ManaCost;
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope as IrScope, StaticAbility, StaticCond};
use gx_prog::combat::{Check, Kind, MAX_PER_FACE, Scope};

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

/// A card whose one static is `change` over `affected`: an enchantment.
fn card(affected: &str, change: &str) -> String {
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
                    "changes": [{change}]
                }}
            }}]
        }}"#
    )
}

/// Every creature on the battlefield (`every creature`).
const EVERY_CREATURE: &str = r#"{"Objects": {"kind": "Zone", "args": {"kind": "Permanent", "scope": {"Shared": "Battlefield"}, "filter": {"kind": "CardType", "args": "Creature"}}}}"#;

/// The source itself.
const THIS: &str = r#"{"Objects": {"kind": "One", "args": {"kind": "Source"}}}"#;

/// The release's shape of the 004 enchantment's change: `{2}` for each
/// creature that attacks the source's controller (CR 508.1g).
const SEAT_TAX: &str = r#"{"kind": "Rule", "args": {"CombatCost": {
    "action": {"Attack": {"Players": {"kind": "One", "args": {"kind": "AbilityController"}}}},
    "cost": {"parts": [{"Mana": [{"Generic": 2}]}]},
    "payer": {"kind": "DeclaringPlayer"}}}}"#;

/// CR 508.1h: the same over the seat and the planeswalkers it controls.
const WALKER_TAX: &str = r#"{"kind": "Rule", "args": {"CombatCost": {
    "action": {"Attack": {"PlayersAndPlaneswalkers": {"kind": "One", "args": {"kind": "AbilityController"}}}},
    "cost": {"parts": [{"Mana": [{"Generic": 2}]}]},
    "payer": {"kind": "DeclaringPlayer"}}}}"#;

/// CR 509.1d: creatures can't block unless their controller pays.
const BLOCK_TAX: &str = r#"{"kind": "Rule", "args": {"CombatCost": {
    "action": {"Block": {"kind": "Any"}},
    "cost": {"parts": [{"Mana": [{"Generic": 2}]}]},
    "payer": {"kind": "DeclaringPlayer"}}}}"#;

fn compile(json: &str) -> Result<Row, String> {
    let card = lower::lower(&face_rec(json))?;
    layout::compile(&card, &Subtypes::default())
}

fn checks(json: &str) -> Vec<Check> {
    compile(json).expect("compiles").combat
}

#[test]
fn the_seat_tax_compiles_to_one_attack_cost_check() {
    let c = checks(&card(EVERY_CREATURE, SEAT_TAX));
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].kind, Kind::AttackCost);
    assert_eq!(c[0].scope, Scope::AttackingYou);
    assert_eq!(c[0].flags, 0);
    let mut want = [0u8; 8];
    want[gx_prog::spell::GENERIC] = 2;
    assert_eq!(c[0].pips, want);
}

#[test]
fn the_walker_tax_compiles_to_the_walker_scope() {
    let c = checks(&card(EVERY_CREATURE, WALKER_TAX));
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].kind, Kind::AttackCost);
    assert_eq!(c[0].scope, Scope::AttackingYouOrYours);
}

/// A cost with coloured and generic pips keeps both (CR 107.4a): the check's
/// `Pips` is the served form, so the colour must not be folded into generic.
#[test]
fn a_coloured_cost_keeps_its_pips() {
    let white = SEAT_TAX.replace(
        r#"[{"Generic": 2}]"#,
        r#"[{"Generic": 2}, {"Color": "White"}, {"Color": "White"}]"#,
    );
    let c = checks(&card(EVERY_CREATURE, &white));
    assert_eq!(c.len(), 1);
    let mut want = [0u8; 8];
    want[0] = 2;
    want[gx_prog::spell::GENERIC] = 2;
    assert_eq!(c[0].pips, want);
}

#[test]
fn the_block_tax_compiles_to_one_block_cost_check() {
    let c = checks(&card(EVERY_CREATURE, BLOCK_TAX));
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].kind, Kind::BlockCost);
    assert_eq!(c[0].scope, Scope::AllCreatures);
}

/// A tax is not a layer part: the static holds no part, so the layer walk
/// has nothing to sweep.
#[test]
fn a_tax_is_no_layer_part() {
    let row = compile(&card(EVERY_CREATURE, SEAT_TAX)).expect("compiles");
    assert_eq!(row.statics.len(), 1);
    assert!(row.statics[0].parts.is_empty());
}

/// Another scope is not every creature: a tax on the source only refuses.
#[test]
fn another_scope_refuses() {
    assert_eq!(
        compile(&card(THIS, SEAT_TAX)).expect_err("refused"),
        "engine:combat tax scope"
    );
}

/// A tax on a static with a game-state condition refuses: a check carries no
/// condition (CR 604.3, 611.3a; M1L-5b adds the two that say "while untapped"
/// and "while attacking"). The front end builds no condition, so the static
/// is hand-built here.
#[test]
fn a_conditional_tax_refuses() {
    let tax = Change::Rule(Box::new(Rule::AttackTax {
        cost: ManaCost {
            generic: 2,
            ..ManaCost::default()
        },
        walkers: false,
    }));
    let stat = StaticAbility {
        scope: every_creature(),
        changes: vec![tax],
        cond: Some(StaticCond::Monarch),
    };
    let mut out = Vec::new();
    assert_eq!(
        gx_compile::statics::row(&stat, &Subtypes::default(), &mut out).expect_err("refused"),
        "engine:combat tax condition"
    );
    assert!(out.is_empty());
}

/// Every creature on the battlefield (the one scope a tax serves).
fn every_creature() -> IrScope {
    IrScope::Objects(gx_ir::filter::ObjSet::Zone {
        zone: gx_ir::filter::Zone::Battlefield,
        players: None,
        filter: gx_ir::filter::Filter::Type(gx_ir::filter::CardType::Creature),
    })
}

/// A `{1}` attack tax on every creature's attack on the source's controller.
fn attack_tax() -> Change {
    Change::Rule(Box::new(Rule::AttackTax {
        cost: ManaCost {
            generic: 1,
            ..ManaCost::default()
        },
        walkers: true,
    }))
}

/// CR 611.3a, 110.5: "as long as this is untapped" is not a layer condition
/// on a tax: it is the check's `SOURCE_UNTAPPED` flag, read at the
/// declaration, and the static row takes no condition code.
#[test]
fn an_untapped_tax_sets_the_source_untapped_flag() {
    let stat = StaticAbility {
        scope: every_creature(),
        changes: vec![attack_tax()],
        cond: Some(StaticCond::SourceUntapped),
    };
    let mut out = Vec::new();
    let r = gx_compile::statics::row(&stat, &Subtypes::default(), &mut out).expect("compiles");
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].kind, Kind::AttackCost);
    assert_eq!(out[0].flags, 1);
    assert_eq!(out[0].flags, gx_prog::combat::flags::SOURCE_UNTAPPED);
    assert_eq!(r.cond, cond::NONE);
    assert!(r.parts.is_empty());
}

/// CR 611.3a, 506.4: "as long as this is attacking" is the check's
/// `SOURCE_ATTACKING` flag.
#[test]
fn an_attacking_tax_sets_the_source_attacking_flag() {
    let stat = StaticAbility {
        scope: every_creature(),
        changes: vec![attack_tax()],
        cond: Some(StaticCond::SourceAttacking),
    };
    let mut out = Vec::new();
    let r = gx_compile::statics::row(&stat, &Subtypes::default(), &mut out).expect("compiles");
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].flags, 2);
    assert_eq!(out[0].flags, gx_prog::combat::flags::SOURCE_ATTACKING);
    assert_eq!(r.cond, cond::NONE);
}

/// CR 611.3a, 506.4: a static whose own layer part needs "while attacking"
/// keeps the condition for the layer walk (`cond::SOURCE_ATTACKING`), and
/// its tax still reads it off the check's flags.
#[test]
fn an_attacking_condition_over_a_layer_part_is_kept() {
    let stat = StaticAbility {
        scope: every_creature(),
        changes: vec![
            attack_tax(),
            Change::Pump {
                power: gx_ir::change::Amount::Fixed(1),
                toughness: gx_ir::change::Amount::Fixed(1),
            },
        ],
        cond: Some(StaticCond::SourceAttacking),
    };
    let mut out = Vec::new();
    let r = gx_compile::statics::row(&stat, &Subtypes::default(), &mut out).expect("compiles");
    assert_eq!(r.cond, cond::SOURCE_ATTACKING);
    assert_eq!(out[0].flags, gx_prog::combat::flags::SOURCE_ATTACKING);
}

/// `{X}` has no served pips: the check would charge nothing.
#[test]
fn an_x_cost_refuses() {
    let x_tax = SEAT_TAX.replace(r#"[{"Generic": 2}]"#, r#"["X"]"#);
    assert_eq!(
        compile(&card(EVERY_CREATURE, &x_tax)).expect_err("refused"),
        "engine:combat tax cost"
    );
}

/// A fifth check on one face refuses (routine ids leave room for four).
#[test]
fn a_fifth_check_refuses() {
    let five = format!("{SEAT_TAX}, {SEAT_TAX}, {SEAT_TAX}, {SEAT_TAX}, {SEAT_TAX}");
    assert_eq!(MAX_PER_FACE, 4);
    assert_eq!(
        compile(&card(EVERY_CREATURE, &five)).expect_err("refused"),
        "engine:combat checks"
    );
}

/// The two tax rules order apart by cost in `gx_ir::statics::key`.
#[test]
fn two_taxes_with_different_costs_order_apart() {
    let cheap = checks(&card(EVERY_CREATURE, SEAT_TAX));
    let dear = checks(&card(
        EVERY_CREATURE,
        &SEAT_TAX.replace(r#"{"Generic": 2}"#, r#"{"Generic": 3}"#),
    ));
    assert_ne!(cheap, dear);
    let a = Rule::AttackTax {
        cost: gx_ir::cost::ManaCost {
            generic: 2,
            ..Default::default()
        },
        walkers: false,
    };
    let b = Rule::AttackTax {
        cost: gx_ir::cost::ManaCost {
            generic: 3,
            ..Default::default()
        },
        walkers: false,
    };
    let c = Rule::AttackTax {
        cost: gx_ir::cost::ManaCost {
            generic: 2,
            ..Default::default()
        },
        walkers: true,
    };
    let k = |r| gx_ir::statics::key(&gx_ir::change::Change::Rule(Box::new(r)));
    assert_ne!(k(a.clone()), k(b));
    assert_ne!(k(a.clone()), k(c));
    let block = Rule::BlockTax(ManaCost {
        generic: 2,
        ..Default::default()
    });
    assert_ne!(k(a.clone()), k(block));
    assert_ne!(k(a.clone()), k(Rule::CantAttack));
    assert_ne!(k(a), k(Rule::CantBeBlocked));
}
