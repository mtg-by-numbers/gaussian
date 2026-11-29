//! `gx-server::posed`: the one adapter between a session and the engine's
//! posed-decision interface.
//!
//! Today a [`Decision`] carries its kind and count, and its legal list is
//! rebuilt by `legal::enumerate` over the posing frame. When the engine
//! moves to a decision kind tag and a caller-owned option buffer, only
//! [`pose`] changes: every other module reads a [`Posed`].
//!
//! Each option's stable id is its engine action code (04, "the legal list":
//! class in bits 24 to 31, operand below), so an id names the same action
//! however the list is ordered; the index `apply` takes is found from it.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_core::control::{Ctx, Decision, Env, FrameKind, StoreRng};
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
    /// The posing frame's kind (what a `Choose` answer means).
    pub frame: Option<FrameKind>,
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

/// Lists decision `d`'s legal actions (one enumeration, as the bench driver
/// does) and the posing frame's kind.
pub fn pose(g: &mut St, d: &mut Dv, x: &mut Scratch, prog: &dyn Program, dec: Decision) -> Posed {
    let mut buf = vec![0u32; usize::from(dec.count)];
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, prog, x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(g, d, &mut log, &mut env);
    let frame = cx.frame(dec.frame);
    if let Some(f) = frame {
        let mut sink = Sink::all(&mut buf);
        legal::enumerate(&mut cx, f, dec.kind, &mut sink);
    }
    Posed {
        decision: dec,
        codes: buf,
        frame: frame.map(|f| f.kind),
    }
}
