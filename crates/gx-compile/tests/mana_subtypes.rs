//! What restricted mana may be spent on, compiled (CR 106.6): a restriction by card type is a pair of codes in the
//! class byte of the `ADD_MANA` constant, and any other the class `64 + k` of row `k` of the program's
//! `mana_only` table; a repeated restriction keeps its row, and a new one takes the next.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{compile, identity};
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::{CardType, Filter};
use gx_ir::keyword::Keyword;
use gx_prog::filter::{Candidate, FilterCx, atom, sig, test};
use gx_prog::mana_only::{Row, cost};
use gx_ir::mana::{ManaMore, ManaRider, Only, Purpose, RiderUntil, Sources};

/// An artifact with "`{T}`: add `mana`, spend it as `only` says" (CR 106.6).
fn with(mana: (Mana, u8), only: Only) -> Card {
    making(Effect::AddManaMore(Box::new(ManaMore {
        mana: vec![mana],
        only: Some(only),
    })))
}

/// An artifact with "`{T}`: `made`".
fn making(made: Effect) -> Card {
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects: vec![made],
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

fn sub(name: &str) -> Filter {
    Filter::Subtype(name.to_owned())
}

fn ty(t: CardType) -> Filter {
    Filter::Type(t)
}

fn creature(of: Filter) -> Filter {
    Filter::AllOf(vec![ty(CardType::Creature), of])
}

/// Mana for the spells of `spells` alone.
fn cast(spells: Filter) -> Only {
    Only {
        spells: Some(spells),
        ..Only::default()
    }
}

/// Mana for the spells of `spells` and the abilities of the sources of `of`.
fn both(spells: Option<Filter>, of: Filter, any_zone: bool) -> Only {
    Only {
        spells,
        abilities: Some(Sources { of, any_zone }),
        ..Only::default()
    }
}

/// White mana for the spells of `subtype`.
fn well(subtype: &str) -> Card {
    with((Mana::W, 1), cast(sub(subtype)))
}

/// The restriction class of the first `ADD_MANA` constant of the card's first
/// ability (the key's low byte, `gx_state::event::mana::class`).
fn class(row: &gx_compile::layout::Row) -> u8 {
    let a = &row.abilities[0];
    a.words.first().copied().unwrap_or(0) as u8
}

/// CR 106.6, 205.3: the subtype's class is `64 + its place`, and the program
/// lists the subtype's id in that order; the same subtype again keeps its
/// place, a different one takes the next.
#[test]
fn a_spell_subtype_gets_a_class_past_the_card_types() {
    let st = Subtypes::default();
    let first = compile(&well("Angel"), &st).expect("a lone subtype compiles");
    assert_eq!(class(&first), 64, "the first subtype is class 64");
    let again = compile(&well("Angel"), &st).expect("the same subtype again compiles");
    assert_eq!(class(&again), 64, "one class per subtype, not per card");
    let next = compile(&well("Soldier"), &st).expect("a second subtype compiles");
    assert_eq!(class(&next), 65, "the second subtype is class 65");
    let subtypes = |r: &Row| r.spells.map(|f| (f.atoms_n, f.atoms[0].kind, f.atoms[0].value as u16));
    let of = |name| Some((1, atom::SUBTYPE, st.id(name).expect("an id")));
    let rows: Vec<_> = st.mana_only().iter().map(subtypes).collect();
    assert_eq!(rows, [of("Angel"), of("Soldier")]);
    // The unit is still a fixed production of white: the identity reads it
    // (CR 903.4).
    assert_eq!(identity(&well("Angel")) & 1, 1, "W is bit 0");
}

/// CR 106.6: a restriction by card type is the pair of codes; any other the engine tests has a place of the
/// program's list, one for each, whatever the order of its conditions.
#[test]
fn each_restriction_the_engine_tests_has_its_class() {
    use CardType::{Artifact, Creature, Instant, Land, Planeswalker, Sorcery};
    let st = Subtypes::default();
    let angel = st.id("Angel").expect("an id");
    let of = |o: Only| compile(&with((Mana::C, 1), o), &st).map(|r| class(&r));
    let not = |f: Filter| Filter::Not(Box::new(f));
    let ban = |t| Only {
        not: true,
        ..cast(not(ty(t)))
    };
    for (only, want) in [
        (cast(Filter::Any), 1 << 3),
        (cast(ty(Creature)), 2 << 3),
        (cast(ty(Artifact)), 3 << 3),
        (cast(ty(Planeswalker)), 4 << 3),
        (cast(Filter::AnyOf(vec![ty(Instant), ty(Sorcery)])), 5 << 3),
        (cast(Filter::AnyOf(vec![ty(Sorcery), ty(Instant)])), 5 << 3),
        (cast(not(ty(Creature))), 6 << 3),
        (both(None, Filter::Any, true), 1),
        (both(Some(ty(Artifact)), Filter::Any, true), 3 << 3 | 1),
        (both(Some(ty(Artifact)), ty(Artifact), false), 3 << 3 | 3),
        (both(None, ty(Land), false), 7),
    ] {
        assert_eq!(of(only.clone()), Ok(want), "{only:?}");
    }
    assert!(st.mana_only().is_empty(), "no row");
    let places = [
        (both(Some(ty(Artifact)), ty(Artifact), true)),
        (cast(sub("Angel"))),
        (cast(creature(sub("Angel")))),
        (both(Some(sub("Angel")), sub("Angel"), false)),
        (both(Some(sub("Angel")), sub("Angel"), true)),
        (cast(Filter::Colourless)),
        (cast(Filter::Keyword(Keyword::Devoid))),
        (ban(Artifact)),
        (cast(Filter::AnyOf(vec![ty(Creature), sub("Angel")]))),
        (both(None, Filter::Any, false)),
    ];
    for again in [false, true] {
        for (k, only) in places.iter().enumerate() {
            assert_eq!(of(only.clone()), Ok(64 + k as u8), "{only:?} {again}");
        }
    }
    let rows = st.mana_only();
    assert_eq!(rows.len(), places.len());
    // (spells, abilities, any zone, other costs) of an artifact, a creature and an Angel that is neither.
    let thing = |types: u16, sub: u16| Candidate {
        sig: u128::from(types) << sig::TYPES,
        subtypes: gx_prog::filter::object_subtypes([sub, 0, 0, 0, 0, 0]),
        ..Candidate::default()
    };
    let things = [thing(1, 0), thing(1 << 3, 0), thing(1 << 7, angel)];
    let says = |f: &Option<gx_prog::filter::Filter>| {
        let passes = |c| f.as_ref().is_some_and(|f| test(f, c, &FilterCx::default()));
        [0, 1, 2].map(|i: usize| passes(&things[i]))
    };
    let (none, all) = ([false; 3], [true; 3]);
    let (artifact, named) = ([true, false, false], [false, false, true]);
    for (k, spells, abilities, any_zone, costs) in [
        (0, artifact, artifact, true, 0),
        (1, named, none, false, 0),
        (2, none, none, false, 0),
        (3, named, named, false, 0),
        (4, named, named, true, 0),
        (7, artifact, all, true, cost::ALL),
        (8, [false, true, true], none, false, 0),
        (9, none, all, false, 0),
    ] {
        let r = &rows[k];
        let got = (says(&r.spells), says(&r.abilities), r.any_zone, r.costs);
        assert_eq!(got, (spells, abilities, any_zone, costs), "{:?}", places[k]);
    }
}

/// A program holds 64 wordings, one class each: the one after them refuses by name, gets no class of another,
/// and changes nothing for those before it. [`Subtypes::next_judged`] empties the wordings and nothing else.
#[test]
fn the_sixty_fifth_wording_of_a_program_refuses_by_name() {
    let st = Subtypes::default();
    let name = |k: usize| format!("Kind{k}");
    let of = |k: usize| compile(&well(&name(k)), &st).map(|r| class(&r));
    for k in 0..64 {
        assert_eq!(of(k), Ok(64 + k as u8), "wording {k}");
    }
    let rows = st.mana_only();
    for _ in 0..2 {
        assert_eq!(of(64), Err("compile:mana subtypes".to_owned()));
        assert_eq!((of(0), of(63)), (Ok(64), Ok(127)));
        assert_eq!(st.mana_only(), rows, "the table is as it was");
    }
    let id = st.id(&name(64));
    st.next_judged();
    assert!(st.mana_only().is_empty());
    assert_eq!((of(64), st.id(&name(64))), (Ok(64), id), "a program of its own");
}

/// CR 106.6a: what no class says is refused by one name, never a part of it dropped.
#[test]
fn a_restriction_the_engine_does_not_test_refuses() {
    use CardType::Creature;
    let st = Subtypes::default();
    let purpose = Only {
        purposes: vec![Purpose::XCost],
        ..cast(sub("Equipment"))
    };
    let not = |o: Only| Only { not: true, ..o };
    for only in [
        Only::default(),
        purpose,
        // CR 607.2d: what the source chose is known for creature spells of the type alone.
        cast(Filter::ChosenType),
        both(Some(creature(Filter::ChosenType)), ty(Creature), false),
        both(None, creature(Filter::ChosenType), true),
        cast(Filter::Not(Box::new(Filter::SameObject(gx_ir::filter::ObjRef::Source)))),
        not(both(None, Filter::Any, true)),
    ] {
        let got = compile(&with((Mana::C, 1), only.clone()), &st);
        assert!(got.is_err(), "{only:?}");
    }
    assert!(st.mana_only().is_empty());
}

/// CR 106.1, 605.1a, 106.6, 205.3: one mana of any colour for a creature
/// spell of one subtype compiles to one mana ability per colour, W U B R G,
/// each unit of one class: a place of its own in the program's list (not the
/// place of any spell of the subtype), flagged a creature spell. "Any colour"
/// prints no symbol, so the identity reads none (CR 903.4).
#[test]
fn any_colour_for_a_creature_spell_of_a_subtype_splits_per_colour() {
    let st = Subtypes::default();
    let card = with((Mana::Any, 1), cast(creature(sub("Dragon"))));
    let plain = compile(&well("Dragon"), &st).expect("any Dragon spell compiles");
    assert_eq!(class(&plain), 64);
    let row = compile(&card, &st).expect("any colour for a Dragon creature spell compiles");
    assert_eq!(row.abilities.len(), 5, "one ability per colour");
    for (i, a) in row.abilities.iter().enumerate() {
        let w = a.words.first().copied().unwrap_or(0);
        assert_eq!(w as u8, 65, "a class of its own");
        assert_eq!(
            (w >> 8) as u8 & 0xf,
            i as u8,
            "colour {i} in W U B R G order"
        );
        assert!(a.mana, "each is a mana ability (CR 605.1a)");
    }
    assert_eq!(st.mana_only().len(), 2);
    assert_eq!(identity(&card), 0, "any colour prints no symbol");
}

/// One mana of any colour left outside a mana ability (here beside a
/// target, CR 605.1a) is not split, and refuses by name.
#[test]
fn any_colour_outside_a_mana_ability_refuses() {
    let st = Subtypes::default();
    let any = Effect::AddManaMore(Box::new(ManaMore {
        mana: vec![(Mana::Any, 1)],
        only: Some(cast(ty(CardType::Creature))),
    }));
    let card = making(Effect::May(vec![any]));
    assert!(compile(&card, &st).is_err());
}

/// A rider of `keyword`, red, for creature spells of `of`, until `until`.
fn rider(keyword: Keyword, of: Option<&str>, until: RiderUntil) -> Effect {
    Effect::AddManaRider(Box::new(ManaRider {
        mana: vec![(Mana::R, 1)],
        spells: match of {
            Some(name) => creature(sub(name)),
            None => ty(CardType::Creature),
        },
        keyword,
        until,
    }))
}

/// CR 106.6, 702.10, 611.2a, 903.4: `Effect::AddManaRider` compiles to a unit whose class
/// is a haste row of the program's table (one row for each distinct subtype and end, the
/// face keeps it with its grant, no trigger); its printed mana symbol counts for colour
/// identity; any keyword but haste refuses by name.
#[test]
fn add_mana_rider_compiles_a_haste_row_and_counts_for_identity() {
    use gx_prog::mana_rider as table;
    let st = Subtypes::default();
    let eot = making(rider(Keyword::Haste, None, RiderUntil::EndOfTurn));
    let row = compile(&eot, &st).expect("compiles");
    assert_eq!(row.abilities[0].words[0] as u8, table::class(0));
    let r = &row.riders[0];
    assert_eq!(
        (r.row, r.test, r.arg, r.grant, r.trigger),
        (0, table::ANY_CREATURE, 0, table::HASTE_EOT, None)
    );
    let sub = making(rider(Keyword::Haste, Some("Dragon"), RiderUntil::Indefinite));
    let row = compile(&sub, &st).expect("compiles");
    let r = &row.riders[0];
    let dragon = st.id("Dragon").unwrap();
    assert_eq!(
        (r.row, r.test, r.arg, r.grant, r.trigger),
        (1, table::CREATURE_SUBTYPE, dragon, table::HASTE_INDEF, None)
    );
    let again = compile(&eot, &st).expect("again");
    assert_eq!(again.abilities[0].words[0] as u8, table::class(0), "one row each");
    assert_eq!(identity(&eot), 1 << 3, "R is bit 3");
    let flying = making(rider(Keyword::Flying, None, RiderUntil::EndOfTurn));
    assert_eq!(
        compile(&flying, &st).err(),
        Some("compile:mana rider keyword".to_owned())
    );
}
