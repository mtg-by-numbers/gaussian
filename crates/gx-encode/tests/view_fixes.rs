//! The seat view and `rows/1` on hand-built stores (no card data): a reused
//! buffer encodes as a fresh one (REVIEW-fable-tools E1), another seat's
//! decision is refused (E2), and a `CHOOSE` operand that names an object
//! leaves the view as a list position, read by the posing frame's
//! convention (E3: the legend choice, CR 704.5j; E4: an activation's cost
//! choice, CR 602.2b, 601.2h).

gx_alloc::install!();

use gx_core::control::{Decision, DecisionKind, FrameKind, Topic, frame_size};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{class, code};
use gx_encode::kit;
use gx_encode::rows::Rows1;
use gx_encode::view::{Board, Named, Operand, Pending, SeatView};
use gx_encode::{EncodeError, Out, SeatEncoder};
use gx_state::event::emit::frame;
use gx_state::event::{EmitStore, Event, emit};
use gx_state::journal::NoJournal;
use gx_state::store::d09_sba::SbaFrame;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::sba_cand::obj;

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = n4::N;

struct World {
    g: Box<St>,
    d: Box<Dv>,
}

impl World {
    fn new() -> Self {
        World {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
        }
    }

    /// Creates card `card` owned by `owner` in slot `slot`, at the bottom
    /// of zone `z`.
    fn put(&mut self, slot: u32, z: u8, owner: u8, card: u32) {
        let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(card | u32::from(owner) << 24);
        assert!(emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).is_ok());
    }

    /// Writes a frame of `kind` at stage `pc` on top of the frame stack, as
    /// the engine leaves it when it poses a decision; `choice` is an `Sba`
    /// frame's open check. Returns its offset (`Decision::frame`).
    fn pose(&mut self, kind: FrameKind, pc: u16, choice: Option<usize>) -> u16 {
        let r = self.g.regions();
        let size = frame_size(kind, r.slots.len(), 0);
        let at = usize::from(r.control.used);
        let f = r.frames.get_mut(at..at + size).expect("room for a frame");
        f.fill(0);
        f[frame::KIND] = kind as u8;
        f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
        f[frame::PC..frame::PC + 2].copy_from_slice(&pc.to_le_bytes());
        f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
        if let Some(c) = choice {
            f[core::mem::offset_of!(SbaFrame, choice)] = c as u8;
        }
        r.control.used = (at + size) as u16;
        at as u16
    }

    fn view(&mut self, seat: u8) -> SeatView<'_> {
        SeatView::new(Board::new(&mut *self.g, None), seat)
    }
}

fn decision(kind: DecisionKind, topic: Topic, answerer: u8, frame: u16, count: usize) -> Decision {
    Decision {
        seat: answerer,
        answerer,
        kind,
        topic,
        frame,
        count: count as u16,
        tag: 0,
    }
}

/// `n` battlefield objects in slots 0.., owned in turn by each seat.
fn board(n: u32) -> World {
    let mut w = World::new();
    for i in 0..n {
        w.put(i, zone::battlefield(N), (i % N as u32) as u8, 100 + i);
    }
    w
}

fn encode(e: &Rows1, v: &SeatView<'_>, cells: &mut [i32], rows: &mut [u16]) {
    let armed = gx_alloc::check::arm();
    let r = e.encode(v, &mut Out { cells, rows });
    assert_eq!(armed.disarm(), 0, "no allocation inside an encode");
    r.expect("encodes");
}

/// E1: one position encodes to the same bytes whatever the buffer held
/// before: a larger position encoded first leaves no row behind (22 "The
/// contract": cells past a block's count are 0).
#[test]
fn a_reused_buffer_encodes_as_a_fresh_one() {
    let e = Rows1;
    let s = *e.schema();
    let mut big = board(9);
    let mut small = board(3);
    let mut cells = vec![0i32; s.cells()];
    let mut rows = vec![0u16; s.blocks.len()];
    encode(&e, &big.view(0), &mut cells, &mut rows);
    encode(&e, &small.view(0), &mut cells, &mut rows);
    let mut fresh = vec![0i32; s.cells()];
    let mut fresh_rows = vec![0u16; s.blocks.len()];
    encode(&e, &small.view(0), &mut fresh, &mut fresh_rows);
    assert_eq!(rows, fresh_rows);
    let at = s.offset(2);
    let w = s.blocks[2].width();
    assert_eq!(
        cells[at + 3 * w..at + 9 * w],
        fresh[at + 3 * w..at + 9 * w],
        "rows 3 to 8 of the larger encode stayed in the buffer"
    );
    assert!(cells == fresh, "the reused buffer differs from a fresh one");
}

/// E2: a seat's encoding never holds another seat's legal list: seat 1
/// has priority with three castable cards in its hand; seat 0's view
/// refuses the decision and writes no option row.
#[test]
fn another_seats_decision_is_refused() {
    let e = Rows1;
    let mut w = board(4);
    for i in 0..3 {
        w.put(20 + i, zone::hand(1), 1, 200 + i);
    }
    let codes = [
        code(class::PASS, 0),
        code(class::CAST, 20),
        code(class::CAST, 21),
        code(class::CAST, 22),
    ];
    let d = decision(DecisionKind::Priority, Topic::Plain, 1, 0, codes.len());
    let p = Pending::of(&d, &codes);
    let n = e.schema().option_cells(codes.len());
    for seat in [0u8, 2, 3] {
        let mut opts = vec![7i32; n];
        let r = e.encode_options(&w.view(seat), &p, &mut opts);
        assert_eq!(
            r,
            Err(EncodeError::NotAnswerer { answerer: 1, seat }),
            "seat {seat} encoded seat 1's legal list"
        );
        assert!(opts.iter().all(|&c| c == 7), "a refused encode wrote a row");
    }
    let mut opts = vec![0i32; n];
    assert_eq!(e.encode_options(&w.view(1), &p, &mut opts), Ok(4));
}

/// The list position of the object in `slot` for `seat`'s view.
fn position_of(w: &mut World, seat: u8, slot: u16) -> u16 {
    let slots: Vec<u16> = w.view(seat).objects().map(|o| o.card).collect();
    slots.iter().position(|&c| c == 100 + slot).expect("listed") as u16
}

/// E3: the legend choice lists `CHOOSE | OBJECT_BASE + slot` (gx-core
/// `control/sba.rs` `enumerate`) under `Topic::StateBased`: each action
/// names its permanent by list position, and no number leaves the view.
/// The 903.9a offer under the same frame and topic is a plain 0 or 1.
#[test]
fn a_legend_choice_names_listed_objects_never_a_slot() {
    let mut w = board(60);
    let at = w.pose(FrameKind::Sba, 0, Some(obj::LEGEND));
    let codes = [
        code(class::CHOOSE, OBJECT_BASE + 37),
        code(class::CHOOSE, OBJECT_BASE + 52),
    ];
    let d = decision(DecisionKind::Choose, Topic::StateBased, 0, at, 2);
    let p = Pending::of(&d, &codes);
    let want = [position_of(&mut w, 0, 37), position_of(&mut w, 0, 52)];
    let v = w.view(0);
    let o = v.options(&p).expect("seat 0 answers");
    assert_eq!(o.operand(), Operand::Object { base: OBJECT_BASE });
    for (a, want) in o.iter().zip(want) {
        assert_eq!(a.subject, Named::Object(want), "{a:?}");
        assert_eq!(a.value, -1, "a store slot number left the view: {a:?}");
    }
    let rep = kit::check_seat(
        &Rows1,
        &mut *w.g,
        None::<&mut kit::Chars<'_, St, Dv>>,
        Some(&p),
        1,
    );
    assert_eq!(rep.map(|r| r.actions), Ok(2));
    let v = w.view(0);
    // rows/1 writes subject kind 2 (an object) and its position; value -1.
    let mut rows = vec![0i32; 22];
    assert_eq!(Rows1.encode_options(&v, &p, &mut rows), Ok(2));
    assert_eq!(rows[1..3], [2, i32::from(want[0])]);
    assert_eq!(rows[8], -1);
    let mut w = board(4);
    let at = w.pose(FrameKind::Sba, 0, Some(obj::COMMANDER_RETURN));
    let codes = [code(class::CHOOSE, 0), code(class::CHOOSE, 1)];
    let d = decision(DecisionKind::Choose, Topic::StateBased, 0, at, 2);
    let p = Pending::of(&d, &codes);
    let v = w.view(0);
    let o = v.options(&p).expect("seat 0 answers");
    assert_eq!(o.operand(), Operand::Number);
    for (i, a) in o.iter().enumerate() {
        assert_eq!((a.subject, a.value), (Named::None, i as i32), "{a:?}");
    }
    // The starting-seat choice (`control/game.rs`, CR 103.1) names seats,
    // relative to the viewer; a frame the view does not know names nothing.
    let at = w.pose(FrameKind::Game, 0, None);
    let codes = [code(class::CHOOSE, 0), code(class::CHOOSE, 3)];
    let d = decision(DecisionKind::Choose, Topic::Plain, 2, at, 2);
    let p = Pending::of(&d, &codes);
    let v = w.view(2);
    let o = v.options(&p).expect("seat 2 answers");
    let got: Vec<Named> = o.iter().map(|a| a.subject).collect();
    assert_eq!(got, [Named::Seat(2), Named::Seat(1)]);
    let d = decision(DecisionKind::Choose, Topic::StateBased, 2, 0xfff0, 2);
    let p = Pending::of(&d, &codes);
    let o = v.options(&p).expect("seat 2 answers");
    assert_eq!(o.operand(), Operand::Unknown);
    assert!(
        o.iter()
            .all(|a| a.subject == Named::Unlisted && a.value == -1)
    );
}

/// E4: both an activation's cost choice (`control/activate/costs.rs`
/// `SLOT_BASE`, `enumerate`) and a `Choose` frame's permanent choice
/// (`control/choose.rs` `enumerate`) list `CHOOSE | OBJECT_BASE + slot`
/// under `Topic::Permanent` (#642 option A). Each names the right object.
#[test]
fn a_cost_choice_names_the_object_its_operand_means() {
    let mut w = board(60);
    let at = w.pose(
        FrameKind::Activate,
        gx_core::control::activate::stage::COSTS,
        None,
    );
    let codes = [
        code(class::CHOOSE, OBJECT_BASE + 37),
        code(class::CHOOSE, OBJECT_BASE + 40),
    ];
    let d = decision(DecisionKind::Choose, Topic::Permanent, 1, at, 2);
    let p = Pending::of(&d, &codes);
    let want = [position_of(&mut w, 1, 37), position_of(&mut w, 1, 40)];
    let v = w.view(1);
    let o = v.options(&p).expect("seat 1 answers");
    assert_eq!(o.operand(), Operand::Object { base: OBJECT_BASE });
    for (a, want) in o.iter().zip(want) {
        assert_eq!(a.subject, Named::Object(want), "cost choice: {a:?}");
    }
    // The kit's decode check resolves each position back to the slot the
    // code names, and the other seats are refused.
    let rep = kit::check_seat(
        &Rows1,
        &mut *w.g,
        None::<&mut kit::Chars<'_, St, Dv>>,
        Some(&p),
        1,
    )
    .unwrap_or_else(|f| panic!("{f:?}"));
    assert_eq!((rep.actions, rep.refusals), (2, 3));
    assert_eq!(rep.topics[Topic::Permanent as usize], 1);
    let mut w = board(60);
    let at = w.pose(FrameKind::Choose, 0, None);
    let codes = [code(class::CHOOSE, OBJECT_BASE + 37)];
    let d = decision(DecisionKind::Choose, Topic::Permanent, 1, at, 1);
    let p = Pending::of(&d, &codes);
    let want = position_of(&mut w, 1, 37);
    let v = w.view(1);
    let a = v.options(&p).expect("seat 1 answers").get(0);
    assert_eq!(a.map(|a| a.subject), Some(Named::Object(want)), "{a:?}");
}
