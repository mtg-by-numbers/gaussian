//! `gx-server::posed`: the one adapter between a session and the engine's
//! posed-decision interface.
//!
//! A [`Decision`] carries its kind, `topic` and count; its legal list is
//! read from the session's `Scratch` through `legal::posed` (filled once by
//! `step`), and listed again only on a tag miss. Every other module reads
//! a [`Posed`]; codes are decoded with `gx_core::legal::operand`.
//!
//! Each option's stable id is its engine action code (04, "the legal list":
//! class in bits 24 to 31, operand below), so an id names the same action
//! however the list is ordered; the index `apply` takes is found from it.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_core::control::{Ctx, Decision, Env, StoreRng, Topic};
use gx_core::legal::{self, Sink};
use gx_state::journal::NoJournal;
use gx_view::ce::part::Program;

use crate::session::{Dv, Scratch, St};

/// A posed decision and its legal list, listed once.
#[derive(Clone, Debug)]
pub struct Posed {
    /// The engine's decision.
    pub decision: Decision,
    /// Its legal action codes in canonical order: index `i` is `apply`'s `i`.
    pub codes: Vec<u32>,
    /// Which choice a `Choose` decision is (the decision's `topic`).
    pub topic: Topic,
}

impl Posed {
    /// The `apply` index of option id `id`, if listed.
    pub fn index_of(&self, id: u32) -> Option<u16> {
        self.codes
            .iter()
            .position(|&c| c == id)
            .and_then(|i| u16::try_from(i).ok())
    }
}

/// Decision `dec`'s legal actions: the list `step` left in the session's
/// `Scratch` when its tag still names `dec` (`legal::posed`, no second
/// listing), else one enumeration over the posing frame, as the bench driver
/// does.
pub fn pose(g: &mut St, d: &mut Dv, x: &mut Scratch, prog: &dyn Program, dec: Decision) -> Posed {
    let codes = match legal::posed(x, g, &dec) {
        Some(list) => list.to_vec(),
        None => enumerate(g, d, x, prog, dec),
    };
    Posed {
        decision: dec,
        codes,
        topic: dec.topic,
    }
}

fn enumerate(
    g: &mut St,
    d: &mut Dv,
    x: &mut Scratch,
    prog: &dyn Program,
    dec: Decision,
) -> Vec<u32> {
    let mut buf = vec![0u32; usize::from(dec.count)];
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, prog, x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(g, d, &mut log, &mut env);
    // Only what the frame lists, never padding up to `count` (F34).
    let mut n = 0;
    if let Some(f) = cx.frame(dec.frame) {
        let mut sink = Sink::all(&mut buf);
        legal::enumerate(&mut cx, f, dec.kind, &mut sink);
        n = sink.count() as usize;
    }
    buf.truncate(n);
    buf
}
