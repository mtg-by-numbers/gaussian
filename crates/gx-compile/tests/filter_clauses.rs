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
use gx_ir::filter::{CardType, Colour, Filter, ObjRef, ObjSet, Prop, Relation, Zone};
use gx_ir::value::{Cmp, Value as Num};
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
            ..Default::default()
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
        attached: 0,
        source_card: 0,
        ..FilterCx::default()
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
    // `(Creature AND Artifact) OR (Creature AND Enchantment) OR (Creature AND Land)
    // OR (Creature AND Planeswalker) OR Creature` has 5 raw clauses; all four
    // narrower conjunctions are subsumed by `Creature`, leaving only `Creature`.
    let narrower = [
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
    ];
    let st = Subtypes::default();
    let expected =
        filter::compile(&Filter::Type(CardType::Creature), Site::Other, &st).expect("creature");
    let creature_bit = u128::from(types::CREATURE) << sig::TYPES;
    let fx = FilterCx {
        controller: 0,
        source: 0,
        attached: 0,
        source_card: 0,
        ..FilterCx::default()
    };

    // Broad clause last: exercises `keep.retain(|k| !subsumes(&c, k))`.
    let mut broad_last = narrower.to_vec();
    broad_last.push(Filter::Type(CardType::Creature));
    let compiled_last = filter::compile(&Filter::AnyOf(broad_last), Site::Other, &st)
        .expect("subsumed filter (broad last) compiles");

    // Broad clause first plus a duplicate: exercises `keep.iter().any(|k| subsumes(k, &c))`.
    let mut broad_first = vec![Filter::Type(CardType::Creature)];
    broad_first.extend(narrower.iter().cloned());
    broad_first.push(Filter::Type(CardType::Creature));
    let compiled_first = filter::compile(&Filter::AnyOf(broad_first), Site::Other, &st)
        .expect("subsumed filter (broad first) compiles");

    for compiled in [compiled_last, compiled_first] {
        assert_eq!(compiled.n, 1);
        assert_eq!(compiled.atoms_n, 0);
        assert_eq!(compiled.clauses[0].mask, creature_bit);
        assert_eq!(compiled.clauses[0].want, creature_bit);
        assert_eq!(compiled.clauses[0].patch, pf::patch::NONE);
        assert_eq!(compiled, expected);

        // Bare Creature matches (proves narrower `Creature AND X` did not survive).
        assert!(pf::test(
            &compiled,
            &candidate_with(types::CREATURE, 0),
            &fx
        ));
        for other in [
            types::ARTIFACT,
            types::ENCHANTMENT,
            types::LAND,
            types::PLANESWALKER,
        ] {
            assert!(pf::test(
                &compiled,
                &candidate_with(types::CREATURE | other, 0),
                &fx
            ));
            assert!(!pf::test(&compiled, &candidate_with(other, 0), &fx));
        }
        assert!(!pf::test(
            &compiled,
            &candidate_with(types::INSTANT, 0),
            &fx
        ));
        assert!(!pf::test(&compiled, &candidate_with(0, 0), &fx));
    }

    // Partial subsumption: `(Creature AND Artifact) OR (Creature AND Land) OR
    // Creature OR Enchantment` drops the two narrower creature clauses and keeps
    // both `Creature` and `Enchantment`.
    let partial = Filter::AnyOf(vec![
        narrower[0].clone(),
        narrower[2].clone(),
        Filter::Type(CardType::Creature),
        Filter::Type(CardType::Enchantment),
    ]);
    let compiled_partial =
        filter::compile(&partial, Site::Other, &st).expect("partial subsumption compiles");
    let enchant_bit = u128::from(types::ENCHANTMENT) << sig::TYPES;
    assert_eq!(compiled_partial.n, 2);
    assert_eq!(compiled_partial.atoms_n, 0);
    assert_eq!(
        (
            compiled_partial.clauses[0].mask,
            compiled_partial.clauses[0].want
        ),
        (creature_bit, creature_bit)
    );
    assert_eq!(
        (
            compiled_partial.clauses[1].mask,
            compiled_partial.clauses[1].want
        ),
        (enchant_bit, enchant_bit)
    );
    assert!(pf::test(
        &compiled_partial,
        &candidate_with(types::CREATURE, 0),
        &fx
    ));
    assert!(pf::test(
        &compiled_partial,
        &candidate_with(types::ENCHANTMENT, 0),
        &fx
    ));
    assert!(!pf::test(
        &compiled_partial,
        &candidate_with(types::ARTIFACT, 0),
        &fx
    ));
    assert!(!pf::test(
        &compiled_partial,
        &candidate_with(types::LAND, 0),
        &fx
    ));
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
        attached: 0,
        source_card: 0,
        ..FilterCx::default()
    };
    let soldier = st.id("Soldier").unwrap();
    let with_soldier = |t: u16| {
        let mut c = candidate_with(t, 1);
        c.subtypes = [soldier, 0, 0, 0, 0, 0, 0, 0];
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

/// CR 208.3: a set of permanents asked its power or toughness is one of creatures, said or not; one
/// asked its mana value is of any permanents, and a card elsewhere has the power printed on it.
#[test]
fn a_set_asked_for_its_power_is_of_creatures() {
    let of = |zone: Zone, p: Prop, creature: bool| {
        let mut parts = vec![
            Filter::Permanent,
            Filter::Compare(p, Cmp::Eq, Num::Fixed(0)),
        ];
        parts.extend(creature.then_some(Filter::Type(CardType::Creature)));
        let set = ObjSet::Zone {
            zone,
            players: None,
            filter: Filter::AllOf(parts),
        };
        let body = Body {
            effects: vec![Effect::Destroy(set)],
            ..Default::default()
        };
        let c = gx_compile::routine::compile(&body, &Subtypes::default()).expect("compiles");
        (c.ops, c.words)
    };
    for p in [Prop::Power, Prop::Toughness] {
        assert_eq!(
            of(Zone::Battlefield, p, false),
            of(Zone::Battlefield, p, true)
        );
        assert_ne!(of(Zone::Graveyard, p, false), of(Zone::Graveyard, p, true));
    }
    let mana_value = |creature| of(Zone::Battlefield, Prop::ManaValue, creature);
    assert_ne!(mana_value(false), mana_value(true));
}
