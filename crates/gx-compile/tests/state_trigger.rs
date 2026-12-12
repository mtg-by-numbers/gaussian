//! A state trigger (`TriggerEvent::State`, CR 603.8) compiles to an `On::State`
//! row whose condition is the source's own count of counters; any other state
//! filter refuses by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::value::{Cmp, Value};
use gx_prog::spell::{On, cond};

fn counters(n: i32) -> Filter {
    Filter::Counters {
        kind: gx_front::lower::lanes::m1_l25::counter_id(Counter::Page),
        cmp: Cmp::Ge,
        value: Value::Fixed(n),
    }
}

fn state_card(f: Filter) -> Card {
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::State(f),
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::GainLife(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(4),
                )],
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

fn own(f: Filter) -> Filter {
    Filter::AllOf(vec![f, Filter::SameObject(ObjRef::Source)])
}

/// CR 603.8: the row hears no event and tests the source's counters.
#[test]
fn the_row_is_a_state_row_over_the_sources_counters() {
    let row = compile(&state_card(own(counters(4))), &Subtypes::default()).expect("compiles");
    let t = &row.triggers[0];
    assert_eq!(t.on, On::State);
    assert_eq!(t.cond.kind, cond::SOURCE);
}

/// Any other state filter is no count of the source's counters: refused by name.
#[test]
fn another_state_filter_refuses() {
    let err = compile(&state_card(own(Filter::Any)), &Subtypes::default()).err();
    assert_eq!(err.as_deref(), Some("engine:state trigger filter"));
    let err = compile(&state_card(counters(4)), &Subtypes::default()).err();
    assert_eq!(err.as_deref(), Some("engine:state trigger filter"));
}

// ---- a count of permanents (`TriggerEvent::StateCount`, CR 603.8) ----

fn zone(f: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![Filter::Permanent, f]),
    }
}

fn mine(f: Filter) -> Filter {
    Filter::AllOf(vec![f, Filter::Controller(Relation::You)])
}

fn count_card(set: ObjSet, op: Cmp, n: i32) -> Card {
    let mut c = state_card(Filter::Any);
    let Ability::Triggered { event, .. } = &mut c.abilities[0] else {
        unreachable!()
    };
    *event = TriggerEvent::StateCount(Box::new(set), op, n);
    c
}

fn row(set: ObjSet, op: Cmp, n: i32) -> Result<gx_prog::spell::Cond, String> {
    let c = count_card(set, op, n);
    compile(&c, &Subtypes::default())
        .map(|r| r.triggers[0].cond)
        .map_err(|e| e.to_string())
}

/// CR 603.8: "when you control no Islands" is a state row whose condition is
/// the count of the controller's Islands, the one an intervening "if" makes.
#[test]
fn a_count_of_zero_is_a_state_row_over_a_count() {
    let set = zone(mine(Filter::Subtype("Island".into())));
    let c = compile(&count_card(set, Cmp::Eq, 0), &Subtypes::default()).expect("compiles");
    assert_eq!(c.triggers[0].on, On::State);
    assert_eq!(c.triggers[0].cond.kind, cond::COUNT);
    assert_eq!(c.triggers[0].cond.value, 0);
}

/// The comparison is the row's: "is 0" and "is more than 0" differ.
#[test]
fn the_comparison_is_the_rows() {
    let set = || zone(mine(Filter::Subtype("Island".into())));
    let (eq, gt) = (row(set(), Cmp::Eq, 0).unwrap(), row(set(), Cmp::Gt, 0).unwrap());
    assert_eq!(gt.kind, cond::COUNT);
    assert_ne!(eq.cmp, gt.cmp);
}

/// CR 109.2: "no other creatures" counts every creature but the source.
#[test]
fn another_leaves_the_source_out_of_the_count() {
    let all = zone(mine(Filter::Type(CardType::Creature)));
    let other = zone(Filter::AllOf(vec![
        mine(Filter::Type(CardType::Creature)),
        Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
    ]));
    let (a, o) = (row(all, Cmp::Eq, 0).unwrap(), row(other, Cmp::Eq, 0).unwrap());
    assert_eq!((a.kind, o.kind), (cond::COUNT, cond::COUNT));
    assert_ne!(a.filter, o.filter);
}

/// One opponent having that many is not all of them having it together: only
/// "more than 0" (where the two agree) compiles for an opponent's set.
#[test]
fn an_opponents_count_is_only_more_than_none() {
    let set = || zone(Filter::Controller(Relation::Opponent));
    assert_eq!(row(set(), Cmp::Gt, 0).unwrap().kind, cond::COUNT);
    assert_eq!(
        row(set(), Cmp::Eq, 0).err().as_deref(),
        Some("engine:state trigger opponent count")
    );
    // A graveyard names the opponents beside its filter.
    let yards = |players| ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(players),
        filter: Filter::Card,
    };
    let theirs = || yards(PlayerSet::Opponents(PlayerRef::You));
    assert_eq!(
        row(theirs(), Cmp::Ge, 7).err().as_deref(),
        Some("engine:state trigger opponent count")
    );
    let yours = yards(PlayerSet::One(PlayerRef::You));
    assert_eq!(row(yours, Cmp::Ge, 7).unwrap().kind, cond::COUNT);
}

/// A chosen colour is a choice the state row cannot read: refused by name.
#[test]
fn a_chosen_colour_refuses() {
    let set = zone(mine(Filter::ChosenColour));
    assert_eq!(
        row(set, Cmp::Eq, 0).err().as_deref(),
        Some("engine:state trigger chosen colour")
    );
}
