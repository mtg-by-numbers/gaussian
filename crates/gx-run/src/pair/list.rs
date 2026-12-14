//! The legal list of a posed decision, listed afresh when the `Scratch` no
//! longer holds it.

use gx_core::control::{Ctx, Decision, Env, StoreRng};
use gx_core::legal;
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;

use super::game::{Dv, St};

/// The legal list of `dec`: the `Scratch`'s posed list when it still holds
/// it, else a fresh listing.
pub(super) fn codes(
    x: &mut Scratch,
    g: &mut St,
    d: &mut Dv,
    program: &dyn gx_view::ce::part::Program,
    dec: &Decision,
) -> Vec<u32> {
    if let Some(codes) = legal::posed(&*x, &*g, dec) {
        return codes.to_vec();
    }
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, program, &mut *x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let Some(f) = cx.frame(dec.frame) else {
        return Vec::new();
    };
    let mut out = vec![0u32; usize::from(dec.count)];
    let mut sink = legal::Sink::all(&mut out);
    legal::enumerate(&mut cx, f, dec.kind, &mut sink);
    super::tally::stalled(env.stalls);
    out
}
