//! "Does not untap during its controller's untap step" compiles to the rules
//! part naming the signature's spare byte (`Op::Rule(1 << 4)`, CR 502.3,
//! 613.11), and the compile's bit is the view's shifted spare bit.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::rule::{self, CANT_UNTAP};
use gx_compile::statics::Op;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::filter::CardType;
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope, StaticAbility};

/// CR 502.3: the rule is one static part with the spare byte's bit.
#[test]
fn cant_untap_compiles_to_the_spare_bit() {
    let card = Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        abilities: vec![Ability::Static(StaticAbility {
            scope: Scope::This,
            changes: vec![Change::Rule(Box::new(Rule::CantUntap))],
            cond: None,
        })],
        ..Card::default()
    };
    let row = layout::compile(&card, &Subtypes::default()).expect("cant-untap static compiles");
    assert_eq!(CANT_UNTAP, 1 << 4);
    assert_eq!(rule::bits(&Rule::CantUntap), Some(CANT_UNTAP));
    assert_eq!(rule::op(&Rule::CantUntap), Some(Op::Rule(CANT_UNTAP)));
    assert_eq!(row.statics.len(), 1);
    assert_eq!(row.statics[0].parts.len(), 1);
    assert_eq!(row.statics[0].parts[0].op, Op::Rule(CANT_UNTAP));
    assert!(row.statics[0].parts[0].scope.self_only);
}

/// CR 702.3b, 510.1c: the two combat rules are spare bits too, above the
/// byte of the flags, and a goad's marker is none of them.
#[test]
fn the_defender_and_toughness_rules_compile_to_spare_bits() {
    use gx_compile::rule::{GOAD, IGNORE_DEFENDER, TOUGHNESS_DAMAGE};
    assert_eq!(IGNORE_DEFENDER, 8 << 4);
    assert_eq!(TOUGHNESS_DAMAGE, 16 << 4);
    assert_eq!(rule::bits(&Rule::IgnoreDefender), Some(IGNORE_DEFENDER));
    assert_eq!(rule::bits(&Rule::ToughnessDamage), Some(TOUGHNESS_DAMAGE));
    assert_eq!(rule::effect_op(&Rule::IgnoreDefender), Some(Op::Rule(IGNORE_DEFENDER)));
    for bit in [IGNORE_DEFENDER, TOUGHNESS_DAMAGE] {
        assert_eq!(bit & GOAD, 0);
    }
    for r in [Rule::IgnoreDefender, Rule::ToughnessDamage] {
        let card = Card {
            types: vec![CardType::Creature],
            pt: Some((0, 4)),
            abilities: vec![Ability::Static(StaticAbility {
                scope: Scope::This,
                changes: vec![Change::Rule(Box::new(r.clone()))],
                cond: None,
            })],
            ..Card::default()
        };
        let row = layout::compile(&card, &Subtypes::default()).expect("the static compiles");
        assert_eq!(row.statics[0].parts.len(), 1);
        assert_eq!(row.statics[0].parts[0].op, rule::op(&r).expect("a part"));
    }
}
