//! "Does not untap during its controller's untap step" compiles to the rules
//! part naming the signature's spare byte (`Op::Rule(1 << 4)`, CR 502.3,
//! 613.11), and the compile's bit is the view's shifted spare bit.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::rule::{self, CANT_UNTAP, MUST_BE_BLOCKED_BY_ALL};
use gx_compile::statics::Op;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, Zone};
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

/// CR 509.1c, 613.11: "all creatures able to block it do so" compiles to spare
/// bit 1 (`Op::Rule(32)`) for both a static ability and a one-turn effect.
#[test]
fn must_block_all_compiles_to_spare_bit_one_in_static_and_effect() {
    assert_eq!(MUST_BE_BLOCKED_BY_ALL, 2 << 4);
    assert_eq!(
        rule::bits(&Rule::MustBeBlockedByAll),
        Some(MUST_BE_BLOCKED_BY_ALL)
    );
    assert_eq!(
        rule::op(&Rule::MustBeBlockedByAll),
        Some(Op::Rule(MUST_BE_BLOCKED_BY_ALL))
    );
    let stat = Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        abilities: vec![Ability::Static(StaticAbility {
            scope: Scope::This,
            changes: vec![Change::Rule(Box::new(Rule::MustBeBlockedByAll))],
            cond: None,
        })],
        ..Card::default()
    };
    let row = layout::compile(&stat, &Subtypes::default()).expect("static compiles");
    assert_eq!(row.statics[0].parts[0].op, Op::Rule(MUST_BE_BLOCKED_BY_ALL));
    assert!(row.statics[0].parts[0].scope.self_only);

    let spell = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::Type(CardType::Creature),
                players: Players::All,
            }],
            effects: vec![Effect::Continuous(Continuous {
                on: Recipient::Target(0),
                duration: Duration::EndOfTurn,
                changes: vec![Change::Rule(Box::new(Rule::MustBeBlockedByAll))],
            })],
            ..Body::default()
        })],
        ..Card::default()
    };
    let row = layout::compile(&spell, &Subtypes::default()).expect("spell compiles");
    assert_eq!(row.effects.spell[0][0].op, Op::Rule(MUST_BE_BLOCKED_BY_ALL));
}
