//! An effect staged with a permanent's entry (CR 611.2e): a `CeAdd` whose scope
//! is the object the batch's own move makes (the slot's next incarnation) is
//! applied with it and taken back with it when the mark is rolled back (03
//! "Undo marks"). Every run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::act;
use gx_state::event::emit::{RECORD_WORDS, open_mark_logged, record_to_words};
use gx_state::event::{Event, EventKind as K, rollback};
use gx_state::journal::{FullLog, FullLogError, FullMark, Undo};
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const CARD: u16 = 1;

struct Faces;

impl Program for Faces {
    fn face(&self, _: u16, _: u8) -> Face {
        Face {
            types: CREATURE,
            ..Default::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
}

struct Quiet;

impl FullLog for Quiet {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

fn live_records(g: &St) -> usize {
    (0..g.ce.len())
        .filter(|&k| g.ce_free[k / 32] & (1 << (k % 32)) == 0)
        .count()
}

/// The move onto the battlefield and the record scoped to what it makes are one
/// batch: the record is live and scoped to the permanent after it, and a
/// rolled back mark leaves the card in the graveyard with no record.
#[test]
fn an_entry_batch_with_its_effect_is_rolled_back_whole() {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 2;
    let (mut d, mut x) = (Box::new(Dv::ZERO), Box::new(gx_state::scratch::n4::Scratch::ZERO));
    let to = pack_dest(zone::graveyard(0), Pos::Bottom);
    let made = Event::zone_move(0, 0, to, Cause::Create).with_b(u32::from(CARD));
    let card: ObjRef = gx_state::event::emit::<gx_state::journal::NoJournal, dyn FullLog, St>(
        &mut g, &mut d, &mut Quiet, &made, &[],
    )
    .unwrap();
    assert_eq!(live_records(&g), 0);

    let next = ObjRef {
        slot: card.slot,
        incarnation: zone::next_incarnation(card.incarnation),
    };
    let rec = CeRecord {
        scope: next.to_u32(),
        ..CeRecord::ZERO
    };
    let mut words = [0u16; RECORD_WORDS];
    assert!(record_to_words(&rec, &mut words));
    let rows = [
        Event::zone_move(
            0,
            card.to_u32(),
            pack_dest(zone::battlefield(4), Pos::Top),
            Cause::Effect,
        )
        .with_seat(0),
        Event::new(K::CeAdd, 0).with_a(0).with_c(0),
    ];

    let h = open_mark_logged::<Undo, dyn FullLog, St>(&mut g, &mut Quiet).expect("mark");
    let mut pcx = PullCx::new(&Faces, &mut *x);
    let armed = gx_alloc::check::arm();
    act::act::<Undo, dyn FullLog, St>(&mut g, &mut d, &mut Quiet, &mut pcx, &rows, &[], &words)
        .expect("act");
    assert_eq!(armed.disarm(), 0, "act allocated");
    assert_eq!(g.slots[usize::from(card.slot)].zone, zone::battlefield(4));
    assert_eq!(live_records(&g), 1, "the effect is made with the entry");
    assert_eq!(g.ce[0].scope, next.to_u32(), "scoped to the permanent");

    let mut keeps = [Event::ZERO; 16];
    rollback::<Undo, dyn FullLog, St>(&mut g, &mut d, &mut Quiet, h, &mut keeps, &[]).expect("rollback");
    assert_eq!(g.slots[usize::from(card.slot)].zone, zone::graveyard(0));
    assert_eq!(live_records(&g), 0, "the rolled back entry left no effect");
}
