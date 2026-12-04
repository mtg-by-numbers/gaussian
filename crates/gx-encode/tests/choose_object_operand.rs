//! A `CHOOSE_OBJ` decision (`Choose` kind `OBJECT`, gx-core
//! `control/choose/object.rs`, CR 701.21, 101.4) names battlefield
//! permanents, so each option encodes as the object it names: a
//! `Named::Object` position, never the raw `OBJECT_BASE + slot` number. The
//! topic the frame poses is what the encoder reads
//! (`legal::operand::object_base`), so a topic that says `Plain` makes every
//! permanent look alike to a seat view.

gx_alloc::install!();

use core::mem::offset_of;

use gx_core::control::choose::kind as ck;
use gx_core::control::kind::topic_of;
use gx_core::control::{Decision, DecisionKind, FrameKind};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{class, code};
use gx_encode::view::{Board, Named, Operand, Pending, SeatView};
use gx_state::event::emit::frame;
use gx_state::event::{EmitStore, Event, emit};
use gx_state::journal::NoJournal;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

/// The two battlefield slots the choice lists, with distinct cards and
/// distinct owners, both controlled by the seat that answers.
const S1: u16 = 1;
const S2: u16 = 6;

struct World {
    g: Box<St>,
    d: Box<Dv>,
}

impl World {
    /// Four seats; two battlefield permanents owned by different seats (so an
    /// option's recorded owner is a fact of the store, not of the encoding).
    fn new() -> Self {
        let mut w = World {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
        };
        for (slot, owner, card) in [(S1, 0u8, 201u32), (S2, 1u8, 202u32)] {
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

    fn view(&mut self, seat: u8) -> SeatView<'_> {
        SeatView::new(Board::new(&mut *self.g, None), seat)
    }
}

#[test]
fn choose_object_options_are_the_permanents_they_name() {
    let mut w = World::new();
    let at = w.pose_object_choose();
    let topic = topic_of(FrameKind::Choose, 0, ck::OBJECT);
    let codes = [
        code(class::CHOOSE, OBJECT_BASE + u32::from(S1)),
        code(class::CHOOSE, OBJECT_BASE + u32::from(S2)),
    ];
    let d = Decision {
        seat: 0,
        answerer: 0,
        kind: DecisionKind::Choose,
        topic,
        frame: at,
        count: codes.len() as u16,
        tag: 0,
    };
    let p = Pending::of(&d, &codes);

    let v = w.view(0);
    assert_eq!(
        v.options(&p).map(|o| o.operand()),
        Ok(Operand::Object { base: OBJECT_BASE }),
        "a CHOOSE_OBJ decision is an object operand"
    );
    let seen: Vec<(Named, u16, u8)> = {
        let o = v.options(&p).expect("seat 0 answers");
        o.iter()
            .map(|a| {
                assert_eq!(a.class, class::CHOOSE);
                let Named::Object(pos) = a.subject else {
                    panic!("expected Named::Object, got {:?}", a.subject);
                };
                let ob = v
                    .objects()
                    .nth(usize::from(pos))
                    .expect("the option names a listed object");
                assert_eq!(ob.place, gx_encode::view::Place::Battlefield);
                (a.subject, ob.card, ob.owner)
            })
            .collect()
    };

    // Two distinct positions, each the card of the slot it names, in code
    // order: the option says which permanent, and to whom it belongs.
    assert_ne!(seen[0].0, seen[1].0, "distinct permanents, distinct names");
    assert_eq!(seen[0].1, 201, "the first option is the first slot's card");
    assert_eq!(seen[0].2, 0, "owned by the answering seat");
    assert_eq!(
        seen[1].1, 202,
        "the second option is the second slot's card"
    );
    assert_eq!(seen[1].2, 1, "owned by an opponent");
}

/// A mixed choice (`CHOOSE_OBJS`, CR 701.34a) lists a seat as its number next
/// to the objects; the option names the seat, as the viewer numbers it.
#[test]
fn a_seat_in_an_object_choice_is_named_as_a_seat() {
    let mut w = World::new();
    let at = w.pose_object_choose();
    let topic = topic_of(FrameKind::Choose, 0, ck::OBJECT);
    let codes = [code(class::CHOOSE, 1)];
    let d = Decision {
        seat: 0,
        answerer: 0,
        kind: DecisionKind::Choose,
        topic,
        frame: at,
        count: 1,
        tag: 0,
    };
    let p = Pending::of(&d, &codes);
    let v = w.view(0);
    let o = v.options(&p).expect("seat 0 answers");
    let a = o.iter().next().expect("one option");
    assert_eq!(a.subject, Named::Seat(1));
}
