//! A player prohibition of the game's end compiles to one `ReplDef` of the
//! can't class (CR 101.2, 104.3a, 104.2b): "you can't lose the game" is a
//! `SeatLeaves` drop with qualifier `LOST`, affected its controller, and
//! "your opponents can't win the game" is a `GameOver` drop with qualifier
//! `WON`, affected every other seat. A prohibition on an object scope or
//! with a condition has no home here and refuses.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::replace::{ReplDef, class, filter, kind, qual, routine};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::statics::{Scope, StaticAbility, StaticCond};

/// An invented creature with the two release statics.
fn face() -> Card {
    Card {
        types: vec![CardType::Creature],
        abilities: vec![
            Ability::Static(StaticAbility {
                scope: Scope::Players(PlayerSet::One(PlayerRef::You)),
                changes: vec![Change::ProhibitGameEnd { win: false }],
                cond: None,
            }),
            Ability::Static(StaticAbility {
                scope: Scope::Players(PlayerSet::Opponents(PlayerRef::You)),
                changes: vec![Change::ProhibitGameEnd { win: true }],
                cond: None,
            }),
        ],
        ..Card::default()
    }
}

/// The compiled row of `card`, or the refusal compiling it gives.
fn compile(card: &Card) -> Result<layout::Row, String> {
    layout::compile(card, &Subtypes::default())
}

#[test]
fn the_two_prohibitions_compile_to_two_replacement_rows() {
    let row = compile(&face()).expect("the face compiles");
    assert!(
        row.player_rules.is_empty(),
        "a prohibition is no player rule"
    );
    let want = [
        ReplDef {
            kind: kind::SEAT_LEAVES,
            zq: 0,
            qualifier: qual::LOST,
            class: class::CANT,
            flags: 0,
            routine: routine::code(routine::DROP, 0),
            affected: filter::YOU,
            source: filter::ANY,
        },
        ReplDef {
            kind: kind::GAME_OVER,
            zq: 0,
            qualifier: qual::WON,
            class: class::CANT,
            flags: 0,
            routine: routine::code(routine::DROP, 0),
            affected: filter::OPPONENT,
            source: filter::ANY,
        },
    ];
    assert_eq!(row.repl, want);
}

/// The subject must be a player: the same change on its own source is no
/// replacement row this path serves.
#[test]
fn a_prohibition_on_an_object_scope_refuses() {
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Static(StaticAbility {
            scope: Scope::This,
            changes: vec![Change::ProhibitGameEnd { win: false }],
            cond: None,
        })],
        ..Card::default()
    };
    assert_eq!(
        compile(&card).expect_err("the static refuses"),
        "engine:prohibit game end scope"
    );
}

/// A conditional prohibition has no reader: the row would apply always.
#[test]
fn a_conditional_prohibition_refuses() {
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Static(StaticAbility {
            scope: Scope::Players(PlayerSet::One(PlayerRef::You)),
            changes: vec![Change::ProhibitGameEnd { win: false }],
            cond: Some(StaticCond::Monarch),
        })],
        ..Card::default()
    };
    assert_eq!(
        compile(&card).expect_err("the static refuses"),
        "engine:prohibit game end condition"
    );
}
