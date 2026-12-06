//! #2437: a `Choose` decision over a non-object operand (a colour, a seat, a
//! damage amount, a creature type, a card name, a word) says what its options'
//! `"n"` means, as `"operand"`, so a client labels each option. A decision of
//! any other kind carries none. The frame is laid by hand, as the other
//! server wire tests do.

gx_alloc::install!();

use gx_core::control::{Decision, DecisionKind, FrameKind, Topic, choose};
use gx_server::json::Out;
use gx_server::posed::Posed;
use gx_server::session::{Dv, N, St};
use gx_server::view::{Defs, For, write_ask};
use gx_server::wire::{self, Value};
use gx_state::event::emit::frame;
use gx_state::event::{EmitStore, Event, emit};
use gx_state::journal::NoJournal;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::zone::{self, Cause, Pos, pack_dest};

/// The slots of the table: 4 and 5 on the battlefield, 6 in seat 1's hand.
const PUBLIC_A: u32 = 4;
const PUBLIC_B: u32 = 5;
const HIDDEN: u32 = 6;

fn table() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    for (slot, z, owner) in [
        (PUBLIC_A, zone::battlefield(N), 0u8),
        (PUBLIC_B, zone::battlefield(N), 1),
        (HIDDEN, zone::hand(1), 1),
    ] {
        let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b((200 + slot) | u32::from(owner) << 24);
        assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).is_ok());
    }
    (g, d)
}

/// Lays a `Choose` frame of `ckind` whose pick set holds `picked`.
fn pose(g: &mut St, ckind: u8, picked: &[u32], topic: Topic) -> Posed {
    let r = g.regions();
    let size = choose::size(r.slots.len());
    let f = r.frames.get_mut(0..size).expect("room for a frame");
    f.fill(0);
    f[frame::KIND] = FrameKind::Choose as u8;
    f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
    f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
    f[core::mem::offset_of!(FrameChoose, ckind)] = ckind;
    for &s in picked {
        f[FrameChoose::SIZE + s as usize / 8] |= 1 << (s % 8);
    }
    r.control.depth = 1;
    r.control.top = 0;
    r.control.used = size as u16;
    Posed {
        decision: Decision {
            seat: 2,
            answerer: 2,
            kind: DecisionKind::Choose,
            topic,
            frame: 0,
            count: 0,
            tag: 0,
        },
        codes: Vec::new(),
        topic,
        commander: None,
    }
}

/// What the ask of `p` says to `seat`.
fn ask(g: &mut St, p: &Posed, seat: u8) -> Value {
    let mut out = Out::new();
    let mut defs = Defs::default();
    out.obj();
    {
        let mut f = For {
            g,
            seat,
            defs: &mut defs,
        };
        write_ask(&mut out, &mut f, None, &NoBook, p);
    }
    out.end_obj();
    wire::read(&out.finish()).unwrap_or_else(|e| panic!("{e}"))
}

struct NoBook;
impl gx_view::ce::part::Program for NoBook {
    fn face(&self, _: u16, _: u8) -> gx_view::ce::part::Face {
        gx_view::ce::part::Face::default()
    }
}

fn operand(v: &Value) -> Option<String> {
    v.get("operand")?.str().map(str::to_owned)
}

#[test]
fn each_non_object_choice_names_its_operand() {
    use choose::kind;
    let (mut g, _d) = table();
    for (ck, want) in [
        (kind::COLOUR, "colour"),
        (kind::PLAYER, "player"),
        (kind::DAMAGE, "damage"),
        (kind::TYPE, "type"),
        (kind::NAME, "name"),
        (kind::WORD, "word"),
    ] {
        let p = pose(&mut g, ck, &[], Topic::Plain);
        let v = ask(&mut g, &p, 2);
        assert_eq!(operand(&v).as_deref(), Some(want), "{v:?}");
    }
}

#[test]
fn an_object_choice_names_no_operand() {
    let (mut g, _d) = table();
    let p = pose(&mut g, choose::kind::PERMANENT, &[], Topic::Permanent);
    assert_eq!(operand(&ask(&mut g, &p, 2)), None);
}
