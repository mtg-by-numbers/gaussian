//! A posed decision names the object that asks it as `"source"` (17, "Adapter
//! to the reference web client"): the spell being cast (CR 601.2) or the
//! object that is resolving, below its choice frame (608.2). An object the
//! seat may not know is not named, and combat names none. Frames are
//! hand-built, no card data.

gx_alloc::install!();

use core::mem::offset_of;
use gx_core::control::cast::stage;
use gx_core::control::{Decision, DecisionKind, FrameKind, Topic, frame_size};
use gx_server::json::Out;
use gx_server::posed::Posed;
use gx_server::session::{Dv, N, St};
use gx_server::view::{Defs, For, Numbers, write_ask};
use gx_server::wire::{self, Value};
use gx_state::event::emit::frame;
use gx_state::event::{EmitStore, Event, emit};
use gx_state::journal::NoJournal;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::NoProgram;

const ASKED: u32 = 37;

/// A store with object [`ASKED`] of seat 2 in zone `z`.
fn game(z: u8) -> Box<St> {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let ev = Event::zone_move(0, ASKED, pack_dest(z, Pos::Bottom), Cause::Create)
        .with_b(142 | 2 << 24);
    assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).is_ok());
    g
}

/// Pushes a frame of `kind`; `obj` is where it holds [`ASKED`], if it does.
fn push(g: &mut St, kind: FrameKind, pc: u16, obj: Option<usize>) -> u16 {
    let word = g.obj(ASKED as u16).expect("live").to_u32();
    let r = g.regions();
    let size = frame_size(kind, r.slots.len(), 0);
    let at = usize::from(r.control.used);
    let below = if at == 0 { frame::NONE_BELOW } else { r.control.top };
    let f = r.frames.get_mut(at..at + size).expect("room for a frame");
    f.fill(0);
    f[frame::KIND] = kind as u8;
    f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
    f[frame::PC..frame::PC + 2].copy_from_slice(&pc.to_le_bytes());
    f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&below.to_le_bytes());
    if let Some(o) = obj {
        f[o..o + 4].copy_from_slice(&word.to_le_bytes());
    }
    r.control.depth += 1;
    r.control.top = at as u16;
    r.control.used = (at + size) as u16;
    at as u16
}

/// The slot of the `"source"` of the decision `seat` answers at frame `at`.
fn source(g: &mut St, seat: u8, kind: DecisionKind, at: u16) -> Option<i64> {
    let p = Posed {
        decision: Decision {
            seat,
            answerer: seat,
            kind,
            topic: Topic::Target,
            frame: at,
            count: 0,
            tag: 1,
        },
        codes: Vec::new(),
        topic: Topic::Target,
        commander: None,
    };
    let mut defs = Defs::default();
    let nums = Numbers::of(g);
    let mut o = Out::new();
    o.obj();
    write_ask(
        &mut o,
        &mut For {
            g,
            seat,
            defs: &mut defs,
            nums: &nums,
        },
        None,
        &NoProgram,
        &p,
    );
    o.end_obj();
    let line = o.finish();
    let v = wire::read(&line).unwrap_or_else(|e| panic!("bad json {line}: {e}"));
    v.get("source").and_then(|s: &Value| wire::int(s, "o"))
}

#[test]
fn a_target_of_a_spell_being_cast_names_the_spell() {
    let mut g = game(zone::stack(N));
    let at = push(&mut g, FrameKind::Cast, stage::ANNOUNCE, Some(offset_of!(CastFrame, obj)));
    let got = source(&mut g, 2, DecisionKind::Choose, at);
    assert_eq!(got, Some(i64::from(ASKED)));
}

#[test]
fn a_choice_during_a_resolution_names_what_resolves() {
    let mut g = game(zone::stack(N));
    push(&mut g, FrameKind::Resolve, 0, Some(offset_of!(FrameResolve, obj)));
    let at = push(&mut g, FrameKind::Choose, 0, None);
    // The seat that answers need not be its controller.
    let got = source(&mut g, 1, DecisionKind::Choose, at);
    assert_eq!(got, Some(i64::from(ASKED)));
}

/// CR 400.2: a card in another player's hand is never named.
#[test]
fn an_object_the_seat_may_not_know_is_not_named() {
    let mut g = game(zone::hand(2));
    let at = push(&mut g, FrameKind::Cast, stage::ANNOUNCE, Some(offset_of!(CastFrame, obj)));
    assert_eq!(source(&mut g, 1, DecisionKind::Choose, at), None);
    assert_eq!(source(&mut g, 2, DecisionKind::Choose, at), Some(i64::from(ASKED)));
}

#[test]
fn a_declaration_of_attackers_names_no_object() {
    let mut g = game(zone::stack(N));
    let at = push(&mut g, FrameKind::DeclareAttackers, 0, None);
    assert_eq!(source(&mut g, 1, DecisionKind::DeclareAttackers, at), None);
}
