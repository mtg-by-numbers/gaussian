//! Which layer-4 effects may depend on one another (CR 613.8a), and the pairs
//! the compiled scopes prove independent, whatever the board holds.

use super::delta::{entry_at_bytes, reaches};
use super::part::{Part, Program, Rel, layer, static_cond};
use super::{CeEntry, NO_RECORD, ce_scope, entry_from_bytes, flag, head, layer_at, part_of};
use crate::derive::Facts;
use gx_prog::filter::patch;

/// The seat whose permanents are all that entry `e`, part `p`, can reach or
/// read, when its scope says so: a static's filtered scope that names "you
/// control" in its part filter or in every clause of its program filter, read
/// off the object it tests and nothing attached to it, under no condition but
/// the turn. `None` for anything else, "each" and "your opponents control"
/// included.
fn own_side(f: &Facts<'_>, prog: &dyn Program, e: &CeEntry, p: &Part) -> Option<u8> {
    let cond = e.reserve as u8;
    if e.record != NO_RECORD
        || e.scope != ce_scope::NONE
        || p.filter.attached
        || p.filter.self_only
        || p.cda
        || (e.reserve != 0 && cond != static_cond::DURING_YOUR_TURN)
    {
        return None;
    }
    let pf = prog
        .has_part_filters()
        .then(|| prog.part_filter(e.routine, e.part))
        .flatten();
    if pf.is_some_and(|x| x.reads_worn() || x.reads_host()) {
        return None;
    }
    let yours = p.filter.ctl == Rel::You
        || pf.is_some_and(|x| {
            x.n != 0
                && x.clauses
                    .iter()
                    .take(usize::from(x.n))
                    .all(|c| patch::has_ctrl(c.patch) && !patch::ctrl_ne(c.patch))
        });
    let slot = f.slots.get(usize::from(e.src as u16))?;
    yours.then(|| slot.controller())
}

/// Whether neither of two layer-4 entries can change what the other applies
/// to or does (CR 613.8a), because each reaches and reads the permanents of
/// its own controller only and those are two seats. Asked only while nothing
/// changes control ([`head::special::CONTROLS`] clear), so a source's
/// walked controller is the store's; a source that changes hands rebuilds
/// `ce`. Whether an effect exists is not decided here: a basic land type set
/// that takes a source's abilities (CR 305.7) is tested apart.
fn apart(
    f: &Facts<'_>,
    prog: &dyn Program,
    (ex, px): (&CeEntry, &Part),
    (ey, py): (&CeEntry, &Part),
) -> bool {
    own_side(f, prog, ex, px)
        .zip(own_side(f, prog, ey, py))
        .is_some_and(|(x, y)| x != y)
}

/// Whether some layer-4 entry's filter reads card types or subtypes that
/// another layer-4 entry of the same CDA class writes and the two are not
/// [`apart`], or a layer-4 basic-land
/// `SetSubtypes` entry (CR 305.7) can reach the source of another layer-4
/// static entry of the same CDA class (CR 613.8a): gates
/// `head::special::TYPES_REACHED` so games with no such pair stay on the plain
/// timestamp loop.
pub(super) fn types_reached(
    f: &Facts<'_>,
    prog: &dyn Program,
    (ents, n): (&[u8], usize),
    special: u32,
) -> bool {
    let fixed_ctl = special & head::special::CONTROLS == 0;
    let start = (0..n)
        .take_while(|&i| layer_at(ents, i) < layer::L4)
        .count();
    let end = start
        + (start..n)
            .take_while(|&i| layer_at(ents, i) == layer::L4)
            .count();
    let decode = |i: usize| {
        let e = entry_from_bytes(entry_at_bytes(ents, i));
        let p = part_of(prog, e.routine, e.part)?;
        Some((e, p))
    };
    for i in start..end {
        let Some((ex, px)) = decode(i) else {
            continue;
        };
        let r = crate::chars::dep_reads_types(prog, &ex, &px);
        let is_static = ex.record == NO_RECORD;
        if r == 0 && !is_static {
            continue;
        }
        let src = ex.src as u16 as usize;
        for j in start..end {
            if j == i {
                continue;
            }
            let Some((ey, py)) = decode(j) else {
                continue;
            };
            if ex.effect == ey.effect || (ex.flags & flag::CDA) != (ey.flags & flag::CDA) {
                continue;
            }
            let writes = crate::chars::dep_writes_types(py.op) & r != 0;
            if (writes && !(fixed_ctl && apart(f, prog, (&ex, &px), (&ey, &py))))
                || (is_static
                    && crate::chars::is_basic_land_set(prog, &py)
                    && reaches(f, prog, &ey, src))
            {
                return true;
            }
        }
    }
    false
}
