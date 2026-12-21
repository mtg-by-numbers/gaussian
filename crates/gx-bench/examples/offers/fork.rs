//! A copy of a position the copy checks answer on (`topics.rs`): its own store, `derived` and
//! `Scratch`, stepped and answered through `gx_core::control` alone, so a check reads the
//! engine's own errors and never a driver's (CR 601.2, 608.2; 04 "apply"). A position is the
//! store, `derived` and the program of an [`Arena`](super::Arena) (`Arena::parts`).

use gx_core::control::{Ctx, Decision, Env, Outcome, StepError, StoreRng, apply};
use gx_core::legal;
use gx_state::event::facet::NAMES;
use gx_state::event::verify::StoreFacets;
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived, Store};
use gx_view::ce::part::Program;

/// A position: the store, `derived` and the program that reads them.
pub type Parts<'a> = (&'a Store, &'a Derived, &'a dyn Program);

pub struct Fork {
    pub g: Box<Store>,
    pub d: Box<Derived>,
    x: Box<Scratch>,
}

impl Default for Fork {
    fn default() -> Self {
        Self {
            g: Box::new(Store::EMPTY),
            d: Box::new(Derived::ZERO),
            x: Box::new(Scratch::ZERO),
        }
    }
}

impl Fork {
    /// Makes this the position `(g, d)`, with no list posed in its `Scratch`.
    pub fn load(&mut self, g: &Store, d: &Derived) {
        *self.g = *g;
        *self.d = *d;
        legal::clear_tag(&mut self.x.legal_tag);
        super::monitors::copied();
    }

    /// The legal list of `d`, listed again from the store.
    pub fn list(&mut self, prog: &dyn Program, d: &Decision) -> Vec<u32> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, prog, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), Store, StoreRng>::new(
            &mut self.g,
            &mut self.d,
            &mut log,
            &mut env,
        );
        let Some(f) = cx.frame(d.frame) else {
            return vec![];
        };
        let mut out = vec![0; usize::from(d.count)];
        legal::enumerate(&mut cx, f, d.kind, &mut legal::Sink::all(&mut out));
        out
    }

    /// The tag of the decision pending on the copy, read again from `derived`.
    pub fn tag(&mut self, prog: &dyn Program) -> Option<u32> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, prog, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), Store, StoreRng>::new(
            &mut self.g,
            &mut self.d,
            &mut log,
            &mut env,
        );
        cx.decision().ok().flatten().map(|d| d.tag)
    }

    /// Answers the decision tagged `tag` with entry `i`.
    pub fn apply(&mut self, prog: &dyn Program, tag: u32, i: u16) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, prog, &mut *self.x);
        apply::<NoJournal, (), Store, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, tag, i)
    }
}

/// What differs between two stores, by facet name (`gx_state::event::verify`); the undo marks'
/// buffer and the bytes no facet owns are named last. Empty when the stores are equal.
pub fn differs(a: &Store, b: &Store) -> String {
    if a == b {
        return String::new();
    }
    let f = a.touched(b);
    let mut names: Vec<&str> = NAMES
        .iter()
        .enumerate()
        .filter(|&(i, _)| i < 64 && f >> i & 1 != 0)
        .map(|(_, n)| *n)
        .collect();
    if a.mark_buffer != b.mark_buffer {
        names.push("mark-buffer");
    }
    if names.is_empty() {
        names.push("bytes-no-facet-owns");
    }
    names.join("+")
}
