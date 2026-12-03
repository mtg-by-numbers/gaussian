//! A card-name choice (`Choose` kind `NAME`, gx-core `control/choose/name.rs`,
//! CR 201.4, 709.4a, 710.5, 712.16, 716.5) encodes as one option row per entry
//! of `Program::choosable_names()`, with the option's `value` column holding
//! the `u32` name id (never the raw index).

gx_alloc::install!();

use core::mem::offset_of;

use gx_core::control::choose::kind;
use gx_core::control::{Decision, DecisionKind, FrameKind, Topic};
use gx_core::legal::{class, code};
use gx_encode::SeatEncoder;
use gx_encode::kit;
use gx_encode::rows::{OPTION_W, Rows1};
use gx_encode::view::{Board, Named, Operand, Pending, SeatView};
use gx_state::event::EmitStore;
use gx_state::event::emit::frame;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::n4;

type St = n4::Store;
type Dv = n4::Derived;

struct World {
    g: Box<St>,
}

impl World {
    fn new() -> Self {
        World {
            g: Box::new(St::EMPTY),
        }
    }

    /// Writes a `Choose` frame of `kind::NAME` on top of an empty frame stack.
    fn pose_name(&mut self) -> u16 {
        let r = self.g.regions();
        let size = gx_core::control::choose::size(r.slots.len());
        let at = usize::from(r.control.used);
        let f = r.frames.get_mut(at..at + size).expect("room for a frame");
        f.fill(0);
        f[frame::KIND] = FrameKind::Choose as u8;
        f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
        f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
        f[offset_of!(FrameChoose, ckind)] = kind::NAME;
        r.control.used = (at + size) as u16;
        at as u16
    }

    fn view(&mut self, seat: u8) -> SeatView<'_> {
        SeatView::new(Board::new(&mut *self.g, None), seat)
    }
}

fn decision(frame: u16, answerer: u8, count: usize) -> Decision {
    Decision {
        seat: answerer,
        answerer,
        kind: DecisionKind::Choose,
        topic: Topic::Plain,
        frame,
        count: count as u16,
        tag: 0,
    }
}

fn encode_rows(w: &mut World, seat: u8, p: &Pending<'_>) -> Vec<Vec<i32>> {
    let width = usize::from(OPTION_W);
    let mut out = vec![0i32; width * p.codes.len()];
    let v = w.view(seat);
    let armed = gx_alloc::check::arm();
    let res = Rows1.encode_options(&v, p, &mut out);
    assert_eq!(armed.disarm(), 0, "no allocation inside option encode");
    assert_eq!(res, Ok(p.codes.len()));
    out.chunks_exact(width).map(<[i32]>::to_vec).collect()
}

#[test]
fn name_choice_encodes_one_option_per_name() {
    let mut w = World::new();
    let at = w.pose_name();
    let names = [17u32, 42, 99];
    let codes = [
        code(class::CHOOSE, 0),
        code(class::CHOOSE, 1),
        code(class::CHOOSE, 2),
    ];
    let d = decision(at, 1, codes.len());
    let p = Pending::of(&d, &codes).with_names(&names);

    let op = w.view(1).options(&p).map(|o| o.operand());
    assert_eq!(op, Ok(Operand::Name));

    let rows = encode_rows(&mut w, 1, &p);
    assert_eq!(rows.len(), names.len());
    assert_ne!(rows[0], rows[1]);
    assert_ne!(rows[1], rows[2]);
    assert_ne!(rows[0], rows[2]);

    // Other seats are refused the decision.
    for seat in [0u8, 2, 3] {
        assert!(w.view(seat).options(&p).is_err());
    }

    // Conformance kit: determinism, bounds, refusal, decode, zero allocs, redaction.
    let rep = kit::check_seat(
        &Rows1,
        &mut *w.g,
        None::<&mut kit::Chars<'_, St, Dv>>,
        Some(&p),
        3,
    );
    assert_eq!(rep.map(|r| r.actions), Ok(3));
}

#[test]
fn name_option_value_is_the_name_id() {
    let mut w = World::new();
    let at = w.pose_name();
    let names = [301u32, 709, 1068];
    let codes = [
        code(class::CHOOSE, 0),
        code(class::CHOOSE, 1),
        code(class::CHOOSE, 2),
    ];
    let d = decision(at, 0, codes.len());
    let p = Pending::of(&d, &codes).with_names(&names);

    {
        let v = w.view(0);
        let o = v.options(&p).expect("seat 0 answers");
        let got: Vec<(u8, Named, Named, i32)> = o
            .iter()
            .map(|a| (a.class, a.subject, a.target, a.value))
            .collect();
        let want: Vec<(u8, Named, Named, i32)> = names
            .iter()
            .map(|&id| (class::CHOOSE, Named::None, Named::None, id as i32))
            .collect();
        assert_eq!(got, want);
    }

    let rows = encode_rows(&mut w, 0, &p);
    for (row, &id) in rows.iter().zip(&names) {
        assert_eq!(row[0], i32::from(class::CHOOSE));
        assert_eq!((row[1], row[2]), (0, -1), "subject is Named::None");
        assert_eq!(row[8], id as i32, "value column holds the name id");
    }

    // An out-of-range index or missing name table never leaks the raw index.
    let bad_codes = [code(class::CHOOSE, 5)];
    let bad_d = decision(at, 0, 1);
    let bad_p = Pending::of(&bad_d, &bad_codes).with_names(&names);
    let bad_rows = encode_rows(&mut w, 0, &bad_p);
    assert_eq!(bad_rows[0][8], -1);
}
