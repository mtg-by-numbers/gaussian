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
    line(g, seat, kind, at).get("source").and_then(|s: &Value| wire::int(s, "o"))
}

/// What is written of the decision `seat` answers at frame `at`.
fn line(g: &mut St, seat: u8, kind: DecisionKind, at: u16) -> Value {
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
    wire::read(&line).unwrap_or_else(|e| panic!("bad json {line}: {e}"))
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

/// What seat 2 is asked where a `Replace` frame of the batch `rows` waits for one of a list made as it is asked.
fn staged(g: &mut St, rows: &[Event]) -> Value {
    use gx_state::store::d04_control_stack::FrameChoose;
    use gx_state::store::d07_replacement::ReplaceFrame;
    let replace = usize::from(push(g, FrameKind::Replace, 0, None));
    let r = g.regions();
    // The fields behind the two sets, which grow with the slots; a frame with no rows ends where they start.
    let first = replace + frame_size(FrameKind::Replace, r.slots.len(), 0);
    let count = offset_of!(ReplaceFrame, rows) - offset_of!(ReplaceFrame, count);
    r.frames[first - count] = rows.len() as u8;
    for (i, row) in rows.iter().enumerate() {
        let at = first + 16 * i;
        r.frames[at..at + 16].copy_from_slice(&row.to_bytes());
    }
    let size = 16 * rows.len();
    r.control.used += size as u16;
    r.frames[replace + frame::SIZE..][..2].copy_from_slice(&((first + size - replace) as u16).to_le_bytes());
    let at = push(g, FrameKind::Choose, 0, None);
    let f = &mut g.regions().frames[usize::from(at)..];
    f[offset_of!(FrameChoose, ckind)] = gx_core::control::choose::kind::TYPE;
    f[offset_of!(FrameChoose, dest)..][..2].copy_from_slice(&(replace as u16).to_le_bytes());
    line(g, 2, DecisionKind::Choose, at)
}

/// CR 508.4: two creatures that enter attacking at one time are two questions, so each names its own: by its number
/// when the seat knows it, and a token, which is not there yet (CR 111.2), by its card.
#[test]
fn what_an_entering_creature_attacks_names_that_creature() {
    use gx_state::event::EventKind as K;
    let about = |token: Option<u32>| {
        let mut g = game(zone::graveyard(2));
        let me = g.obj(ASKED as u16).expect("live").to_u32();
        let move_to = pack_dest(zone::battlefield(N), Pos::Top);
        let enters = match token {
            None => Event::zone_move(0, me, move_to, Cause::Effect),
            Some(card) => Event::zone_move(0, me, move_to, Cause::Create).with_b(card | 2 << 24),
        };
        // The marker of what attacks a defender that is not chosen yet (`gx-core::act::joins`).
        let mut asks = Event::new(K::DeclareAttacker, 0).with_a(me).with_flags(1 | 4);
        asks.cause = 0xa6;
        let v = staged(&mut g, &[enters, asks]);
        assert_eq!(v.get("operand").and_then(Value::str), Some("target"));
        let about = v.get("about").expect("the question names what enters");
        (wire::int(about, "o"), wire::int(about, "card"))
    };
    assert_eq!(about(None), (Some(i64::from(ASKED)), Some(142)));
    assert_eq!(about(Some(77)), (None, Some(77)));
}

/// CR 401.4: which card goes into the library next is a question of its own, about no one object.
#[test]
fn an_order_in_a_library_is_asked_for_by_name() {
    use gx_state::event::EventKind as K;
    let mut g = game(zone::graveyard(2));
    let me = g.obj(ASKED as u16).expect("live").to_u32();
    let goes = Event::zone_move(0, me, pack_dest(zone::library(2), Pos::Top), Cause::Destroy);
    // The marker of a card whose place its owner says (`gx-core::act::placed`).
    let mut marker = Event::new(K::Shuffle, 0).with_seat(2).with_b(me);
    marker.cause = 0xa7;
    let v = staged(&mut g, &[goes, marker]);
    assert_eq!(v.get("operand").and_then(Value::str), Some("library"));
    assert!(v.get("about").is_none());
}
