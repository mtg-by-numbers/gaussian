//! Mana that does not empty as steps end (CR 106.4, 500.5, 611.2a): a restriction inside
//! `AddManaPersists`, another duration and a mana ability refuse by name; the compiled class (row
//! 127, `0xFF`) is proven by the scenarios of the real cards.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::continuous::Duration;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::{CardType, Filter, PlayerRef};
use gx_ir::mana::{Gives, Mark, RiderUntil, SpentOn};
use gx_ir::players::{ForEach, Seats};
use gx_prog::op::Opcode;

/// An artifact whose tap ability adds `e`.
fn rock(e: Effect) -> Card {
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits::default(),
            body: Body {
                effects: vec![e],
                ..Body::default()
            },
        }],
        ..Card::default()
    }
}

#[test]
fn a_restriction_inside_another_duration_and_a_mana_ability_refuse_by_name() {
    let st = Subtypes::default();
    let persists = |e, d| Effect::AddManaPersists(Box::new(e), d);
    let fixed = || Effect::AddMana(vec![(Mana::R, 1)]);
    let mark = Mark {
        spells: SpentOn::Passes(Filter::Type(CardType::Creature)),
        gives: Gives::Haste(RiderUntil::EndOfTurn),
    };
    let more = Effect::AddManaMarked(Box::new(fixed()), Box::new(mark));
    assert_eq!(
        compile(&rock(persists(more, Duration::EndOfTurn)), &st).err(),
        Some("compile:mana persists restriction".to_owned())
    );
    assert_eq!(
        compile(&rock(persists(fixed(), Duration::Indefinite)), &st).err(),
        Some("compile:mana persists duration".to_owned())
    );
    assert_eq!(
        compile(&rock(persists(fixed(), Duration::EndOfTurn)), &st).err(),
        Some("compile:mana persists in a mana ability".to_owned())
    );
}

/// CR 106.4, 605.3b: "each player adds" is a mana ability, whose controller's own mana stands before the loop over the
/// others. Mana for the opponents alone is refused by name: no payment reads that ability.
#[test]
fn each_player_adds_is_your_own_mana_and_a_loop_over_the_others() {
    let st = Subtypes::default();
    let each = |seats| {
        rock(Effect::ForEachPlayer(Box::new(ForEach {
            binding: 255,
            seats,
            body: vec![Effect::AddManaFor(
                PlayerRef::Bound(255),
                Box::new(Effect::AddMana(vec![(Mana::R, 1)])),
            )],
        })))
    };
    let row = compile(&each(Seats::All), &st).expect("compiles");
    let ab = &row.abilities[0];
    assert!(ab.mana);
    let at = |o: Opcode| ab.ops.iter().position(|l| l.is(o));
    assert_eq!(at(Opcode::AddMana), Some(0), "{:?}", ab.ops);
    assert_eq!(at(Opcode::ForEachSeat), Some(1), "{:?}", ab.ops);
    assert_eq!(
        compile(&each(Seats::Opponents), &st).err(),
        Some("compile:mana for another player in a mana ability".to_owned())
    );
}
