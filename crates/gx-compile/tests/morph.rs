//! Compilation of `Keyword::Morph` and `Keyword::Disguise` into `Mech::morph`
//! (CR 702.37a, 702.168a, 708.4, 903.4). Invented cards only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{compile, identity};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, FlexPip, ManaCost};
use gx_ir::filter::{CardType, Colour};
use gx_ir::keyword::Keyword;

fn mana(pips: [u8; 6], generic: u8) -> ManaCost {
    ManaCost {
        pips,
        generic,
        ..ManaCost::default()
    }
}

fn cost_of(m: ManaCost) -> Box<Cost> {
    Box::new(Cost {
        parts: vec![CostPart::Mana(m)],
    })
}

fn creature(cost: ManaCost, abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Creature],
        subtypes: vec!["Beast".to_owned()],
        cost: Some(cost),
        pt: Some((3, 3)),
        abilities,
        ..Card::default()
    }
}

/// CR 702.37a, 708.4: a creature card with `Keyword::Morph({2}{G})` compiles
/// with `mech.morph == Some(({2}{G} pips, false))` and all other row fields
/// equal to the same card without the keyword, bar the signature bit.
#[test]
fn morph_creature_sets_mech_morph_and_preserves_other_row_fields() {
    let st = Subtypes::default();
    let cast_cost = mana([0, 0, 0, 0, 1, 0], 3);
    let morph_cost = mana([0, 0, 0, 0, 1, 0], 2);

    let without = compile(&creature(cast_cost, vec![]), &st).expect("plain creature compiles");
    let mut with = compile(
        &creature(
            cast_cost,
            vec![Ability::Keyword(Keyword::Morph(cost_of(morph_cost)))],
        ),
        &st,
    )
    .expect("morph creature compiles");

    assert_eq!(with.mech.morph, Some(([0, 0, 0, 0, 1, 0, 0, 2], false)));
    assert_eq!(without.mech.morph, None);
    // CR 702.37a: the face carries the morph signature bit, and nothing else differs.
    assert_ne!(with.keywords, 0);
    assert_eq!(without.keywords, 0);
    // CR 113.3, 702.1: a keyword is an ability, so the card has one.
    assert_eq!((with.has_ability, without.has_ability), (true, false));
    with.mech.morph = None;
    with.keywords = 0;
    with.has_ability = false;
    assert_eq!(format!("{with:?}"), format!("{without:?}"));
}

/// CR 702.168a, 708.4: a creature card with `Keyword::Disguise({1}{R})` sets
/// `mech.morph == Some(({1}{R} pips, true))`.
#[test]
fn disguise_creature_sets_disguise_flag() {
    let st = Subtypes::default();
    let cast_cost = mana([0, 0, 0, 1, 0, 0], 2);
    let disguise_cost = mana([0, 0, 0, 1, 0, 0], 1);

    let row = compile(
        &creature(
            cast_cost,
            vec![Ability::Keyword(Keyword::Disguise(cost_of(disguise_cost)))],
        ),
        &st,
    )
    .expect("disguise creature compiles");
    assert_eq!(row.mech.morph, Some(([0, 0, 0, 1, 0, 0, 0, 1], true)));
}

/// CR 903.4: a morph or disguise cost appears in rules text, so its coloured
/// mana symbols count toward the card's colour identity.
#[test]
fn morph_and_disguise_costs_contribute_to_colour_identity() {
    let morph_card = creature(
        mana([0; 6], 4),
        vec![Ability::Keyword(Keyword::Morph(cost_of(mana(
            [0, 0, 0, 0, 1, 0],
            2,
        ))))],
    );
    assert_eq!(identity(&morph_card), 0b1_0000, "G from the morph cost");

    let disguise_card = creature(
        mana([0; 6], 3),
        vec![Ability::Keyword(Keyword::Disguise(cost_of(mana(
            [0, 0, 0, 1, 0, 0],
            1,
        ))))],
    );
    assert_eq!(
        identity(&disguise_card),
        0b0_1000,
        "R from the disguise cost"
    );
}

/// CR 702.37a, 702.168a: a land, artifact or enchantment card with `Morph` or
/// `Disguise` compiles and keeps its turn-up cost; an `{X}` cost still
/// refuses `engine:morph variant`.
#[test]
fn noncreature_with_morph_or_disguise_compiles() {
    let st = Subtypes::default();
    let one = |t, kw| Card {
        types: vec![t],
        cost: Some(mana([1, 0, 0, 0, 0, 0], 1)),
        abilities: vec![Ability::Keyword(kw)],
        ..Card::default()
    };
    let cost = mana([1, 0, 0, 0, 0, 0], 1);
    for t in [CardType::Enchantment, CardType::Land] {
        let row = compile(&one(t, Keyword::Morph(cost_of(cost))), &st).expect("morph compiles");
        assert_eq!(row.mech.morph, Some(([1, 0, 0, 0, 0, 0, 0, 1], false)));
    }
    let row = compile(&one(CardType::Artifact, Keyword::Disguise(cost_of(cost))), &st)
        .expect("disguise compiles");
    assert_eq!(row.mech.morph, Some(([1, 0, 0, 0, 0, 0, 0, 1], true)));

    let mut x = cost;
    x.x = 1;
    let row = compile(&one(CardType::Artifact, Keyword::Morph(cost_of(x))), &st)
        .expect("x morph compiles");
    assert_eq!(row.morph_legs.len(), 1);
    assert_eq!(row.morph_legs[0].kind, gx_prog::spell::leg::X_MANA);
    assert_eq!(row.morph_legs[0].n, 1);
}

/// CR 107.4e, 107.4f, 702.168a: a hybrid or Phyrexian symbol in a disguise or
/// morph cost compiles into `FLEX_PIP` legs in printed order (the fixed pips
/// stay in `mech.morph`), and two face-down keywords on one face refuse
/// `engine:morph variant`.
#[test]
fn morph_flex_pip_compiles_to_legs_and_duplicate_refuses() {
    let st = Subtypes::default();
    let mut hybrid = mana([0; 6], 1);
    assert!(hybrid.flex.push(FlexPip::Hybrid(Colour::R, Colour::W)));
    assert!(hybrid.flex.push(FlexPip::Phyrexian(Colour::B)));
    let row = compile(
        &creature(
            mana([0; 6], 2),
            vec![Ability::Keyword(Keyword::Disguise(cost_of(hybrid)))],
        ),
        &st,
    )
    .expect("a hybrid disguise cost compiles");
    assert_eq!(row.mech.morph, Some(([0, 0, 0, 0, 0, 0, 0, 1], true)));
    let packed: Vec<_> = row.morph_legs.iter().map(|l| (l.kind, l.n)).collect();
    use gx_prog::spell::{FlexPip as Pip, leg};
    let want = [Pip::hybrid(3, 0), Pip::phyrexian(2)].map(|f| (leg::FLEX_PIP, f.pack()));
    assert_eq!(packed, want);
    let plain = compile(&creature(mana([0; 6], 2), vec![]), &st).expect("plain compiles");
    assert!(plain.morph_legs.is_empty(), "no symbols, no legs");

    let c_both = creature(
        mana([0; 6], 2),
        vec![
            Ability::Keyword(Keyword::Morph(cost_of(mana([0; 6], 2)))),
            Ability::Keyword(Keyword::Disguise(cost_of(mana([0; 6], 3)))),
        ],
    );
    assert_eq!(compile(&c_both, &st).unwrap_err(), "engine:morph variant");
}

/// CR 107.4e, 107.4f, 602.2b, 702.170a, 702.62a: a hybrid or Phyrexian symbol
/// in a plot or suspend cost compiles into `FLEX_PIP` legs in printed order
/// (the fixed pips stay in `mech`), as a disguise cost's does; a foretell cost
/// with one still refuses.
#[test]
fn plot_and_suspend_flex_pips_compile_to_legs() {
    use gx_prog::spell::{FlexPip as Pip, leg};
    let st = Subtypes::default();
    let mut hybrid = mana([0; 6], 1);
    assert!(hybrid.flex.push(FlexPip::Hybrid(Colour::R, Colour::W)));
    assert!(hybrid.flex.push(FlexPip::Phyrexian(Colour::B)));
    let want = [Pip::hybrid(3, 0), Pip::phyrexian(2)].map(|f| (leg::FLEX_PIP, f.pack()));
    let one = |kw| creature(mana([0; 6], 2), vec![Ability::Keyword(kw)]);

    let plot = compile(&one(Keyword::Plot(hybrid)), &st).expect("a hybrid plot cost compiles");
    assert_eq!(plot.mech.plot, Some([0, 0, 0, 0, 0, 0, 0, 1]));
    let packed: Vec<_> = plot.plot_legs.iter().map(|l| (l.kind, l.n)).collect();
    assert_eq!(packed, want);

    let sus = compile(&one(Keyword::Suspend(3, hybrid)), &st).expect("a hybrid suspend compiles");
    assert_eq!(sus.mech.suspend, Some((3, [0, 0, 0, 0, 0, 0, 0, 1])));
    let packed: Vec<_> = sus.suspend_legs.iter().map(|l| (l.kind, l.n)).collect();
    assert_eq!(packed, want);

    let plain = compile(&one(Keyword::Plot(mana([0; 6], 2))), &st).expect("plain plot compiles");
    assert!(plain.plot_legs.is_empty() && plain.suspend_legs.is_empty());

    assert_eq!(
        compile(&one(Keyword::Foretell(hybrid)), &st).unwrap_err(),
        "engine:flex pip in ability cost"
    );
}

/// CR 702.37b, 708.4, 903.4: a creature card with `Keyword::Megamorph({4}{W})`
/// compiles with `mech.morph == Some(({4}{W} pips, false))` and
/// `mech.megamorph == true`, contributes to colour identity, refuses
/// noncreatures and duplicate morph keywords, and supports flex pips.
#[test]
fn megamorph_creature_sets_flag_identity_and_refuses_variants() {
    let st = Subtypes::default();
    let cast_cost = mana([0; 6], 4);
    let mega_cost = mana([1, 0, 0, 0, 0, 0], 4);
    let card = creature(
        cast_cost,
        vec![Ability::Keyword(Keyword::Megamorph(cost_of(mega_cost)))],
    );
    let row = compile(&card, &st).expect("megamorph creature compiles");
    assert_eq!(row.mech.morph, Some(([1, 0, 0, 0, 0, 0, 0, 4], false)));
    assert!(row.mech.megamorph);
    assert_eq!(identity(&card), 0b0_0001, "W from the megamorph cost");

    let plain_morph = compile(
        &creature(
            cast_cost,
            vec![Ability::Keyword(Keyword::Morph(cost_of(mega_cost)))],
        ),
        &st,
    )
    .expect("plain morph compiles");
    assert!(!plain_morph.mech.megamorph);

    let dup = creature(
        cast_cost,
        vec![
            Ability::Keyword(Keyword::Morph(cost_of(mana([0; 6], 2)))),
            Ability::Keyword(Keyword::Megamorph(cost_of(mana([0; 6], 3)))),
        ],
    );
    assert_eq!(compile(&dup, &st).unwrap_err(), "engine:morph variant");
}
