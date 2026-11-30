//! The seat view reads a combat damage amount (`Choose` kind `DAMAGE`,
//! gx-core `control/combat/assign.rs`, CR 510.1c, 702.19b) as a plain
//! number, so `rows/1` writes the amount in each option's value column; any
//! other `Choose` frame under `Topic::Plain` still names nothing.

gx_alloc::install!();

use core::mem::offset_of;

use gx_core::control::choose::kind;
use gx_core::control::{Decision, DecisionKind, FrameKind, Topic};
use gx_core::legal::{class, code};
use gx_encode::SeatEncoder;
use gx_encode::rows::Rows1;
use gx_encode::view::{Board, Named, Operand, Pending, SeatView};
use gx_state::event::EmitStore;
use gx_state::event::emit::frame;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::n4;

type St = n4::Store;

/// Writes a `Choose` frame of choice byte `ckind` on top of an empty
/// frame stack; returns its offset.
fn pose(g: &mut St, ckind: u8) -> u16 {
    let r = g.regions();
    let size = gx_core::control::choose::size(r.slots.len());
    let at = usize::from(r.control.used);
    let f = r.frames.get_mut(at..at + size).expect("room for a frame");
    f.fill(0);
    f[frame::KIND] = FrameKind::Choose as u8;
    f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
    f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
    f[offset_of!(FrameChoose, ckind)] = ckind;
    r.control.used = (at + size) as u16;
    at as u16
}

fn decision(frame: u16, count: usize) -> Decision {
    Decision {
        seat: 0,
        answerer: 0,
        kind: DecisionKind::Choose,
        topic: Topic::Plain,
        frame,
        count: count as u16,
        tag: 0,
    }
}

#[test]
fn a_damage_amount_is_a_number() {
    let mut g = Box::new(St::EMPTY);
    let at = pose(&mut g, kind::DAMAGE);
    let codes: Vec<u32> = (2..=6).map(|n| code(class::CHOOSE, n)).collect();
    let d = decision(at, codes.len());
    let p = Pending::of(&d, &codes);
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    let o = v.options(&p).expect("seat 0 answers");
    assert_eq!(o.operand(), Operand::Number);
    let got: Vec<(Named, i32)> = o.iter().map(|a| (a.subject, a.value)).collect();
    let want: Vec<(Named, i32)> = (2..=6).map(|n| (Named::None, n)).collect();
    assert_eq!(got, want);
    let mut rows = vec![0i32; 11 * codes.len()];
    let armed = gx_alloc::check::arm();
    let n = Rows1.encode_options(&v, &p, &mut rows);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(n, Ok(codes.len()));
    assert_eq!(rows[8], 2, "the value column holds the amount");
}

#[test]
fn another_plain_choose_names_nothing() {
    let mut g = Box::new(St::EMPTY);
    let at = pose(&mut g, kind::FLOW);
    let codes = [code(class::CHOOSE, 0), code(class::CHOOSE, 1)];
    let d = decision(at, 2);
    let p = Pending::of(&d, &codes);
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    let o = v.options(&p).expect("seat 0 answers");
    assert_eq!(o.operand(), Operand::Unknown);
}
