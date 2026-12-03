//! `fixed`'s `Choose` rule reads an object operand's owner, so a `CHOOSE_OBJ`
//! decision (`Choose` kind `OBJECT`, gx-core `control/choose/object.rs`,
//! CR 701.21, 101.4) is answered by which permanent it picks: the wire bot
//! takes an option this seat does not own when one is listed (its target
//! rule, CR 601.2c, applied to a `Choose`). The topic the frame poses decides
//! whether that path is taken at all (`legal::operand::object_base`).

gx_alloc::install!();

use core::mem::offset_of;

use gx_core::control::choose::kind as ck;
use gx_core::control::kind::topic_of;
use gx_core::control::{Decision, DecisionKind, FrameKind, Topic};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{class, code};
use gx_encode::view::{Board, Pending, SeatView};
use gx_policy::{Ctx, Fixed, Policy};
use gx_state::event::emit::frame;
use gx_state::event::{EmitStore, Event, emit};
use gx_state::journal::NoJournal;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

/// The two battlefield permanents the choice lists: both controlled by the
/// choosing seat, one owned by it and one by an opponent.
const MINE: u16 = 1;
const THEIRS: u16 = 2;

struct World {
    g: Box<St>,
    d: Box<Dv>,
}

impl World {
    fn new() -> Self {
        let mut w = World {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
        };
        for (slot, owner, card) in [(MINE, 0u8, 301u32), (THEIRS, 1u8, 302u32)] {
            let ev = Event::zone_move(
                0,
                u32::from(slot),
                pack_dest(zone::battlefield(n4::N), Pos::Bottom),
                Cause::Create,
            )
            .with_b(card | u32::from(owner) << 24);
            let g = &mut *w.g;
            let d = &mut *w.d;
            assert!(emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).is_ok());
        }
        w
    }

    /// Writes a `Choose` frame of kind `OBJECT` on top of an empty stack.
    fn pose_object_choose(&mut self) -> u16 {
        let r = self.g.regions();
        let size = gx_core::control::choose::size(r.slots.len());
        let at = usize::from(r.control.used);
        let f = r.frames.get_mut(at..at + size).expect("room for a frame");
        f.fill(0);
        f[frame::KIND] = FrameKind::Choose as u8;
        f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
        f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
        f[offset_of!(FrameChoose, ckind)] = ck::OBJECT;
        r.control.used = (at + size) as u16;
        at as u16
    }
}

/// Fixed's answer to a two-permanent choice posed with `topic`.
fn answer_with(w: &mut World, at: u16, topic: Topic, codes: &[u32]) -> u16 {
    let d = Decision {
        seat: 0,
        answerer: 0,
        kind: DecisionKind::Choose,
        topic,
        frame: at,
        count: codes.len() as u16,
        tag: 0,
    };
    let p = Pending::of(&d, codes);
    let cx = Ctx {
        seed: 1,
        seat: 0,
        ordinal: 0,
        turn: 1,
    };
    let mut fixed = Fixed::plain();
    let v = SeatView::new(Board::new(&mut *w.g, None), 0);
    fixed.choose(&v, &p, &cx)
}

#[test]
fn fixed_chooses_by_owner_under_the_object_topic() {
    let mut w = World::new();
    let at = w.pose_object_choose();
    let mine = code(class::CHOOSE, OBJECT_BASE + u32::from(MINE));
    let theirs = code(class::CHOOSE, OBJECT_BASE + u32::from(THEIRS));

    // The `CHOOSE_OBJ` topic makes the list an object operand, so the option
    // naming the opponent's permanent is the one the target rule takes.
    let topic = topic_of(FrameKind::Choose, 0, ck::OBJECT);
    assert_eq!(
        answer_with(&mut w, at, topic, &[mine, theirs]),
        1,
        "the opponent's permanent is the owner-aware pick"
    );
    // Order does not matter: still the one this seat does not own.
    assert_eq!(answer_with(&mut w, at, topic, &[theirs, mine]), 0);
    // One owned permanent only: nothing better is listed, so the first
    // listed object is taken (`_ => true` in the target rule).
    assert_eq!(answer_with(&mut w, at, topic, &[mine]), 0);

    // The plain topic never decodes the operands as objects, so the owner
    // never enters the answer and the first listed option wins.
    assert_eq!(
        answer_with(&mut w, at, Topic::Plain, &[mine, theirs]),
        0,
        "a plain topic cannot tell the two permanents apart"
    );

    // What `CHOOSE_OBJ` poses (`control/kind.rs`): the permanent topic, the
    // one `object_base` decodes by.
    assert_eq!(topic, Topic::Permanent);
}
