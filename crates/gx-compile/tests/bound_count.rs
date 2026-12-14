//! A count of what each player controls inside a "for each player" loop is
//! read at each pass, for that pass's seat (CR 608.2c, 101.4, 109.5).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::Value;

fn creatures_of(rel: Relation) -> Value {
    Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::Controller(rel)]),
    }))
}

fn looped(rel: Relation) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::ForEachPlayer(Box::new(ForEach {
            binding: 0,
            seats: Seats::All,
            body: vec![Effect::LoseLife(
                PlayerSet::One(PlayerRef::Bound(0)),
                creatures_of(rel),
            )],
        }))],
        ..Default::default()
    }
}

/// Each seat's pass counts the creatures that seat controls: the object loop
/// skips what the loop's seat register does not control, then loses that many.
#[test]
fn each_seat_counts_what_it_controls() {
    let c = compile(&looped(Relation::Bound(0)), &Subtypes::default()).expect("compiles");
    // Op 0 walks the seats into r0; op 3 reads each object's controller (prop 4),
    // op 4 compares it to r0, and op 5 skips an object the seat does not control.
    let o = &c.ops;
    assert_eq!((o[0].opcode, o[0].a), (8, 0));
    assert_eq!((o[3].opcode, o[3].b, o[3].c), (32, 2, 4));
    assert_eq!((o[4].opcode, o[4].b, o[4].c), (26, 3, 0));
    assert_eq!(o[5].opcode, 3);
    assert_eq!(o[9].opcode, 116);
}

/// The same count read for the ability's controller is not a per-seat count.
#[test]
fn the_controllers_count_is_a_different_program() {
    let seat = compile(&looped(Relation::Bound(0)), &Subtypes::default()).expect("compiles");
    let you = compile(&looped(Relation::You), &Subtypes::default()).expect("compiles");
    assert_ne!(format!("{:?}", seat.ops), format!("{:?}", you.ops));
}

/// A bound seat outside a loop (or another loop's binding) is refused by name.
#[test]
fn a_seat_outside_its_loop_is_refused() {
    let outside = Body {
        targets: Vec::new(),
        effects: vec![Effect::LoseLife(
            PlayerSet::One(PlayerRef::You),
            creatures_of(Relation::Bound(0)),
        )],
        ..Default::default()
    };
    let err = compile(&outside, &Subtypes::default()).expect_err("refused");
    assert!(err.contains("engine:bound player"), "{err}");
    let other = looped(Relation::Bound(1));
    let err = compile(&other, &Subtypes::default()).expect_err("refused");
    assert!(err.contains("engine:bound player"), "{err}");
}
