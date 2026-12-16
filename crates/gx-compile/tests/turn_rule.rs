//! `Effect::TurnRule` compiles to one `GRANT_RULE` op for the rule it names
//! (CR 611.2a, 305.2); a rule it does not build refuses by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::effect::{Body, Effect};
use gx_ir::rule::Rule;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::player_rule::{FOR_GAME, kind};

fn body(rule: Rule) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::TurnRule(rule)],
        ..Default::default()
    }
}

/// Additional land plays are one `GRANT_RULE` of kind `EXTRA_LANDS` and the
/// number.
#[test]
fn extra_land_plays_compile_to_grant_rule() {
    let c = compile(&body(Rule::ExtraLands(2)), &Subtypes::default()).expect("compiles");
    let op = c
        .ops
        .iter()
        .filter_map(|&w| Instr::decode(w).ok())
        .find(|i| i.op == Opcode::GrantRule)
        .expect("a GRANT_RULE op");
    assert_eq!(op.args[0], Arg::Imm(u16::from(kind::EXTRA_LANDS)));
    assert_eq!(op.args[1], Arg::Imm(2));
}

/// Hexproof for the turn is one `GRANT_RULE` of kind `HEXPROOF` (CR 702.11c).
#[test]
fn hexproof_compiles_to_grant_rule() {
    let c = compile(&body(Rule::Hexproof), &Subtypes::default()).expect("compiles");
    let op = c
        .ops
        .iter()
        .filter_map(|&w| Instr::decode(w).ok())
        .find(|i| i.op == Opcode::GrantRule)
        .expect("a GRANT_RULE op");
    assert_eq!(op.args[0], Arg::Imm(u16::from(kind::HEXPROOF)));
    assert_eq!(op.args[1], Arg::Imm(0));
}

/// A rule this op does not build, and zero more plays, refuse.
#[test]
fn other_rules_refuse() {
    let refused = |r| compile(&body(r), &Subtypes::default()).expect_err("refuses");
    assert_eq!(refused(Rule::NoMaxHandSize), "engine:turn rule");
    assert_eq!(refused(Rule::ExtraLands(0)), "engine:turn rule");
}

/// One resolution owns one row of a kind, so the same rule given twice by one
/// body refuses by name (CR 305.2).
#[test]
fn the_same_rule_twice_in_one_body_refuses() {
    let two = Body {
        targets: Vec::new(),
        effects: vec![
            Effect::TurnRule(Rule::ExtraLands(1)),
            Effect::TurnRule(Rule::ExtraLands(1)),
        ],
        ..Default::default()
    };
    let e = compile(&two, &Subtypes::default()).expect_err("refuses");
    assert_eq!(e, "engine:turn rule given twice");
}

/// Hexproof until the controller's next turn is the same op with the kind's
/// until bit set (CR 611.2a, 500.1); another rule with it refuses by name.
#[test]
fn hexproof_until_your_next_turn_sets_the_until_bit() {
    let until = |r| Body {
        targets: Vec::new(),
        effects: vec![Effect::TurnRuleUntilYourNextTurn(r)],
        ..Default::default()
    };
    let c = compile(&until(Rule::Hexproof), &Subtypes::default()).expect("compiles");
    let op = c
        .ops
        .iter()
        .filter_map(|&w| Instr::decode(w).ok())
        .find(|i| i.op == Opcode::GrantRule)
        .expect("a GRANT_RULE op");
    let want = u16::from(kind::HEXPROOF) | gx_prog::player_rule::UNTIL_NEXT_TURN;
    assert_eq!(op.args[0], Arg::Imm(want));
    let e = compile(&until(Rule::ExtraLands(1)), &Subtypes::default()).expect_err("refuses");
    assert_eq!(e, "engine:turn rule");
}

fn grant(b: &Body) -> Instr {
    compile(b, &Subtypes::default())
        .expect("compiles")
        .ops
        .iter()
        .filter_map(|&w| Instr::decode(w).ok())
        .find(|i| i.op == Opcode::GrantRule)
        .expect("a GRANT_RULE op")
}

/// Flash for the turn is `GRANT_RULE #FLASH_FOR` with the filter as its number:
/// 1 for any spell, 2 plus the type's signature bit for one type (CR 601.3e).
#[test]
fn flash_compiles_with_its_filter_as_the_number() {
    use gx_ir::filter::{CardType, Filter};
    let any = grant(&body(Rule::FlashSpells(Filter::Any)));
    assert_eq!(any.args[0], Arg::Imm(u16::from(kind::FLASH_FOR)));
    assert_eq!(any.args[1], Arg::Imm(1));
    let creature = grant(&body(Rule::FlashSpells(Filter::Type(CardType::Creature))));
    assert_eq!(creature.args[1], Arg::Imm(2 + CardType::Creature as u16));
    let refused = compile(
        &body(Rule::FlashSpells(Filter::Not(Box::new(Filter::Type(CardType::Creature))))),
        &Subtypes::default(),
    );
    assert_eq!(refused.expect_err("refuses"), "engine:turn rule flash filter");
}

/// No maximum hand size for the game is `GRANT_RULE` with the game bit on its
/// kind (CR 402.2, 611.2a); a game rule never is a rule for the turn.
#[test]
fn a_game_rule_carries_the_game_bit() {
    let game = Body {
        targets: Vec::new(),
        effects: vec![Effect::GameRule(Rule::NoMaxHandSize)],
        ..Default::default()
    };
    let op = grant(&game);
    assert_eq!(op.args[0], Arg::Imm(u16::from(kind::NO_MAX_HAND) | FOR_GAME));
}

/// Casting spells from your graveyard this turn is `GRANT_RULE #CAST_FROM_GRAVE`
/// with 1 for any spell or `1 + subtype_id` for one subtype (CR 601.3, 611.2a).
#[test]
fn cast_from_graveyard_compiles_with_filter_number() {
    use gx_ir::filter::{CardType, Filter};
    let any = grant(&body(Rule::CastFromGraveyard(Filter::Any)));
    assert_eq!(any.args[0], Arg::Imm(u16::from(kind::CAST_FROM_GRAVE)));
    assert_eq!(any.args[1], Arg::Imm(1));

    let st = Subtypes::default();
    let zombie_id = st.id("Zombie").expect("subtype id");
    let c = compile(&body(Rule::CastFromGraveyard(Filter::Subtype("Zombie".into()))), &st)
        .expect("compiles");
    let op = c
        .ops
        .iter()
        .filter_map(|&w| Instr::decode(w).ok())
        .find(|i| i.op == Opcode::GrantRule)
        .expect("a GRANT_RULE op");
    assert_eq!(op.args[0], Arg::Imm(u16::from(kind::CAST_FROM_GRAVE)));
    assert_eq!(op.args[1], Arg::Imm(1 + zombie_id));

    let refused = compile(
        &body(Rule::CastFromGraveyard(Filter::Type(CardType::Creature))),
        &st,
    );
    assert_eq!(refused.expect_err("refuses"), "engine:turn rule cast filter");
}
