//! Counted P/T characteristic-defining abilities compiled to the layer-7a
//! part (`Op::SetPtCount`, CR 604.3, 604.3a, 613.4a): the `arg` packs the card
//! types, the controller relation and the subtype of a battlefield count, or
//! `COUNT_HAND` for a hand size, and a count of any other shape refuses
//! `engine:cda count`. Hand-built IR only.

gx_alloc::install!();

use gx_compile::cda;
use gx_compile::filter::{Subtypes, type_bit};
use gx_compile::layout::types;
use gx_compile::statics::{Op, Scope};
use gx_ir::arith::Expr;
use gx_ir::cda::{Cda, CdaChange};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::value::Value;

/// A counted-size CDA over its own source (CR 604.3).
fn cda_of(set: ObjSet) -> Cda {
    Cda {
        change: CdaChange::SetBasePtCount(Value::Count(Box::new(set))),
        cda: true,
    }
}

fn self_scope() -> Scope {
    Scope {
        self_only: true,
        ..Scope::default()
    }
}

fn battlefield(filter: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    }
}

fn you_control(atom: Filter) -> Filter {
    Filter::AllOf(vec![
        Filter::Permanent,
        Filter::AllOf(vec![atom, Filter::Controller(Relation::You)]),
    ])
}

#[test]
fn a_card_type_count_packs_the_type_bit_and_the_relation() {
    let st = Subtypes::default();
    let x = cda_of(battlefield(you_control(Filter::Type(CardType::Artifact))));
    let row = cda::part(&x, &self_scope(), &st).expect("the counted size compiles");
    assert_eq!(
        row.op,
        Op::SetPtCount(u64::from(types::ARTIFACT) | cda::REL_YOU)
    );
    assert_eq!(row.scope, self_scope());
    // 02-signature order: the walk's bit for a card type is the layout's.
    assert_eq!(
        1u32 << type_bit(CardType::Artifact),
        u32::from(types::ARTIFACT)
    );
}

#[test]
fn a_subtype_count_packs_the_subtype_id() {
    let st = Subtypes::default();
    // The table numbers a subtype on first use, from 1.
    assert_eq!(st.id("Stub"), Ok(1));
    let x = cda_of(battlefield(you_control(Filter::Subtype("Stub".into()))));
    let row = cda::part(&x, &self_scope(), &st).expect("the counted size compiles");
    assert_eq!(row.op, Op::SetPtCount((1 << 32) | cda::REL_YOU));
}

#[test]
fn an_opponent_relation_is_its_own_code() {
    let st = Subtypes::default();
    let x = cda_of(battlefield(Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Controller(Relation::Opponent),
    ])));
    let row = cda::part(&x, &self_scope(), &st).expect("the counted size compiles");
    assert_eq!(row.op, Op::SetPtCount(2 << 16));
}

#[test]
fn a_hand_count_packs_the_hand_bit() {
    let st = Subtypes::default();
    let x = cda_of(ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Card,
    });
    let row = cda::part(&x, &self_scope(), &st).expect("the hand count compiles");
    assert_eq!(row.op, Op::SetPtCount(1 << 18));
}

#[test]
fn a_sum_of_two_counts_refuses() {
    // CR 107.1a: two counts add, and the walk has one zone per count.
    let st = Subtypes::default();
    let one = Value::Count(Box::new(battlefield(Filter::Permanent)));
    let x = Cda {
        change: CdaChange::SetBasePtCount(Value::Expr(Box::new(Expr::Add(one.clone(), one)))),
        cda: true,
    };
    assert_eq!(
        cda::part(&x, &self_scope(), &st),
        Err("engine:cda count".to_owned())
    );
}

#[test]
fn another_zone_or_a_constant_refuses() {
    let st = Subtypes::default();
    let library = ObjSet::Zone {
        zone: Zone::Library,
        players: None,
        filter: Filter::Card,
    };
    for x in [
        cda_of(library),
        Cda {
            change: CdaChange::SetBasePtCount(Value::Fixed(2)),
            cda: true,
        },
    ] {
        assert_eq!(
            cda::part(&x, &self_scope(), &st),
            Err("engine:cda count".to_owned())
        );
    }
}

#[test]
fn a_counted_size_needs_its_own_scope_and_non_cda_lowers_to_layer_7b() {
    let st = Subtypes::default();
    let set = battlefield(you_control(Filter::Type(CardType::Creature)));
    let mut x = cda_of(set.clone());
    // A granted non-CDA counted base size compiles to layer 7b (CR 604.3a, 613.4b).
    x.cda = false;
    assert!(matches!(
        cda::part(&x, &self_scope(), &st),
        Ok(r) if matches!(r.op, Op::SetBasePtCount(_, 3))
    ));
    // A resolved effect's counted size (CR 611.2) still refuses `effect_op`.
    assert_eq!(cda::effect_op(&x, &st), Err("engine:cda count".to_owned()));
    let mut x = cda_of(set);
    x.cda = true;
    let wide = Scope {
        self_only: false,
        ..Scope::default()
    };
    assert_eq!(
        cda::part(&x, &wide, &st),
        Err("engine:cda count".to_owned())
    );
}

#[test]
fn a_static_cda_also_refuses_its_part() {
    // Every other characteristic-defining part keeps its own refusal.
    let st = Subtypes::default();
    let x = Cda {
        change: CdaChange::SetBasePt(1, 1),
        cda: true,
    };
    assert_eq!(
        cda::part(&x, &self_scope(), &st),
        Err("engine:cda size".to_owned())
    );
}

#[test]
fn a_count_of_the_white_permanents_you_control_packs_a_colour_bit() {
    // CR 604.3a, 105.2: "power and toughness each equal to the number of
    // white permanents you control".
    let set = battlefield(you_control(Filter::Colour(gx_ir::filter::Colour::W)));
    let row = cda::part(&cda_of(set), &self_scope(), &Subtypes::default()).expect("compiles");
    assert_eq!(row.op, Op::SetPtCount(1 << 16));
    assert_eq!(row.ext, gx_prog::count::EXT_FLAGS | (1 << gx_prog::count::EXT_COLOURS_SHIFT));
}

#[test]
fn extended_cda_filtered_counts_pack_into_distinct_modes_and_hand_all() {
    use gx_ir::filter::Supertype;
    use gx_prog::count::{
        COUNT_ALL_TYPES, COUNT_CHOSEN_COLOUR, COUNT_DISTINCT_SHIFT, COUNT_EXILE,
        COUNT_EXILE_PLUS_YARD, COUNT_HAND, COUNT_HAND_ALL, COUNT_NAMED, COUNT_NOT_SUBTYPE,
        COUNT_NOT_SUPERTYPES, COUNT_SUBTYPES_ANY, COUNT_SUBTYPES_SUM, COUNT_YARD,
        EXT_DISTINCT_TYPES, REL_OPPONENT, REL_YOU,
    };
    let st = Subtypes::default();
    st.set_card_names([("Stand-In Rats", 42)]);

    // All hands: COUNT_HAND | COUNT_HAND_ALL.
    let hands = ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::All),
        filter: Filter::Card,
    };
    let row = cda::part(&cda_of(hands), &self_scope(), &st).expect("all hands");
    assert_eq!(row.op, Op::SetPtCount(COUNT_HAND | COUNT_HAND_ALL));
    assert_eq!(row.ext, 0);

    // Chosen colour: COUNT_CHOSEN_COLOUR.
    let chosen = battlefield(you_control(Filter::ChosenColour));
    let row = cda::part(&cda_of(chosen), &self_scope(), &st).expect("chosen colour");
    assert_eq!(
        row.op,
        Op::SetPtCount(REL_YOU | COUNT_CHOSEN_COLOUR << COUNT_DISTINCT_SHIFT)
    );
    assert_eq!(row.ext, EXT_DISTINCT_TYPES);

    // Exile and Exile + Graveyard.
    let ex_you = ObjSet::Zone {
        zone: Zone::Exile,
        players: None,
        filter: Filter::AllOf(vec![Filter::Owner(Relation::You), Filter::Card]),
    };
    let row = cda::part(&cda_of(ex_you), &self_scope(), &st).expect("exile");
    assert_eq!(
        row.op,
        Op::SetPtCount(REL_YOU | COUNT_EXILE << COUNT_DISTINCT_SHIFT)
    );
    assert_eq!(row.ext, EXT_DISTINCT_TYPES);

    let inst_sorc = Filter::AnyOf(vec![
        Filter::Type(CardType::Instant),
        Filter::Type(CardType::Sorcery),
    ]);
    let ex_is = Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Exile,
        players: None,
        filter: Filter::AllOf(vec![inst_sorc.clone(), Filter::Owner(Relation::You)]),
    }));
    let gy_is = Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(gx_ir::filter::PlayerRef::You)),
        filter: inst_sorc,
    }));
    let row = cda::part(
        &Cda {
            change: CdaChange::SetBasePtCount(Value::Expr(Box::new(Expr::Add(ex_is, gy_is)))),
            cda: true,
        },
        &self_scope(),
        &st,
    )
    .expect("exile + yard");
    let Op::SetPtCount(arg) = row.op else {
        panic!("expected SetPtCount");
    };
    assert_eq!((arg >> COUNT_DISTINCT_SHIFT) & 0x3F, COUNT_EXILE_PLUS_YARD);
    assert_ne!(arg & COUNT_YARD, 0);
    assert_eq!(row.ext, EXT_DISTINCT_TYPES);

    // Conjunction of card types ("artifact creatures you control").
    let art_cr = battlefield(Filter::AllOf(vec![
        Filter::Type(CardType::Artifact),
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ]));
    let row = cda::part(&cda_of(art_cr), &self_scope(), &st).expect("all types");
    let Op::SetPtCount(arg) = row.op else {
        panic!("expected SetPtCount");
    };
    assert_eq!((arg >> COUNT_DISTINCT_SHIFT) & 0x3F, COUNT_ALL_TYPES);
    assert_eq!(row.ext, EXT_DISTINCT_TYPES);

    // Nonbasic lands opponents control.
    let nonbasic = battlefield(Filter::AllOf(vec![
        Filter::Type(CardType::Land),
        Filter::Not(Box::new(Filter::Supertype(Supertype::Basic))),
        Filter::Controller(Relation::Opponent),
    ]));
    let row = cda::part(&cda_of(nonbasic), &self_scope(), &st).expect("nonbasic");
    let Op::SetPtCount(arg) = row.op else {
        panic!("expected SetPtCount");
    };
    assert_eq!((arg >> COUNT_DISTINCT_SHIFT) & 0x3F, COUNT_NOT_SUPERTYPES);
    assert_eq!(arg & REL_OPPONENT, REL_OPPONENT);
    assert_eq!(row.ext, EXT_DISTINCT_TYPES | (1 << (Supertype::Basic as u8)));

    // Non-Wall creatures you control.
    let non_wall = battlefield(Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Not(Box::new(Filter::Subtype("Wall".into()))),
        Filter::Controller(Relation::You),
    ]));
    let row = cda::part(&cda_of(non_wall), &self_scope(), &st).expect("not subtype");
    let Op::SetPtCount(arg) = row.op else {
        panic!("expected SetPtCount");
    };
    assert_eq!((arg >> COUNT_DISTINCT_SHIFT) & 0x3F, COUNT_NOT_SUBTYPE);
    assert_eq!((arg >> 32) as u16, st.id("Wall").expect("wall id"));

    // Named creatures on battlefield.
    let named = battlefield(Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Named("Stand-In Rats".into()),
    ]));
    let row = cda::part(&cda_of(named), &self_scope(), &st).expect("named");
    let Op::SetPtCount(arg) = row.op else {
        panic!("expected SetPtCount");
    };
    assert_eq!((arg >> COUNT_DISTINCT_SHIFT) & 0x3F, COUNT_NAMED);
    assert_eq!((arg >> 32) as u16, 42);

    // Subtypes disjunction (3 subtypes) and subtype sum (2 subtypes).
    let any_subs = battlefield(Filter::AllOf(vec![
        Filter::AnyOf(vec![
            Filter::Subtype("Crab".into()),
            Filter::Subtype("Horror".into()),
            Filter::Subtype("Ooze".into()),
        ]),
        Filter::Controller(Relation::You),
    ]));
    let row = cda::part(&cda_of(any_subs), &self_scope(), &st).expect("subtypes any");
    let Op::SetPtCount(arg) = row.op else {
        panic!("expected SetPtCount");
    };
    assert_eq!((arg >> COUNT_DISTINCT_SHIFT) & 0x3F, COUNT_SUBTYPES_ANY);
    assert_eq!(arg as u16, st.id("Crab").unwrap());
    assert_eq!((arg >> 32) as u16, st.id("Horror").unwrap());
    assert_eq!((arg >> 48) as u16, st.id("Ooze").unwrap());

    let forests = Value::Count(Box::new(battlefield(you_control(Filter::Subtype(
        "Forest".into(),
    )))));
    let treefolk = Value::Count(Box::new(battlefield(you_control(Filter::Subtype(
        "Treefolk".into(),
    )))));
    let row = cda::part(
        &Cda {
            change: CdaChange::SetBasePtCount(Value::Expr(Box::new(Expr::Add(forests, treefolk)))),
            cda: true,
        },
        &self_scope(),
        &st,
    )
    .expect("subtypes sum");
    let Op::SetPtCount(arg) = row.op else {
        panic!("expected SetPtCount");
    };
    assert_eq!((arg >> COUNT_DISTINCT_SHIFT) & 0x3F, COUNT_SUBTYPES_SUM);
    assert_eq!(arg as u16, st.id("Forest").unwrap());
    assert_eq!((arg >> 32) as u16, st.id("Treefolk").unwrap());
}
