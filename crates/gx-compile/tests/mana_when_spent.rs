//! Mana that makes a trigger when it is spent (CR 106.6, 603.7a): the compile gives
//! the production a rider class (`0x80 | row`), compiles the trigger as one of the
//! face's granted rows and records the row and the trigger's index (`Row::riders`).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
use gx_ir::mana::{Gives, Mark, SpentOn};
use gx_ir::value::Value;
use gx_prog::mana_rider as table;

/// An artifact with a mana ability: add {G}, and gain `life` when it is spent on a Dragon creature spell.
fn stone(life: i32) -> Card {
    let gain = Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(life));
    let body = |effects| Body {
        effects,
        ..Body::default()
    };
    let dragon = vec![Filter::Type(CardType::Creature), Filter::Subtype("Dragon".into())];
    let mark = Mark {
        spells: SpentOn::Passes(Filter::AllOf(dragon)),
        gives: Gives::Trigger(Box::new(body(vec![gain]))),
    };
    let made = Effect::AddMana(vec![(Mana::G, 1)]);
    let rider = Effect::AddManaMarked(Box::new(made), Box::new(mark));
    let cost = Cost {
        parts: vec![CostPart::Tap],
    };
    let ability = Ability::Activated {
        cost,
        limits: Limits::default(),
        body: body(vec![rider]),
    };
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![ability],
        ..Card::default()
    }
}

/// The unit's class is a rider row; the face records the row, its test and its
/// granted trigger; the same rider shares its row, another takes the next, and a
/// 127th refuses by name (the row is 7 bits, and two rows are the persisting units').
#[test]
fn a_rider_gets_a_row_and_a_granted_trigger() {
    let st = Subtypes::default();
    let row = compile(&stone(2), &st).expect("compiles");
    let class = |r: &gx_compile::layout::Row| r.abilities[0].words[0] as u8;
    assert_eq!(class(&row), table::class(0));
    let r = &row.riders[0];
    assert_eq!((r.row, r.gives, r.trigger), (0, table::gives::NONE, Some(0)));
    assert!(r.spells.is_some());
    assert_eq!((row.triggers.len(), row.own_triggers), (1, 0));
    assert_eq!(class(&compile(&stone(2), &st).expect("again")), 0x80);
    assert_eq!(class(&compile(&stone(3), &st).expect("next")), 0x81);
    (4..98).for_each(|n| drop(compile(&stone(n), &st).expect("a row")));
    assert_eq!(
        compile(&stone(98), &st).err(),
        Some("compile:mana riders".to_owned())
    );
}

/// [`stone`] with its mana as `change` makes it.
fn with(change: impl Fn(&mut Effect, &mut Mark)) -> Card {
    let mut card = stone(2);
    let Ability::Activated { body, .. } = &mut card.abilities[0] else {
        unreachable!()
    };
    let Effect::AddManaMarked(made, mark) = &mut body.effects[0] else {
        unreachable!()
    };
    change(made, mark);
    card
}

/// The spells that share a type with a commander are no filter (CR 903.3, 205.3m).
#[test]
fn a_rider_for_a_commander_type_has_no_filter() {
    let card = with(|_, m| m.spells = SpentOn::SharesCommanderType);
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!((row.riders[0].spells, row.riders[0].trigger), (None, Some(0)));
}

/// What a unit gives the spell itself is a row with no trigger (CR 614.1c, 101.2); another gift is another row.
#[test]
fn what_a_unit_gives_the_spell_is_a_row_with_no_trigger() {
    let st = Subtypes::default();
    let all = [
        (Gives::Counter, table::gives::COUNTER),
        (Gives::CounterPerCommandCast, table::gives::COUNTER_PER_CAST),
        (Gives::CantBeCountered, table::gives::CANT_BE_COUNTERED),
    ];
    for (k, (gives, code)) in all.into_iter().enumerate() {
        let row = compile(&with(|_, m| m.gives = gives.clone()), &st).expect("compiles");
        let r = &row.riders[0];
        assert_eq!((usize::from(r.row), r.gives, r.trigger), (k, code, None));
        assert!(row.triggers.is_empty());
    }
}

/// One mana of the commander's identity with a rider (CR 106.1, 903.4f): one ability for each colour, each limited
/// to that colour's bit and sharing the one rider row, and the one that adds no mana. One of any colour (CR 106.1b)
/// is five with no such limit.
#[test]
fn a_choice_of_colour_with_a_rider_is_an_ability_for_each_colour() {
    let of = |identity| {
        let choice = move |made: &mut Effect, _: &mut Mark| {
            *made = Effect::AddManaChoice {
                colours: vec![Mana::W, Mana::U, Mana::B, Mana::R, Mana::G],
                amount: 1,
                identity,
            }
        };
        compile(&with(choice), &Subtypes::default()).expect("compiles")
    };
    let bits = |r: &gx_compile::layout::Row| r.abilities.iter().map(|a| a.identity).collect::<Vec<_>>();
    let row = of(true);
    // The last adds nothing, for an identity with no colour (CR 106.5): no rider on it.
    assert_eq!(bits(&row), [1, 2, 4, 8, 16, gx_prog::spell::IDENTITY_NONE]);
    assert!(row.abilities.iter().take(5).all(|a| a.words[0] as u8 == table::class(0)));
    assert_eq!(row.riders.len(), 1);
    assert_eq!(bits(&of(false)), [0; 5]);
}
