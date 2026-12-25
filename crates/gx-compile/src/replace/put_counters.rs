//! `gx-compile::replace::put_counters`: the row of a replacement of the counters
//! that would be put on a permanent (CR 122.6, 614.1a).
//!
//! The routine is `ADD` or `MULTIPLY` with a counter kind and a small number in
//! its argument, as `gx_view::repl_index::put_counters` packs them; the
//! compiler does not depend on that crate, so the numbers are here too and
//! `gx-core`'s table test compares them.
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md).

use super::{ProgFilters, ReplDef, class, filter, kind, qual, routine};
use crate::filter::Refusal;
use gx_ir::filter::{Filter, ObjRef};
use gx_ir::put_counters::{CounterChange, PutCounters, Putter};

/// The number of an `ADD` that takes one away, and of a `MULTIPLY` that halves.
pub const WORD: u16 = 15;
/// The largest plain number the argument holds.
pub const MAX: u8 = 9;

/// The entry of `p`. One about this permanent alone also applies to the counters
/// it enters with itself (CR 614.12, 122.6), but no entry of a permanent is read
/// before it is on the battlefield: it is refused by name.
pub(super) fn def(p: &PutCounters, pf: &mut ProgFilters<'_>) -> Result<ReplDef, Refusal> {
    if p.objects == Filter::SameObject(ObjRef::Source) {
        return Err("engine:replaced counters on itself as it enters".into());
    }
    let (form, n) = match p.change {
        CounterChange::Plus(n) if n <= MAX => (routine::ADD, u16::from(n)),
        CounterChange::Times(n) if n <= MAX => (routine::MULTIPLY, u16::from(n)),
        CounterChange::Minus(1) => (routine::ADD, WORD),
        CounterChange::HalfDown => (routine::MULTIPLY, WORD),
        _ => return Err("engine:replaced counter number".into()),
    };
    let id = match p.kind {
        Some(k) => crate::routine::counter::of(k)?,
        None => 0,
    };
    Ok(ReplDef {
        kind: kind::ADD_COUNTERS,
        zq: 0,
        qualifier: qual::PUT_COUNTERS,
        class: class::OTHER,
        flags: 0,
        routine: routine::code(form, u16::from(id) << 4 | n),
        affected: pf.code(&p.objects)?,
        source: match p.by {
            Putter::Any => filter::ANY,
            Putter::You => filter::YOU,
            Putter::Opponent => filter::OPPONENT,
        },
    })
}
