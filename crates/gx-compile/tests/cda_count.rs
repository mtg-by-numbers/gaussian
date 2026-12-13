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
    // A graveyard count is a size (`counted_statics`); exile is no zone the
    // walk counts.
    let exile = ObjSet::Zone {
        zone: Zone::Exile,
        players: None,
        filter: Filter::Card,
    };
    for x in [
        cda_of(exile),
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
fn a_counted_size_needs_the_cda_flag_and_its_own_scope() {
    let st = Subtypes::default();
    let set = battlefield(you_control(Filter::Type(CardType::Creature)));
    let mut x = cda_of(set.clone());
    // A resolved effect's counted size (CR 611.2) is not a CDA and has no part.
    x.cda = false;
    assert_eq!(
        cda::part(&x, &self_scope(), &st),
        Err("engine:cda count".to_owned())
    );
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
fn a_count_of_a_chosen_colour_or_every_hand_keeps_its_named_refusal() {
    let st = Subtypes::default();
    let chosen = battlefield(you_control(Filter::ChosenColour));
    assert_eq!(
        cda::part(&cda_of(chosen), &self_scope(), &st),
        Err("engine:cda count chosen colour".to_owned())
    );
    let hands = ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::All),
        filter: Filter::Card,
    };
    assert_eq!(
        cda::part(&cda_of(hands), &self_scope(), &st),
        Err("engine:cda count all hands".to_owned())
    );
}
