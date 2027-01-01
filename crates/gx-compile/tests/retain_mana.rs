//! The retained-mana static compiles to a player rule of the face (CR 500.5,
//! 106.4): one rule per colour, the colour's mana type in `n`. Under an object
//! scope it refuses as a player rule does.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_front::ir::ability::Ability;
use gx_front::ir::card::Card;
use gx_front::ir::change::Change;
use gx_front::ir::filter::{CardType, Colour, PlayerRef, PlayerSet};
use gx_front::ir::statics::{Scope, StaticAbility};
use gx_prog::player_rule::{PlayerRule, kind, whom};

/// An enchantment whose one static over `scope` makes `changes`.
fn compile(scope: Scope, changes: Vec<Change>) -> Result<Row, String> {
    let card = Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Static(StaticAbility {
            scope,
            changes,
            cond: None,
        })],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default())
}

fn you() -> Scope {
    Scope::Players(PlayerSet::One(PlayerRef::You))
}

/// CR 500.5: red retained is one rule whose `n` is red's mana type (W U B R G).
#[test]
fn retain_red_compiles_to_one_rule() {
    let row = compile(you(), vec![Change::RetainMana(Colour::R)]).expect("compiles");
    assert_eq!(
        row.player_rules,
        vec![PlayerRule {
            kind: kind::RETAIN_MANA,
            n: 3,
            ..PlayerRule::NONE
        }]
    );
    assert!(row.statics.is_empty(), "no layer part");
}

/// CR 500.5: every colour has its own type number.
#[test]
fn each_colour_has_its_type() {
    for (c, n) in [
        (Colour::W, 0),
        (Colour::U, 1),
        (Colour::B, 2),
        (Colour::R, 3),
        (Colour::G, 4),
    ] {
        let row = compile(you(), vec![Change::RetainMana(c)]).expect("compiles");
        assert_eq!(row.player_rules.first().map(|r| r.n), Some(n));
    }
}

/// "Players don't lose unspent red mana" binds every player (CR 500.5, 611.3a).
#[test]
fn a_rule_for_every_player_says_so() {
    let scope = Scope::Players(PlayerSet::All);
    let row = compile(scope, vec![Change::RetainMana(Colour::R)]).expect("compiles");
    let r = row.player_rules.first().expect("a rule");
    assert_eq!((r.kind, r.n), (kind::RETAIN_MANA | whom::EACH, 3));
}

/// CR 500.5, 106.4, 119.3: what unspent mana becomes is the same rule with the type past the kept ones, and so is
/// the life that lost mana costs, past the types.
#[test]
fn what_unspent_mana_becomes_or_costs_is_in_the_same_rule() {
    use gx_ir::rule::Rule;
    use gx_prog::player_rule::retain::{BECOMES, COSTS_LIFE};
    let of = |x| {
        let row = compile(you(), vec![Change::Rule(Box::new(x))]).expect("compiles");
        let r = row.player_rules.first().expect("a rule");
        assert_eq!(r.kind, kind::RETAIN_MANA);
        r.n
    };
    assert_eq!(of(Rule::ManaBecomes(None)), BECOMES + 5);
    assert_eq!(of(Rule::ManaBecomes(Some(Colour::B))), BECOMES + 2);
    assert_eq!(of(Rule::ManaBecomes(Some(Colour::R))), BECOMES + 3);
    assert_eq!(of(Rule::ManaCostsLife), COSTS_LIFE);
}
