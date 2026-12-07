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
