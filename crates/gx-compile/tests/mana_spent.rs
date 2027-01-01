//! Compilation of `Expr::ManaSpent`, `Expr::ManaSpentColours` and
//! `Expr::ManaSpentMaxColour` (CR 601.2h, 207.2c, 105.4) in spell routines,
//! triggered routines, trigger intervening-"if" rows, and entering counters.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::{compile, compile_trigger, trigger_cond};
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::enter::Entry;
use gx_ir::filter::{CardType, ObjRef, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::enter::counted;
use gx_prog::filter::{mana_spent as q, prop};
use gx_prog::op::Opcode;
use gx_prog::spell::cond;

fn gain(v: Value) -> Effect {
    Effect::GainLife(PlayerSet::One(PlayerRef::You), v)
}

#[test]
fn spell_and_trigger_mana_spent_compile_to_get() {
    for (expr, want_arg) in [
        (Expr::ManaSpent(ObjRef::Source, q::ANY), q::ANY),
        (Expr::ManaSpent(ObjRef::Source, 1 << 3), 1 << 3),
        (Expr::ManaSpentColours(ObjRef::Source), q::COLOURS),
        (Expr::ManaSpentMaxColour(ObjRef::Source), q::MAX_COLOUR),
    ] {
        let body = Body {
            effects: vec![gain(Value::Expr(Box::new(expr)))],
            ..Default::default()
        };
        let got = compile(&body, &Subtypes::default()).expect("compiles");
        let want_c = u16::from(prop::MANA_SPENT) | (u16::from(want_arg) << 8);
        assert!(
            got.ops
                .iter()
                .any(|op| op.opcode == Opcode::Get as u8 && op.c == want_c),
            "expected GET #{want_c:#x} in {:?}",
            got.ops
        );
    }

    // EventSubject in a trigger body compiles via the event-group loop.
    let body = Body {
        effects: vec![gain(Value::Expr(Box::new(Expr::ManaSpent(
            ObjRef::EventSubject,
            q::ANY,
        ))))],
        ..Default::default()
    };
    let got = compile_trigger(&body, &Subtypes::default(), Zone::Stack).expect("trigger compiles");
    let want_c = u16::from(prop::MANA_SPENT) | (u16::from(q::ANY) << 8);
    assert!(
        got.ops
            .iter()
            .any(|op| op.opcode == Opcode::Get as u8 && op.c == want_c),
        "expected GET #{want_c:#x} in {:?}",
        got.ops
    );
}

#[test]
fn intervening_if_and_enter_mana_spent_compile() {
    let body = Body {
        effects: vec![Effect::Intervening(Cond::Compare(
            Value::Expr(Box::new(Expr::ManaSpent(ObjRef::EventSubject, q::ANY))),
            Cmp::Ge,
            Value::Fixed(4),
        ))],
        ..Default::default()
    };
    let c = trigger_cond(&body, &Subtypes::default()).expect("intervening cond compiles");
    assert_eq!(c.kind, cond::MANA_SPENT);
    assert_eq!(c.tally_id(), Some(u16::from(q::ANY) | q::EVENT_SUBJECT));
    assert_eq!(c.value, 4);

    // Sunburst-like entering counter count + adamant conditional counter.
    let card = Card {
        types: vec![CardType::Creature],
        cost: Some(ManaCost {
            pips: [0, 0, 0, 1, 0, 0],
            generic: 2,
            ..ManaCost::default()
        }),
        pt: Some((2, 2)),
        abilities: vec![Ability::Enter(Box::new(Entry {
            counters: vec![
                (
                    Counter::PlusOne,
                    Value::Expr(Box::new(Expr::ManaSpentColours(ObjRef::Source))),
                ),
                (
                    Counter::Charge,
                    Value::When(
                        Box::new(Cond::Compare(
                            Value::Expr(Box::new(Expr::ManaSpent(ObjRef::Source, 1 << 3))),
                            Cmp::Ge,
                            Value::Fixed(3),
                        )),
                        Box::new(Value::Fixed(1)),
                    ),
                ),
            ],
            ..Entry::default()
        }))],
        ..Default::default()
    };
    let row = layout::compile(&card, &Subtypes::default()).expect("card compiles");
    assert!(row.reads_mana_spent());
    let entry = row.enter.entry();
    assert_eq!(entry.counted().map(|c| c.cmp), Some(counted::MANA_SPENT));
    assert_eq!(
        entry.counted().map(|c| c.value),
        Some(i16::from(q::COLOURS))
    );
    assert_eq!(entry.pair1_if.kind, cond::MANA_SPENT);
    assert_eq!(entry.pair1_if.tally_id(), Some(1 << 3));
    assert_eq!(entry.pair1_if.value, 3);
}

#[test]
fn real_mana_spent_faces_compile() {
    let Some(dir) = gx_front::ogram::default_dir() else {
        println!("mana_spent: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let rel = gx_front::ogram::Release::open(&dir).expect("pinned release opens");
    let ix = gx_front::lower::index::Index::open(&rel).expect("lowered index opens");
    let st = Subtypes::default();

    // Adamant blue creature: conditional entry counter (Count Blue >= 3).
    let adamant = ix
        .lower_one("1965ca0e-1357-4437-82d3-1a78353ab5f1")
        .expect("lower_one succeeds")
        .expect("adamant creature lowers");
    let row = layout::compile(&adamant.card, &st).expect("adamant creature compiles");
    assert!(row.reads_mana_spent());
    let entry = row.enter.entry();
    assert_eq!(entry.pair1_if.kind, cond::MANA_SPENT);
    assert_eq!(entry.pair1_if.tally_id(), Some(1 << 1));
    assert_eq!(entry.pair1_if.value, 3);

    // Converge creature: counted entry counters (DistinctColors).
    let converge = ix
        .lower_one("83865eee-709a-4a34-94f1-9b818f31323f")
        .expect("lower_one succeeds")
        .expect("converge creature lowers");
    let row = layout::compile(&converge.card, &st).expect("converge creature compiles");
    assert!(row.reads_mana_spent());
    let entry = row.enter.entry();
    assert_eq!(entry.counted().map(|c| c.cmp), Some(counted::MANA_SPENT));
    assert_eq!(
        entry.counted().map(|c| c.value),
        Some(i16::from(q::COLOURS))
    );

    // Colourless adamant creature: conditional entry counter (MaximumPerColor >= 3).
    let max_c = ix
        .lower_one("d4c13349-2faa-46ec-bd8e-80a4e59ef407")
        .expect("lower_one succeeds")
        .expect("max-colour creature lowers");
    let row = layout::compile(&max_c.card, &st).expect("max-colour creature compiles");
    assert!(row.reads_mana_spent());
    let entry = row.enter.entry();
    assert_eq!(entry.pair1_if.kind, cond::MANA_SPENT);
    assert_eq!(entry.pair1_if.tally_id(), Some(u16::from(q::MAX_COLOUR)));
    assert_eq!(entry.pair1_if.value, 3);

    // Colourless adamant creature with ETB intervening-if draw (MaximumPerColor >= 3).
    let etb = ix
        .lower_one("67dae813-907e-456d-9e91-2d7c85f1d574")
        .expect("lower_one succeeds")
        .expect("etb adamant creature lowers");
    let row = layout::compile(&etb.card, &st).expect("etb adamant creature compiles");
    assert!(row.reads_mana_spent());

    // Converge sorcery: spell routine reads GET #MANA_SPENT (DistinctColors).
    let spell = ix
        .lower_one("1f514b02-7827-4087-a6b7-bd6a3f520a64")
        .expect("lower_one succeeds")
        .expect("converge sorcery lowers");
    let row = layout::compile(&spell.card, &st).expect("converge sorcery compiles");
    assert!(row.reads_mana_spent());
}

#[test]
fn enter_counter_per_kick_compiles_to_the_kicks_mode() {
    // CR 702.33d, 614.1c: "enters with a counter for each time it was kicked".
    let card = Card {
        types: vec![CardType::Creature],
        pt: Some((1, 1)),
        abilities: vec![Ability::Enter(Box::new(Entry {
            counters: vec![(Counter::PlusOne, Value::Kicks)],
            ..Entry::default()
        }))],
        ..Default::default()
    };
    let row = layout::compile(&card, &Subtypes::default()).expect("card compiles");
    assert_eq!(row.enter.entry().counted().map(|c| c.cmp), Some(counted::KICKS));
}

/// CR 106.3: each distinct question of where mana came from has a code of its own in the program, a ninth
/// refuses, and one that reads more than what the source is refuses too.
#[test]
fn each_question_about_the_source_of_mana_has_its_own_code() {
    use gx_ir::filter::{Filter, Relation};
    let st = Subtypes::default();
    let of = |n: usize| Filter::Subtype(format!("Kind {n}"));
    let first = st.mana_source(&of(0));
    assert_eq!((first, st.mana_source(&of(1))), (Ok(q::FROM), Ok(q::FROM + 1)));
    assert_eq!(st.mana_source(&of(0)), Ok(q::FROM));
    assert!((2..8).all(|n| st.mana_source(&of(n)).is_ok()));
    assert_eq!(st.mana_source(&of(8)).err().as_deref(), Some("compile:mana sources"));
    assert_eq!(st.mana_sources().len(), 8);
    let yours = Filter::Controller(Relation::You);
    assert_eq!(st.mana_source(&yours).err().as_deref(), Some("engine:mana source"));
}

/// CR 106.3: only an ability that asks of its own source asks of a name, and its question says so.
#[test]
fn the_question_of_a_name_is_asked_by_that_permanent_alone() {
    use gx_ir::filter::Filter;
    let st = Subtypes::default();
    st.set_card_names([("Card A", 1), ("Card B", 2)]);
    let named = |n: &str| Filter::Named(n.into());
    let own = |n: &str| Filter::AllOf(vec![named(n), Filter::SameObject(ObjRef::Source)]);
    assert_eq!(st.mana_source_of(&own("Card A")), Ok((q::FROM, true)));
    assert_eq!(st.mana_source_of(&own("Card B")), Ok((q::FROM + 1, true)));
    assert_eq!(gx_prog::mana_rider::of_itself(&st.mana_sources()), 0b11);
    for f in [named("Card A"), own("Card A")] {
        assert_eq!(st.mana_source(&f).err().as_deref(), Some("engine:mana source"));
    }
    let kind = Filter::Subtype("Kind".into());
    assert_eq!(st.mana_source_of(&kind), Ok((q::FROM + 2, false)));
    assert_eq!(gx_prog::mana_rider::of_itself(&st.mana_sources()), 0b11);
}

/// The classes of restricted mana by card type say the same as a row of the program's table (CR 106.6).
#[test]
fn a_class_by_card_type_is_a_row_of_the_table_too() {
    let st = Subtypes::default();
    // Creature spells alone; creature spells and abilities of any source.
    let (one, two) = (st.mana_class_row(2 << 3), st.mana_class_row(2 << 3 | 1));
    let (one, two) = (one.expect("a row"), two.expect("a row"));
    assert!(one.spells.is_some() && one.abilities.is_none() && one.costs == 0);
    assert_eq!((two.spells, two.any_zone), (one.spells, true));
    assert!(two.abilities.is_some());
}

/// CR 602.2b: the mana kept is the mana spent to cast the permanent, so its activated ability can't ask it
/// ("if three colours of mana were spent to activate this ability").
#[test]
fn an_activated_ability_that_asks_the_mana_spent_on_its_source_refuses() {
    use gx_ir::cost::{Cost, CostPart};
    let body = Body {
        effects: vec![gain(Value::Expr(Box::new(Expr::ManaSpentColours(
            ObjRef::Source,
        ))))],
        ..Default::default()
    };
    let ability = Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Mana(ManaCost {
                generic: 3,
                ..Default::default()
            })],
        },
        limits: Default::default(),
        body,
    };
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![ability],
        ..Default::default()
    };
    assert_eq!(
        layout::compile(&card, &Subtypes::default()).err(),
        Some("engine:mana spent to activate".to_owned())
    );
}
