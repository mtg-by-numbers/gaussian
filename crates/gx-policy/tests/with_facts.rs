//! `gx_policy::WithFacts` attaches the printed card facts to any policy's
//! decisions, forwards everything else (SRCH-WALK1).

gx_alloc::install!();

use core::mem::offset_of;

use gx_core::control::choose::kind;
use gx_core::control::{Decision, DecisionKind, FrameKind, Topic};
use gx_core::legal::{class, code};
use gx_encode::facts::CardFacts;
use gx_encode::{Pending, SeatView};
use gx_policy::{Ctx, Info, Policy, Tier, WithFacts, answer_with_names};
use gx_state::event::EmitStore;
use gx_state::event::emit::frame;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::n4::Store;
use gx_view::derive::NoProgram;

static PROBE_INFO: Info = Info {
    name: "test/probe-facts",
    tier: Tier::Experimental,
    needs_autopay: false,
    needs_chars: true,
    memory_bytes: 7,
};

#[derive(Clone, Default)]
struct Probe {
    saw_facts: Option<bool>,
    resets: u32,
    last_reset: (u64, u8),
}

impl Policy for Probe {
    fn info(&self) -> &'static Info {
        &PROBE_INFO
    }
    fn reset(&mut self, seed: u64, seat: u8) {
        self.resets += 1;
        self.last_reset = (seed, seat);
    }
    fn choose(&mut self, _v: &SeatView<'_>, p: &Pending<'_>, _cx: &Ctx) -> u16 {
        self.saw_facts = Some(p.facts.is_some());
        0
    }
}

fn pose() -> (Box<Store>, Decision) {
    let mut g = Box::new(Store::EMPTY);
    let r = g.regions();
    let size = gx_core::control::choose::size(r.slots.len());
    let f = r.frames.get_mut(0..size).expect("room for a frame");
    f.fill(0);
    f[frame::KIND] = FrameKind::Choose as u8;
    f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
    f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
    f[offset_of!(FrameChoose, ckind)] = kind::NAME;
    r.control.depth = 1;
    r.control.top = 0;
    r.control.used = size as u16;
    let d = Decision {
        seat: 0,
        answerer: 0,
        kind: DecisionKind::Choose,
        topic: Topic::Plain,
        frame: 0,
        count: 2,
        tag: 0,
    };
    (g, d)
}

#[test]
fn facts_reach_the_inner_policy() {
    let (mut g, d) = pose();
    let codes = [code(class::CHOOSE, 0), code(class::CHOOSE, 1)];
    let cx = Ctx {
        seed: 1,
        seat: 0,
        ordinal: 0,
        turn: 1,
    };
    let facts = CardFacts::build(&NoProgram, 0);

    let mut bare = Probe::default();
    answer_with_names(&mut bare, &mut *g, None, &d, &codes, &cx, &[5, 6]);
    assert_eq!(bare.saw_facts, Some(false), "unwrapped: no facts attached");

    let mut wrapped = WithFacts::new(Probe::default(), &facts);
    let armed = gx_alloc::check::arm();
    let idx = answer_with_names(&mut wrapped, &mut *g, None, &d, &codes, &cx, &[5, 6]);
    assert_eq!(armed.disarm(), 0, "WithFacts must not allocate");
    assert_eq!(idx, 0);
    let inner = wrapped.into_inner();
    assert_eq!(inner.saw_facts, Some(true), "wrapped: facts attached");
}

#[test]
fn info_and_reset_forward() {
    let facts = CardFacts::build(&NoProgram, 0);
    let mut w = WithFacts::new(Probe::default(), &facts);
    assert!(core::ptr::eq(w.info(), &PROBE_INFO));
    w.reset(99, 3);
    let inner = w.into_inner();
    assert_eq!(inner.resets, 1);
    assert_eq!(inner.last_reset, (99, 3));
}
