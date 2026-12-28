//! A choice of a source of damage names a source that has ceased to exist (CR 609.7a,
//! 111.7) by its last known information, to a client and to a seat view, though its option
//! carries the slot of the ability on the stack that refers to it. The same slot at another
//! choice of objects is the ability. Hand-built store, no card data.

gx_alloc::install!();

use core::mem::offset_of;

use gx_core::control::choose::kind::OBJECT;
use gx_core::control::choose::{MIXED, departed::Departed};
use gx_core::control::{FrameKind, Topic};
use gx_core::legal::{class, code, operand::OBJECT_BASE};
use gx_encode::view::{Board, Place, SeatView};
use gx_server::json::Out;
use gx_server::session::{Dv, N, St};
use gx_server::view::{Defs, For, Numbers, write_option};
use gx_server::wire;
use gx_state::event::emit::frame;
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};

struct Prog;
impl Program for Prog {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
}

const TOKEN: u16 = 3;
const ABILITY: u16 = 5;
const CARD: u16 = 107;

fn put(g: &mut St, d: &mut Dv, ev: Event) {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).expect("emit");
}

/// A token of `CARD` that p2 owned and p1 controlled is gone; p1's ability of it is on the stack.
fn board() -> (Box<St>, ObjRef) {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let to = pack_dest(zone::battlefield(N), Pos::Bottom);
    let token = Event::zone_move(0, u32::from(TOKEN), to, Cause::Create)
        .with_b(u32::from(CARD) | 2 << 24);
    put(&mut g, &mut d, token);
    let old = g.obj(TOKEN).expect("live");
    let push = Event::new(K::PushAbility, 1)
        .with_seat(1)
        .with_a(u32::from(ABILITY))
        .with_b(old.to_u32())
        .with_c(1);
    put(&mut g, &mut d, push);
    let r = g.regions();
    r.slots[usize::from(TOKEN)].zone = zone::NONE;
    r.slots[usize::from(ABILITY)].cast_flags |= 1;
    r.lki_free[0] &= !1;
    let l = &mut r.lki[0];
    l.old = old.to_u32();
    l.set_owner(2);
    l.set_controller(1);
    let at = offset_of!(ChEntry, copy);
    l.chars_copy[at..at + 4].copy_from_slice(&u32::from(CARD).to_le_bytes());
    (g, old)
}

/// Poses a choice of objects; `flag` is the byte that tells what kind of one.
fn pose(g: &mut St, flag: u8) {
    let r = g.regions();
    let s = r.slots.len();
    // The record, the two slot sets and the eight seat bytes (`choose/mixed.rs`).
    let tail = FrameChoose::SIZE + 2 * s.div_ceil(8).next_multiple_of(8);
    let size = tail + 8;
    let f = &mut r.frames[..size];
    f.fill(0);
    f[frame::KIND] = FrameKind::Choose as u8;
    f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
    f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
    f[offset_of!(FrameChoose, ckind)] = OBJECT | MIXED;
    f[tail + 2] = flag;
    (r.control.depth, r.control.top, r.control.used) = (1, 0, size as u16);
}

/// The `src` of the option that carries the ability's slot, as a client reads it.
fn src(g: &mut St) -> wire::Value {
    let (mut out, mut defs) = (Out::new(), Defs::default());
    let nums = Numbers::of(g);
    let mut f = For {
        g,
        seat: 0,
        defs: &mut defs,
        nums: &nums,
    };
    let c = code(class::CHOOSE, OBJECT_BASE + u32::from(ABILITY));
    write_option(&mut out, &mut f, &Prog, c, Topic::Permanent);
    let v = wire::read(&out.finish()).expect("an option");
    v.get("src").expect("names an object").clone()
}

/// What a seat view says the ability on the stack stands for.
fn seen(g: &mut St) -> Option<Departed> {
    let v = SeatView::new(Board::new(g, None), 0);
    let at = v.objects().position(|o| o.place == Place::Stack);
    v.departed_source(at.expect("the ability is listed") as u16)
}

#[test]
fn a_departed_source_is_shown_as_it_last_was() {
    let (mut g, old) = board();
    pose(&mut g, 1);
    let v = src(&mut g);
    let read = ["o", "card", "own", "ctl", "gone"].map(|k| wire::int(&v, k));
    assert_eq!(read, [ABILITY.into(), CARD.into(), 2, 1, 1].map(Some));
    let want = Departed {
        obj: old,
        card: CARD,
        face: 0,
        owner: 2,
        controller: 1,
    };
    assert_eq!(seen(&mut g), Some(want));
}

#[test]
fn the_ability_is_itself_at_another_choice_and_beside_a_live_source() {
    let (mut g, _) = board();
    pose(&mut g, 0);
    assert_eq!(wire::int(&src(&mut g), "gone"), None);
    assert_eq!(seen(&mut g), None);
    // Its source is there, so it is listed itself and the ability stands for nothing.
    g.regions().slots[usize::from(TOKEN)].zone = zone::battlefield(N);
    pose(&mut g, 1);
    assert_eq!(wire::int(&src(&mut g), "gone"), None);
    assert_eq!(seen(&mut g), None);
}
