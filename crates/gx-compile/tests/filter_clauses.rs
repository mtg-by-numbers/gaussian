//! Filter clause simplification and target type bitmasks (CR 105.2, 115.1):
//! multi-type object targets peel their type disjunction into `Target.types`
//! (a 16-bit card-type bitmask) instead of spending filter clauses; a
//! five-colour disjunction folds to `!Colourless`; duplicate, contradictory
//! and subsumed DNF clauses collapse before the four-clause limit.

gx_alloc::install!();

use gx_compile::filter::{self, Site, Subtypes};
use gx_compile::layout::{self, types};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Colour, Filter, ObjRef, ObjSet, Relation, Zone};
use gx_prog::filter::{self as pf, Candidate, FilterCx, sig};

fn candidate_with(types_mask: u16, colours_byte: u8) -> Candidate {
    let mut sig_bits = 0u128;
    sig_bits |= u128::from(types_mask) << sig::TYPES;
    let col = u128::from(colours_byte)
        | if colours_byte == 0 { 1 << 5 } else { 0 }
        | if colours_byte.count_ones() > 1 {
            1 << 6
        } else {
            0
        };
    sig_bits |= col << sig::COLOURS;
    sig_bits |= (1u128 << (Zone::Battlefield as u32)) << sig::ZONE;
    Candidate {
        sig: sig_bits,
        ..Candidate::default()
    }
}

#[test]
fn five_type_object_target_compiles_via_target_types_bitmask() {
    let five_types = Filter::AnyOf(vec![
        Filter::Type(CardType::Artifact),
        Filter::Type(CardType::Creature),
        Filter::Type(CardType::Enchantment),
        Filter::Type(CardType::Land),
        Filter::Type(CardType::Planeswalker),
    ]);
    let spell = Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Battlefield),
                players: Players::All,
                filter: Filter::AllOf(vec![five_types, Filter::Controller(Relation::Opponent)]),
            }],
            effects: vec![Effect::Destroy(ObjSet::One(ObjRef::Target(0)))],
        })],
        ..Card::default()
    };
    let row = layout::compile(&spell, &Subtypes::default()).expect("five-type target compiles");
    assert_eq!(row.targets.len(), 1);
    assert_eq!(
        row.targets[0].types,
        types::ARTIFACT | types::CREATURE | types::ENCHANTMENT | types::LAND | types::PLANESWALKER
    );
    assert_eq!(row.targets[0].filter.n, 1);
}

#[test]
fn five_colour_disjunction_folds_to_not_colourless() {
    let colored = Filter::AnyOf(vec![
        Filter::Colour(Colour::W),
        Filter::Colour(Colour::U),
        Filter::Colour(Colour::B),
        Filter::Colour(Colour::R),
        Filter::Colour(Colour::G),
    ]);
    let compiled = filter::compile(&colored, Site::Other, &Subtypes::default())
        .expect("five-colour disjunction compiles in one clause");
    assert_eq!(compiled.n, 1);
    let fx = FilterCx {
        controller: 0,
        source: 0,
    };
    assert!(!pf::test(
        &compiled,
        &candidate_with(types::CREATURE, 0),
        &fx
    ));
    for bit in 0..5u8 {
        assert!(pf::test(
            &compiled,
            &candidate_with(types::CREATURE, 1 << bit),
            &fx
        ));
    }
    assert!(pf::test(
        &compiled,
        &candidate_with(types::CREATURE, 0b10101),
        &fx
    ));
}

#[test]
fn subsumed_and_duplicate_clauses_collapse_before_clause_limit() {
    // `(Creature AND Artifact) OR (Creature AND Enchantment) OR (Creature AND Land) OR Creature`
    // expands to 4 clauses, plus another redundant branch -> 5 raw clauses, subsumed to 1 (`Creature`).
    let f = Filter::AnyOf(vec![
        Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Type(CardType::Artifact),
        ]),
        Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Type(CardType::Enchantment),
        ]),
        Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Type(CardType::Land),
        ]),
        Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Type(CardType::Planeswalker),
        ]),
        Filter::Type(CardType::Creature),
    ]);
    let compiled =
        filter::compile(&f, Site::Other, &Subtypes::default()).expect("subsumed filter compiles");
    assert_eq!(compiled.n, 1);
}

#[test]
fn six_permanent_types_disjunction_folds_to_one_clause() {
    let perm_card = Filter::AllOf(vec![
        Filter::Subtype("Soldier".into()),
        Filter::AnyOf(vec![
            Filter::Type(CardType::Artifact),
            Filter::Type(CardType::Battle),
            Filter::Type(CardType::Creature),
            Filter::Type(CardType::Enchantment),
            Filter::Type(CardType::Land),
            Filter::Type(CardType::Planeswalker),
        ]),
    ]);
    let st = Subtypes::default();
    let compiled = filter::compile(&perm_card, Site::Other, &st)
        .expect("permanent-card disjunction compiles in one clause");
    assert_eq!(compiled.n, 1);
    let fx = FilterCx {
        controller: 0,
        source: 0,
    };
    let soldier = st.id("Soldier").unwrap();
    let with_soldier = |t: u16| {
        let mut c = candidate_with(t, 1);
        c.subtypes = [soldier, 0, 0, 0];
        c
    };
    let kindred = 1u16 << filter::type_bit(CardType::Kindred);

    for perm in [
        types::ARTIFACT,
        types::BATTLE,
        types::CREATURE,
        types::ENCHANTMENT,
        types::LAND,
        types::PLANESWALKER,
        kindred | types::ENCHANTMENT,
    ] {
        assert!(
            pf::test(&compiled, &with_soldier(perm), &fx),
            "permanent type mask {perm:#06x} should match"
        );
    }

    for non_perm in [0u16, kindred, types::INSTANT, types::SORCERY] {
        assert!(
            !pf::test(&compiled, &with_soldier(non_perm), &fx),
            "non-permanent type mask {non_perm:#06x} should not match"
        );
    }

    // Bare six-permanent-type disjunction (no other signature bits) must not
    // collapse to Filter::ANY and must still reject typeless and Kindred-only.
    let bare = Filter::AnyOf(vec![
        Filter::Type(CardType::Artifact),
        Filter::Type(CardType::Battle),
        Filter::Type(CardType::Creature),
        Filter::Type(CardType::Enchantment),
        Filter::Type(CardType::Land),
        Filter::Type(CardType::Planeswalker),
    ]);
    let bare_compiled =
        filter::compile(&bare, Site::Other, &st).expect("bare permanent disjunction compiles");
    assert_eq!(bare_compiled.n, 1);
    assert!(!bare_compiled.is_any());
    assert!(pf::test(
        &bare_compiled,
        &candidate_with(types::CREATURE, 1),
        &fx
    ));
    assert!(!pf::test(&bare_compiled, &candidate_with(0, 1), &fx));
    assert!(!pf::test(&bare_compiled, &candidate_with(kindred, 1), &fx));
    assert!(!pf::test(
        &bare_compiled,
        &candidate_with(types::INSTANT, 1),
        &fx
    ));
}
