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
use gx_server::view::{Defs, For, Numbers, write_ask};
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
    ask_of(g, p, seat, &NoBook)
}

/// [`ask`] in a game of the cards of `prog`.
fn ask_of(g: &mut St, p: &Posed, seat: u8, prog: &dyn gx_view::ce::part::Program) -> Value {
    let mut out = Out::new();
    let mut defs = Defs::default();
    out.obj();
    {
        let nums = Numbers::of(g);
        let mut f = For {
            g,
            seat,
            defs: &mut defs,
            nums: &nums,
        };
        write_ask(&mut out, &mut f, None, prog, p);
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

/// The routine of [`Shares`]: a loop over set 0 whose number question is op 1.
struct Shares([gx_prog::op::d02_ir_program_filters::Op; 3]);

impl Shares {
    const ROUTINE: u16 = 9;

    fn new() -> Self {
        let number = format!("CHOOSE_VALUE r1, #{}, ctx.controller", gx_prog::op::CHOICE_NUMBER);
        Shares(["FOR_EACH_IN r2, s0, #3", &number, "NEXT #0"].map(|t| {
            let i = gx_prog::op::parse_line(t).unwrap_or_else(|e| panic!("{t}: {e:?}"));
            i.encode().unwrap_or_else(|e| panic!("{t}: {e:?}"))
        }))
    }
}

impl gx_view::ce::part::Program for Shares {
    fn face(&self, _: u16, _: u8) -> gx_view::ce::part::Face {
        gx_view::ce::part::Face::default()
    }
    fn spell_by_routine(&self, routine: u16) -> Option<gx_prog::spell::Spell<'_>> {
        (routine == Self::ROUTINE).then(|| gx_prog::spell::Spell {
            ops: &self.0,
            routine,
            ..gx_prog::spell::Spell::default()
        })
    }
}

/// CR 608.2d: how many counters go onto this one, of two that were picked. The question names the one the loop is
/// at, and says that another comes after it.
#[test]
fn a_number_for_each_of_several_names_the_object() {
    use core::mem::offset_of;
    use gx_state::event::emit::set_tail;
    use gx_state::store::d04_control_stack::FrameResolve;
    let (mut g, _d) = table();
    let at_a = g.obj(PUBLIC_A as u16).expect("live").to_u32();
    let len = g.regions().slots.len() / 8;
    let below = FrameResolve::SIZE + set_tail::SETS + len;
    let p = {
        let r = g.regions();
        let f = &mut r.frames[..below + FrameChoose::SIZE + 2 * len];
        f.fill(0);
        f[frame::KIND] = FrameKind::Resolve as u8;
        f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(below as u16).to_le_bytes());
        // The answer goes on at op 2.
        f[frame::PC..frame::PC + 2].copy_from_slice(&2u16.to_le_bytes());
        f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
        f[offset_of!(FrameResolve, obj)..][..4].copy_from_slice(&u32::MAX.to_le_bytes());
        f[offset_of!(FrameResolve, routine)..][..2].copy_from_slice(&Shares::ROUTINE.to_le_bytes());
        f[offset_of!(FrameResolve, flags)] = gx_core::control::resolve::flag::RECHECKED;
        f[offset_of!(FrameResolve, regs) + 8..][..4].copy_from_slice(&at_a.to_le_bytes());
        f[FrameResolve::SIZE + set_tail::K] = 1;
        for s in [PUBLIC_A, PUBLIC_B] {
            f[FrameResolve::SIZE + set_tail::SETS + s as usize / 8] |= 1 << (s % 8);
        }
        let c = &mut f[below..];
        let size = (FrameChoose::SIZE + 2 * len) as u16;
        c[frame::KIND] = FrameKind::Choose as u8;
        c[frame::SIZE..frame::SIZE + 2].copy_from_slice(&size.to_le_bytes());
        c[offset_of!(FrameChoose, ckind)] = choose::kind::OPTION;
        r.control.depth = 2;
        r.control.top = below as u16;
        r.control.used = below as u16 + size;
        Posed {
            decision: Decision {
                seat: 2,
                answerer: 2,
                kind: DecisionKind::Choose,
                topic: Topic::Plain,
                frame: below as u16,
                count: 0,
                tag: 0,
            },
            codes: Vec::new(),
            topic: Topic::Plain,
            commander: None,
        }
    };
    let v = ask_of(&mut g, &p, 2, &Shares::new());
    let about = v.get("about").and_then(|o| wire::int(o, "o"));
    assert_eq!((about, wire::int(&v, "later")), (Some(i64::from(PUBLIC_A)), Some(1)), "{v:?}");
    // CR 400.2: another player's card in hand is not named.
    let hidden = g.obj(HIDDEN as u16).expect("live").to_u32();
    let reg = offset_of!(FrameResolve, regs) + 8;
    g.regions().frames[reg..reg + 4].copy_from_slice(&hidden.to_le_bytes());
    let w = ask_of(&mut g, &p, 2, &Shares::new());
    assert!(w.get("about").is_none() && w.get("later").is_none(), "{w:?}");
    g.regions().frames[reg..reg + 4].copy_from_slice(&at_a.to_le_bytes());
    // With no routine to read, or no number asked, no object is named.
    assert!(ask(&mut g, &p, 2).get("about").is_none());
    g.regions().frames[below + offset_of!(FrameChoose, ckind)] = choose::kind::COLOUR;
    assert!(ask_of(&mut g, &p, 2, &Shares::new()).get("about").is_none());
}
