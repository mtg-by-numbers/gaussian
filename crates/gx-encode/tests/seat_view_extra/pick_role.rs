//! Tests for `PosingContext::{min, max, role}` (#6263): one fixture store per
//! pick role, the posing frame (and the frame a `Choose` frame delivers to)
//! written by hand as the engine leaves it.

use core::mem::offset_of;

use gx_core::control::choose::kind as ck;
use gx_core::control::resolve::flag as rflag;
use gx_core::control::{DecisionKind, FrameKind, Topic};
use gx_core::legal::{class, code};
use gx_encode::view::{Board, Pending, PickRole, PosingContext, SeatView};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::parse_line;
use gx_prog::spell::Spell;
use gx_state::event::emit::frame;
use gx_state::store::d04_control_stack::{FrameChoose, FrameResolve};
use gx_state::store::d09_sba::SbaFrame;
use gx_view::ce::part::{Face, Program};
use gx_view::sba_cand::obj;

use super::{St, write_frame};

/// The routine the fixture's `Resolve` frame runs.
const ROUTINE: u16 = 77;

const SEARCH: &str = "SEARCH r0, #0, ctx.controller";
const SCRY: &str = "SCRY ctx.controller, r0, ctx.controller";
const SURVEIL: &str = "SURVEIL ctx.controller, r0";
const MANIFEST: &str = "MANIFEST r1, ctx.controller, #2";
const RET: &str = "RET";

/// A program whose one routine is `ops` (the suspended instruction and its
/// neighbours).
struct OpsProg {
    ops: [Op; 2],
}

impl OpsProg {
    /// Assembles two instruction lines.
    fn new(a: &str, b: &str) -> Self {
        let line = |t: &str| {
            parse_line(t)
                .unwrap_or_else(|e| panic!("parse {t}: {e:?}"))
                .encode()
                .unwrap_or_else(|e| panic!("encode {t}: {e:?}"))
        };
        OpsProg {
            ops: [line(a), line(b)],
        }
    }
}

impl Program for OpsProg {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        (routine == ROUTINE).then(|| Spell {
            ops: &self.ops,
            routine,
            ..Spell::default()
        })
    }
}

/// `n` `CHOOSE` codes and a `DONE`.
fn codes(n: u32) -> Vec<u32> {
    let mut v: Vec<u32> = (0..n).map(|i| code(class::CHOOSE, 16 + i)).collect();
    v.push(code(class::DONE, 0));
    v
}

fn ask(at: u16, topic: Topic, codes: &[u32]) -> Pending<'_> {
    Pending {
        kind: DecisionKind::Choose,
        topic,
        answerer: 0,
        frame: at,
        codes,
        names: &[],
        name_count: 0,
        facts: None,
        wanted: None,
    }
}

/// A `Choose` frame body: `ckind`, `kindx`, bounds, picks so far, destination.
fn choose_body(ckind: u8, kindx: u8, (min, max, picked): (u8, u8, u8), dest: u16) -> Vec<u8> {
    let h = frame::HEADER;
    let mut b = vec![0u8; FrameChoose::SIZE - h];
    b[offset_of!(FrameChoose, ckind) - h] = ckind;
    b[offset_of!(FrameChoose, kindx) - h] = kindx;
    b[offset_of!(FrameChoose, min) - h] = min;
    b[offset_of!(FrameChoose, max) - h] = max;
    b[offset_of!(FrameChoose, picked) - h] = picked;
    let d = offset_of!(FrameChoose, dest) - h;
    b[d..d + 2].copy_from_slice(&dest.to_le_bytes());
    b
}

/// A store whose frame 0 is `dest_kind` at `pc` (`dest_body` its body) and
/// frame 1 a `Choose` frame with `body` above it; returns the `Choose` frame's
/// offset.
fn over(g: &mut St, (dest_kind, dest_size, pc): (FrameKind, usize, u16), dest_body: &[u8], body: &[u8]) -> u16 {
    write_frame(g, 0, dest_kind, dest_size, pc, frame::NONE_BELOW, dest_body);
    let at = dest_size as u16;
    write_frame(g, at, FrameKind::Choose, FrameChoose::SIZE, 0, 0, body);
    at
}

/// A suspended `Resolve` frame body for a stack object that left (so the
/// frame's own routine is read, CR 608.2) with `aux` kept.
fn resolve_body(aux: u32) -> Vec<u8> {
    let h = frame::HEADER;
    let mut b = vec![0u8; FrameResolve::SIZE - h];
    let o = offset_of!(FrameResolve, obj) - h;
    b[o..o + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    let r = offset_of!(FrameResolve, routine) - h;
    b[r..r + 2].copy_from_slice(&ROUTINE.to_le_bytes());
    b[offset_of!(FrameResolve, flags) - h] = rflag::RECHECKED;
    let a = offset_of!(FrameResolve, aux) - h;
    b[a..a + 4].copy_from_slice(&aux.to_le_bytes());
    b
}

/// The context of a library pick over a `Resolve` frame suspended at `pc`
/// with `aux`, its routine `prog`'s; `(min, max, picked)` the frame's bounds.
fn library(prog: &OpsProg, pc: u16, aux: u32, bounds: (u8, u8, u8), open: u32) -> PosingContext {
    let mut g = Box::new(St::EMPTY);
    let body = choose_body(ck::LIBRARY, 0, bounds, 0);
    let at = over(&mut g, (FrameKind::Resolve, FrameResolve::SIZE, pc), &resolve_body(aux), &body);
    let c = codes(open);
    let v = SeatView::new(Board::new(&mut *g, None), 0).with_program(prog);
    v.posing_context(&ask(at, Topic::Library, &c))
}

fn bounds_role(c: PosingContext) -> (u8, u8, PickRole) {
    (c.min, c.max, c.role)
}

#[test]
fn search_pick_takes_and_needs_the_program() {
    // `SEARCH` suspends at the op after it (`exec::library`).
    let prog = OpsProg::new(SEARCH, RET);
    let c = library(&prog, 1, 0, (0, 2, 0), 3);
    assert_eq!(bounds_role(c), (0, 2, PickRole::Take));
    assert_eq!(c.choose_kind, ck::LIBRARY);

    // Without the program the bounds stand and the role is unknown.
    let mut g = Box::new(St::EMPTY);
    let body = choose_body(ck::LIBRARY, 0, (0, 2, 0), 0);
    let at = over(&mut g, (FrameKind::Resolve, FrameResolve::SIZE, 1), &resolve_body(0), &body);
    let cs = codes(3);
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    let c = v.posing_context(&ask(at, Topic::Library, &cs));
    assert_eq!(bounds_role(c), (0, 2, PickRole::None));
}

#[test]
fn scry_split_bottoms_and_its_ordering_orders() {
    // `SCRY` restarts at its own op; aux holds n = 3, and 0xFF until the split is in.
    let prog = OpsProg::new(SCRY, RET);
    let c = library(&prog, 0, 3 | 0xFF << 8, (0, 3, 0), 3);
    assert_eq!(bounds_role(c), (0, 3, PickRole::Bottom));
    // The split is in, two cards stay: each pick is the next position of an end.
    let c = library(&prog, 0, 3 | 2 << 8, (1, 1, 0), 2);
    assert_eq!(bounds_role(c), (1, 1, PickRole::Order));
}

#[test]
fn surveil_split_goes_to_the_graveyard() {
    let prog = OpsProg::new(SURVEIL, RET);
    let c = library(&prog, 0, 2 | 0xFF << 8, (0, 2, 0), 2);
    assert_eq!(bounds_role(c), (0, 2, PickRole::Graveyard));
}

#[test]
fn a_scry_after_a_search_is_not_the_searchs_role() {
    // A search suspended at a `SCRY` that has not run keeps aux 0: the pick
    // is the search's.
    let prog = OpsProg::new(SEARCH, SCRY);
    let c = library(&prog, 1, 0, (0, 1, 0), 4);
    assert_eq!(bounds_role(c), (0, 1, PickRole::Take));
}

#[test]
fn manifest_dread_keeps_the_pick() {
    let prog = OpsProg::new(MANIFEST, RET);
    let c = library(&prog, 0, 1, (1, 1, 0), 2);
    assert_eq!(bounds_role(c), (1, 1, PickRole::Keep));
}

#[test]
fn legend_rule_keeps_one() {
    let mut g = Box::new(St::EMPTY);
    let mut body = vec![0u8; SbaFrame::SIZE - frame::HEADER];
    body[offset_of!(SbaFrame, choice) - frame::HEADER] = obj::LEGEND as u8;
    write_frame(&mut g, 0, FrameKind::Sba, SbaFrame::SIZE, 0, frame::NONE_BELOW, &body);
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    let c = v.posing_context(&ask(0, Topic::StateBased, &[]));
    assert_eq!(bounds_role(c), (1, 1, PickRole::Keep));
}

#[test]
fn discard_loses_and_counts_the_picks_left() {
    // The cleanup discard (CR 514.1): two to discard, one made.
    let mut g = Box::new(St::EMPTY);
    let body = choose_body(ck::HAND, 0, (2, 2, 1), 0);
    let at = over(&mut g, (FrameKind::Step, 16, 0), &[], &body);
    let cs = codes(5);
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    let c = v.posing_context(&ask(at, Topic::Hand, &cs));
    assert_eq!(bounds_role(c), (1, 1, PickRole::Lose));
}

#[test]
fn sacrifice_loses() {
    let mut g = Box::new(St::EMPTY);
    let body = choose_body(ck::PERMANENT, 0, (1, 1, 0), 0);
    let at = over(&mut g, (FrameKind::Resolve, FrameResolve::SIZE, 0), &resolve_body(0), &body);
    let cs = codes(2);
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    let c = v.posing_context(&ask(at, Topic::Permanent, &cs));
    assert_eq!(bounds_role(c), (1, 1, PickRole::Lose));
}

#[test]
fn mulligan_bottoms_then_orders() {
    // CR 103.5: the cards to bottom, then their order.
    let mut g = Box::new(St::EMPTY);
    let body = choose_body(ck::HAND, 0, (2, 2, 0), 0);
    let at = over(&mut g, (FrameKind::Game, 32, 0), &[], &body);
    let cs = codes(7);
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    let c = v.posing_context(&ask(at, Topic::Hand, &cs));
    assert_eq!(bounds_role(c), (2, 2, PickRole::Bottom));

    let mut g = Box::new(St::EMPTY);
    let body = choose_body(ck::LIBRARY, 0, (1, 1, 0), 0);
    let at = over(&mut g, (FrameKind::Game, 32, 0), &[], &body);
    let cs = codes(2);
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    let c = v.posing_context(&ask(at, Topic::Library, &cs));
    assert_eq!(bounds_role(c), (1, 1, PickRole::Order));
}

#[test]
fn a_pile_is_a_pile() {
    let mut g = Box::new(St::EMPTY);
    let body = choose_body(ck::host(ck::PILE), ck::PILE, (0, 4, 0), 0);
    let at = over(&mut g, (FrameKind::Resolve, FrameResolve::SIZE, 0), &resolve_body(0), &body);
    let cs = codes(4);
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    let c = v.posing_context(&ask(at, Topic::Library, &cs));
    assert_eq!(bounds_role(c), (0, 4, PickRole::Pile));
}

#[test]
fn a_payment_pays() {
    // A yes or no to pay (CR 118.12): no pick list, so no bounds.
    let mut g = Box::new(St::EMPTY);
    let body = choose_body(ck::PAY, 0, (0, 1, 0), 0);
    let at = over(&mut g, (FrameKind::Resolve, FrameResolve::SIZE, 0), &resolve_body(0), &body);
    let cs = [code(class::CHOOSE, 0), code(class::CHOOSE, 1)];
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    let c = v.posing_context(&ask(at, Topic::YesNo, &cs));
    assert_eq!(bounds_role(c), (0, 0, PickRole::Pay));

    // A cast's mana window (CR 601.2g).
    let mut g = Box::new(St::EMPTY);
    let size = gx_state::store::d05_cast_resolve::CastFrame::SIZE;
    write_frame(&mut g, 0, FrameKind::Cast, size, gx_core::control::cast::stage::MANA, frame::NONE_BELOW, &[]);
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    let c = v.posing_context(&ask(0, Topic::Mana, &[]));
    assert_eq!(c.role, PickRole::Pay);
}

#[test]
fn trigger_ordering_orders() {
    let mut g = Box::new(St::EMPTY);
    write_frame(&mut g, 0, FrameKind::TriggerOrder, 64, 0, frame::NONE_BELOW, &[]);
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    let c = v.posing_context(&ask(0, Topic::Plain, &[]));
    assert_eq!(bounds_role(c), (0, 0, PickRole::Order));
}

#[test]
fn an_object_choice_says_no_role_but_its_bounds() {
    let mut g = Box::new(St::EMPTY);
    let body = choose_body(ck::OBJECT, 0, (1, 3, 1), 0);
    let at = over(&mut g, (FrameKind::Resolve, FrameResolve::SIZE, 0), &resolve_body(0), &body);
    // One candidate left: the bounds clamp to them (CR 609.3).
    let cs = codes(1);
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    let c = v.posing_context(&ask(at, Topic::Permanent, &cs));
    assert_eq!(bounds_role(c), (0, 1, PickRole::None));
}
