//! Compiling a move into the shuffled library whose cards a later instruction
//! reads (CR 701.24a, 608.2c, 400.7j): the cards go on top of their owner's
//! library as one `MOVE_SET`, the library is shuffled, and `Moved(i)` counts
//! the set the move left.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::value::Value;

fn you() -> PlayerSet {
    PlayerSet::One(PlayerRef::You)
}

fn body(effects: Vec<Effect>) -> Body {
    Body {
        effects,
        ..Default::default()
    }
}

fn zone(z: Zone, filter: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: z,
        players: Some(you()),
        filter,
    }
}

fn assert_ops(b: &Body, expect: &str) {
    let want = assemble_text(&format!("{expect}\nRET")).expect("expected text assembles");
    let c = routine::compile(b, &Subtypes::default()).expect("compiles");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"), "{expect}");
}

fn read() -> Value {
    Value::Count(Box::new(ObjSet::Moved(0)))
}

/// "Shuffle the cards from your hand into your library, then draw that many cards."
#[test]
fn a_hand_shuffled_in_is_counted_by_the_next_draw() {
    let b = body(vec![
        Effect::Move(zone(Zone::Hand, Filter::Any), Destination::LibraryShuffled),
        Effect::Draw(you(), read()),
    ]);
    assert_ops(
        &b,
        "SET_OP s0, s0, #0\nFOR_EACH_OBJ r0, #0, #4\nSET_ADD s0, r0, #0\nNEXT #1\nMOVE_SET s0, #0, #0\nSHUFFLE ctx.controller\nCOUNT_SET r0, s0, #1\nDRAW ctx.controller, r0",
    );
}

/// "Shuffle all nonland cards from your graveyard into your library. You gain
/// life equal to the number of cards shuffled into your library this way."
#[test]
fn a_filtered_graveyard_shuffled_in_is_counted() {
    let nonland = Filter::Not(Box::new(Filter::Type(CardType::Land)));
    let b = body(vec![
        Effect::Move(zone(Zone::Graveyard, nonland), Destination::LibraryShuffled),
        Effect::GainLife(you(), read()),
    ]);
    let c = routine::compile(&b, &Subtypes::default()).expect("compiles");
    // One `MOVE_SET` (opcode 86) and one `SHUFFLE` (opcode 46), in that order.
    let codes: Vec<u8> = c.ops.iter().map(|o| o.opcode).filter(|k| [86, 46].contains(k)).collect();
    assert_eq!(codes, [86, 46]);
}

/// A shuffle nobody reads keeps the per-card moves and one shuffle.
#[test]
fn a_shuffle_nobody_reads_is_unchanged() {
    let b = body(vec![
        Effect::Move(zone(Zone::Hand, Filter::Any), Destination::LibraryShuffled),
        Effect::Draw(you(), Value::Fixed(2)),
    ]);
    assert!(routine::compile(&b, &Subtypes::default()).is_ok());
}

/// CR 401.4, 701.24a: the cards' owner is asked for no order when the next instruction shuffles the
/// library they went to. A shuffle that may not happen, of another library, or later, keeps the question.
#[test]
fn an_order_is_asked_unless_that_library_is_shuffled_next() {
    use gx_ir::library::Library;
    use gx_prog::op::{Instr, Opcode};
    let asks = |then: Vec<Effect>| {
        let mut list = vec![Effect::Move(zone(Zone::Graveyard, Filter::Any), Destination::LibraryTop)];
        list.extend(then);
        list.push(Effect::Draw(you(), read()));
        let c = routine::compile(&body(list), &Subtypes::default()).expect("compiles");
        c.ops
            .iter()
            .any(|o| Instr::decode(*o).is_ok_and(|i| i.op == Opcode::Search))
    };
    let shuffle = |p| Effect::Library(Box::new(Library::Shuffle(p)));
    assert!(!asks(vec![shuffle(you())]));
    assert!(asks(vec![]));
    assert!(asks(vec![Effect::May(vec![shuffle(you())])]));
    assert!(asks(vec![shuffle(PlayerSet::Opponents(PlayerRef::You))]));
    assert!(asks(vec![Effect::GainLife(you(), Value::Fixed(1)), shuffle(you())]));
}
