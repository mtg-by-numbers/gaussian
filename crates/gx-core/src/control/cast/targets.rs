//! Reading a stack object's chosen targets back from the targets pool.

use gx_state::event::{EmitStore, stack_word};
use gx_state::store::ObjRef;

/// The targets of stack object `o` (the targets pool run `targets_at`
/// names); `count` entries, each [`stack_word::UNCHOSEN`] when unwritten.
pub fn targets_of<G: EmitStore + ?Sized>(g: &mut G, o: ObjRef, count: usize) -> [u32; 8] {
    let mut out = [stack_word::UNCHOSEN; 8];
    let r = g.regions();
    let run = r
        .slots
        .get(o.slot as usize)
        .and_then(|s| stack_word::run(s.targets_at));
    let Some((first, n)) = run else {
        return out;
    };
    for (i, v) in out.iter_mut().enumerate().take(count.min(n).min(8)) {
        if let Some(t) = r.targets.get(first + i) {
            *v = t.to_u32();
        }
    }
    out
}

/// The whole targets run of stack object `o` and its count: an "X target" run
/// word's picks lie past the eight entries [`targets_of`] reads (CR 601.2c).
pub fn targets_run<G: EmitStore + ?Sized>(
    g: &mut G,
    o: ObjRef,
) -> ([u32; stack_word::MAX_TARGETS], usize) {
    let mut out = [stack_word::UNCHOSEN; stack_word::MAX_TARGETS];
    let r = g.regions();
    let run = r
        .slots
        .get(o.slot as usize)
        .and_then(|s| stack_word::run(s.targets_at));
    let (first, n) = run.unwrap_or((0, 0));
    for (v, t) in out.iter_mut().zip(r.targets.iter().skip(first).take(n)) {
        *v = t.to_u32();
    }
    (out, n)
}
