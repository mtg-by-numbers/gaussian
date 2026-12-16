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
use gx_ir::filter::CardType;
use gx_ir::mana::{ManaRider, RiderUntil, Use};
use gx_ir::keyword::Keyword;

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
    let more = Effect::AddManaRider(Box::new(ManaRider {
        mana: vec![(Mana::R, 1)],
        keyword: Keyword::Haste,
        spell: Use::Creature,
        spell_subtype: None,
        until: RiderUntil::EndOfTurn,
    }));
    let fixed = || Effect::AddMana(vec![(Mana::R, 1)]);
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
