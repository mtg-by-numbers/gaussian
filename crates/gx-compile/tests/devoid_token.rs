//! A token face with devoid is colourless (CR 702.114a, 604.3, 613.3): the
//! recipe's colours do not come back after the card path zeroes them.

gx_alloc::install!();

use gx_compile::effects;
use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::statics;
use gx_compile::tokens;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::continuous::Continuous;
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{CardType, Colour, ObjRef, ObjSet};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::tokens::TokenFace;

fn spirit(abilities: Vec<Ability>) -> TokenFace {
    TokenFace {
        name: None,
        types: vec![CardType::Creature],
        supertypes: vec![],
        subtypes: vec!["Spirit".into()],
        colours: vec![Colour::R],
        pt: Some((1, 1)),
        abilities,
        back: None,
        tapped: false,
    }
}

#[test]
fn a_devoid_token_face_is_colourless() {
    let f = spirit(vec![Ability::Keyword(Keyword::Devoid)]);
    let row = tokens::face(&f, &Subtypes::default())
        .expect("compiles")
        .row;
    assert_eq!(row.colours, 0);
}

#[test]
fn a_token_face_without_devoid_keeps_its_colour() {
    let row = tokens::face(&spirit(vec![]), &Subtypes::default())
        .expect("compiles")
        .row;
    assert_eq!(row.colours, 1 << 3);
}

fn static_grant(k: Keyword) -> StaticAbility {
    StaticAbility {
        scope: Scope::This,
        changes: vec![Change::GrantKeyword(k)],
        cond: None,
    }
}

fn spell_grant(k: Keyword) -> Card {
    Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects: vec![Effect::Continuous(Continuous {
                duration: gx_ir::continuous::Duration::EndOfTurn,
                changes: vec![Change::GrantKeyword(k)],
                on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
            })],
            ..Default::default()
        })],
        ..Card::default()
    }
}

/// CR 702.114a, 604.3, 613.3: a static ability granting `Keyword::Devoid`
/// refuses in `gx-compile::statics` and `gx-compile::layout` instead of
/// emitting an inert layer-6 `AddKeywords(DEVOID)` part.
#[test]
fn static_granting_devoid_refuses_in_compile() {
    let st = Subtypes::default();
    let s = static_grant(Keyword::Devoid);
    assert_eq!(
        statics::row(&s, &st, &mut Vec::new()).unwrap_err(),
        "engine:granted devoid"
    );
    let card = Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Static(s)],
        ..Card::default()
    };
    assert_eq!(
        layout::compile(&card, &st).unwrap_err(),
        "engine:granted devoid"
    );

    // Positive guard: granting an ordinary keyword still compiles.
    statics::row(&static_grant(Keyword::Flying), &st, &mut Vec::new())
        .expect("flying grant compiles");
}

/// CR 702.114a, 604.3, 613.3: a continuous effect granting `Keyword::Devoid`
/// refuses in `gx-compile::effects` and `gx-compile::layout` instead of
/// emitting an inert layer-6 `AddKeywords(DEVOID)` part.
#[test]
fn continuous_effect_granting_devoid_refuses_in_compile() {
    let st = Subtypes::default();
    let card = spell_grant(Keyword::Devoid);
    assert_eq!(
        effects::rows(&card, &st).unwrap_err(),
        "engine:granted devoid"
    );
    assert_eq!(
        layout::compile(&card, &st).unwrap_err(),
        "engine:granted devoid"
    );

    // Positive guard: granting an ordinary keyword still compiles.
    let ok = spell_grant(Keyword::Flying);
    effects::rows(&ok, &st).expect("flying effect compiles");
    layout::compile(&ok, &st).expect("flying spell compiles");
}
