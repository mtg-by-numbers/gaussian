//! `ce`'s comparison of the entry list a refresh built with the one `chars`
//! last walked: which static entries were added or removed (and what they can
//! reach), and whether anything else moved (06 "Incremental behaviour").

use super::{CeEntry, NO_RECORD, entry_from_bytes, flag, head, layer, u32_at};
use crate::ce::part::{Op, Part, Program, Rel, static_cond};
use crate::derive::{self, Facts, Refresh};
use gx_prog::filter::{Filter as ProgFilter, patch, sig as pf_sig};
use gx_state::event::emit::ce_scope;

/// Bytes of the delta set at the largest layout (S/8 at eight seats).
pub(super) const DELTA_MAX: usize = gx_state::store::n8::S / 8;

/// Whether two encoded entries are the same entry: every byte but the index
/// (`order`, 20 to 22) and the effect id (28 to 30), which a rebuild renumbers.
fn same_entry(a: &[u8], b: &[u8]) -> bool {
    a.len() == CeEntry::SIZE
        && b.len() == CeEntry::SIZE
        && a.get(..20) == b.get(..20)
        && a.get(22..28) == b.get(22..28)
        && a.get(30..) == b.get(30..)
}

/// The walk-order key of an encoded entry: layer, non-CDA, timestamp.
fn order_key(b: &[u8]) -> (u8, u8, u32) {
    let flags = b.get(24).copied().unwrap_or(0);
    super::build::rank(
        b.get(15).copied().unwrap_or(0),
        flags & flag::CDA != 0,
        u32_at(b, 4),
    )
}

/// The slot sets a comparison fills: the reach of added entries, the sources
/// of added entries, and the sources of entries that stayed. `bf`: some entry
/// reaches every battlefield slot, which `compare` marks once for the batch.
struct Sets {
    delta: [u8; DELTA_MAX],
    added: [u8; DELTA_MAX],
    kept: [u8; DELTA_MAX],
    bf: bool,
    /// Some entry's filter names the stack or a graveyard (CR 611.3a): `compare`
    /// marks those zones' slots once for the batch.
    off: bool,
}

impl Sets {
    const ADDED: bool = true;
    const KEPT: bool = false;

    /// Marks slot `si` in the delta set (an entry's one-slot reach).
    fn reach(&mut self, si: usize) {
        if let Some(b) = self.delta.get_mut(si / 8) {
            *b |= 1 << (si % 8);
        }
    }

    fn put(&mut self, which: bool, si: usize) {
        let set = if which {
            &mut self.added
        } else {
            &mut self.kept
        };
        if let Some(b) = set.get_mut(si / 8) {
            *b |= 1 << (si % 8);
        }
    }
}

/// How the new entry list differs from the old one `chars` walked.
pub(super) enum Diff {
    /// The same entries (effect ids may have shifted).
    Same,
    /// Only entries that change narrowly were added or removed; their reach
    /// went to the delta set.
    Narrow,
    /// An entry that cannot change narrowly came or went, or the order is
    /// ambiguous.
    Wide,
    /// As `Wide`, and what an old entry reached is not known: the old list is
    /// gone, or one had a locked set with an object off the battlefield.
    Lost,
}

pub(super) fn entry_at_bytes(b: &[u8], i: usize) -> &[u8] {
    b.get(CeEntry::SIZE * i..CeEntry::SIZE * (i + 1))
        .unwrap_or(&[])
}

/// Marks in `sets` the slots static entry `e` reaches: the object its source
/// is attached to now for an "enchanted" or "equipped" part (CR 301.5c,
/// 303.4e; none when unattached; the host it left is dirty from the move,
/// `hosts_moved`), its source for a self or characteristic-defining part,
/// else every battlefield slot (an object that left is dirty from its move).
///
/// A record entry's scope comes first (611.2c): its locked set's members or
/// the one object its ObjRef names (none when that object is gone: it moved,
/// so its slot is dirty). An old entry's goes through [`reach_of_old`].
fn reach_of(r: &Refresh<'_, '_, '_>, e: &CeEntry, sets: &mut Sets) {
    let f = r.facts;
    let p = super::part_of(r.prog, e.routine, e.part);
    if p.is_some_and(|p| p.op == Op::GrantStatic) {
        sets.bf = true;
    }
    if let Some(set) = ce_scope::set(e.scope) {
        let w = f.locked.len() / ce_scope::SETS as usize;
        for si in derive::members(f.locked.get(set * w..(set + 1) * w).unwrap_or(&[])) {
            sets.reach(si);
        }
        return;
    }
    if e.scope != ce_scope::NONE {
        if let Some(si) = f.resolve(e.scope) {
            sets.reach(si);
        }
        return;
    }
    let Some(p) = p else {
        return;
    };
    if p.filter.attached {
        let host = f.slots.get(e.src as u16 as usize).map(|x| x.attached);
        if let Some(h) = host.and_then(|a| f.resolve(a)) {
            sets.reach(h);
        }
        return;
    }
    if p.filter.self_only || p.cda {
        sets.reach(e.src as u16 as usize);
        return;
    }
    sets.bf = true;
    sets.off |= r
        .prog
        .part_filter(e.routine, e.part)
        .is_some_and(|f| f.reads_zone());
}

/// Whether an entry's coming or going stays inside its reach: one that neither
/// changes control (every "you control" filter reads it, 613.1b), removes
/// abilities (613.1f), copies, nor needs a full walk ([`super::sum::narrow_part`]).
///
/// A full-walk entry that is characteristic-defining is narrow all the same.
/// It applied to its own source and nothing else (CR 604.3, 613.3), so its
/// going changes that one slot, which [`reach_of`] puts in the delta set.
/// Whatever still counts is a full-walk entry of the new list, so the seed walks
/// every counting source and its members (613.4a, `chars::seed::counted_reach`).
fn narrow_entry(r: &Refresh<'_, '_, '_>, e: &CeEntry) -> bool {
    (e.flags & flag::FULL_WALK == 0 || e.flags & flag::CDA != 0)
        && super::part_of(r.prog, e.routine, e.part)
            .is_some_and(|p| super::sum::narrow_part(r.prog, &p))
}

/// [`reach_of`] an entry of the old list. A removed record's locked set is
/// cleared with it (611.2c), and another record may hold it by now: so the whole
/// battlefield, where its members were. False when one was elsewhere.
fn reach_of_old(r: &Refresh<'_, '_, '_>, e: &CeEntry, sets: &mut Sets) -> bool {
    reach_of(r, e, sets);
    sets.bf |= ce_scope::set(e.scope).is_some();
    e.flags & flag::OFF_FIELD == 0
}

/// Takes old entry `i` as removed: its reach goes to `delta`, unless it is
/// not [`narrow_entry`] or not known (then false).
fn gone(r: &Refresh<'_, '_, '_>, old: &[u8], i: usize, sets: &mut Sets) -> bool {
    let e = entry_from_bytes(entry_at_bytes(old, i));
    narrow_entry(r, &e) && reach_of_old(r, &e, sets)
}

/// Takes the old entries from `i` on that sort strictly before new entry
/// `n` as removed; returns the index of the first old entry left and whether
/// it is `n`, or `None` when one is not [`gone`]. A kept one costs one compare.
fn gone_before(
    r: &Refresh<'_, '_, '_>,
    old: &[u8],
    old_n: usize,
    mut i: usize,
    n: &[u8],
    sets: &mut Sets,
) -> Option<(usize, bool)> {
    loop {
        let Some(o) = (i < old_n).then(|| entry_at_bytes(old, i)) else {
            return Some((i, false));
        };
        if same_entry(o, n) {
            return Some((i, true));
        }
        if order_key(o) >= order_key(n) {
            return Some((i, false));
        }
        if !gone(r, old, i, sets) {
            return None;
        }
        i += 1;
    }
}

/// Compares the old entries with the new ones, both in walk order, writing
/// the reach of added and removed static entries into `delta`. Survivors
/// keep their relative order (effect ids follow record then slot order), so
/// a mismatch is an addition when the new entry sorts strictly before the
/// old one, a removal when the old one sorts strictly before the new, and
/// anything else is [`Diff::Wide`].
fn diff_entries(
    r: &Refresh<'_, '_, '_>,
    old: &[u8],
    old_n: usize,
    new: &[u8],
    new_n: usize,
    sets: &mut Sets,
) -> Diff {
    let (mut i, mut moved) = (0, false);
    for j in 0..new_n {
        let n = entry_at_bytes(new, j);
        let src = u32_at(n, 0) as u16 as usize;
        let Some((k, same)) = gone_before(r, old, old_n, i, n, sets) else {
            return Diff::Wide;
        };
        (i, moved) = (k, moved || k > i);
        if same {
            sets.put(Sets::KEPT, src);
            i += 1;
            continue;
        }
        let before = i < old_n && order_key(n) < order_key(entry_at_bytes(old, i));
        if !before && i < old_n {
            return Diff::Wide;
        }
        let e = entry_from_bytes(n);
        if e.record == NO_RECORD {
            sets.put(Sets::ADDED, src);
        } else if !narrow_entry(r, &e) {
            return Diff::Wide;
        }
        reach_of(r, &e, sets);
        moved = true;
    }
    for k in i..old_n {
        if !gone(r, old, k, sets) {
            return Diff::Wide;
        }
        moved = true;
    }
    if moved { Diff::Narrow } else { Diff::Same }
}

/// [`diff_entries`] over the old list and the new one beside it, and, for
/// added or removed statics, the header's sets brought up to date.
pub(super) fn compare(r: &mut Refresh<'_, '_, '_>, old_n: usize, n: usize) -> Diff {
    let mut sets = Sets {
        delta: [0; DELTA_MAX],
        added: [0; DELTA_MAX],
        kept: [0; DELTA_MAX],
        bf: false,
        off: false,
    };
    let (old, new) = r.parts.ce_entries.split_at(CeEntry::SIZE * old_n);
    let mut diff = diff_entries(r, old, old_n, new, n, &mut sets);
    let wide = matches!(diff, Diff::Wide);
    if wide {
        // The seed walks what the new entries reach; what only an old one
        // reached is here, whichever of them came or went.
        for i in 0..old_n {
            if !reach_of_old(r, &entry_from_bytes(entry_at_bytes(old, i)), &mut sets) {
                diff = Diff::Lost;
            }
        }
        (sets.added, sets.kept) = ([0; DELTA_MAX], [0; DELTA_MAX]);
    }
    if wide || matches!(diff, Diff::Narrow) {
        // Every filtered entry reaches the battlefield: one walk of the
        // segment, however many entries the batch added or removed.
        if sets.bf {
            let (order, zones, index) = (r.facts.order, r.facts.zones, r.facts.index);
            let bf = gx_state::zone::battlefield(r.facts.n);
            for &si in gx_state::zone::segment(order, zones, index, bf) {
                sets.reach(usize::from(si));
            }
        }
        if sets.off {
            reach_off_field(r, &mut sets);
        }
        let s = r.parts.dr.s;
        let dlen = (s / 8).min(DELTA_MAX);
        let o = &mut *r.parts.ce_orders;
        if let Some(d) = o.get_mut(head::DELTA..head::DELTA + dlen) {
            for (x, y) in d.iter_mut().zip(sets.delta) {
                *x |= y;
            }
        }
        // Sources whose every entry is new: an object's statics, none kept.
        if let Some(d) = o.get_mut(head::DELTA + s / 8..head::DELTA + s / 8 + dlen) {
            for ((x, a), k) in d.iter_mut().zip(sets.added).zip(sets.kept) {
                *x |= a & !k;
            }
        }
    }
    diff
}

/// Marks in `sets` every slot of the stack and of the graveyards: what an entry
/// whose filter names one of those zones reaches (CR 611.3a).
fn reach_off_field(r: &Refresh<'_, '_, '_>, sets: &mut Sets) {
    let (order, zones, index, n) = (r.facts.order, r.facts.zones, r.facts.index, r.facts.n);
    let yards = (0..n).map(gx_state::zone::graveyard);
    for z in yards.chain([gx_state::zone::stack(n)]) {
        for &si in gx_state::zone::segment(order, zones, index, z) {
            sets.reach(usize::from(si));
        }
    }
}

/// Whether control entry `y` can reach slot `x`, as `chars`' scope test
/// reads it: its locked set or ObjRef, its source's host for an attached
/// part, its source for a self part; any other filter may (CR 613.1b). An
/// attached link moves with `Attach` (which re-stamps the attachment and
/// rebuilds `ce`, CR 613.7e) or `Unattach` (which sets `ATTACH` and makes
/// `ce` rebuild when `CONTROL_REACHED` is set or a layer-2 source moved).
pub(super) fn reaches(f: &Facts<'_>, prog: &dyn Program, y: &CeEntry, x: usize) -> bool {
    if let Some(set) = ce_scope::set(y.scope) {
        let w = f.locked.len() / ce_scope::SETS as usize;
        return derive::has(f.locked.get(set * w..(set + 1) * w).unwrap_or(&[]), x);
    }
    if y.scope != ce_scope::NONE {
        return f.resolve(y.scope) == Some(x);
    }
    let Some(p) = super::part_of(prog, y.routine, y.part) else {
        return false;
    };
    let src = y.src as u16 as usize;
    if p.filter.attached {
        return f.slots.get(src).and_then(|s| f.resolve(s.attached)) == Some(x);
    }
    if p.filter.self_only || p.cda {
        return src == x;
    }
    !(p.filter.other && src == x)
}

/// Mirrors `chars::dep::control::pf_reads_you` for `control_reached`.
fn pf_reads_you(pf: Option<&ProgFilter>) -> bool {
    pf.is_some_and(|f| {
        f.clauses.iter().take(usize::from(f.n)).any(|c| {
            matches!(
                c.patch,
                patch::CTRL_EQ | patch::CTRL_NE | patch::OWNER_EQ | patch::OWNER_NE
            )
        })
    })
}

/// Mirrors `chars::dep::control::pf_reads_cand_ctl` for `control_reached`.
fn pf_reads_cand_ctl(pf: Option<&ProgFilter>) -> bool {
    pf.is_some_and(|f| {
        f.clauses.iter().take(usize::from(f.n)).any(|c| {
            matches!(c.patch, patch::CTRL_EQ | patch::CTRL_NE)
                || (c.mask >> pf_sig::CTL) & 0xff != 0
        })
    })
}

/// Mirrors `chars::dep::control::reads_source_controller` for `control_reached`.
fn reads_source_controller(e: &CeEntry, p: &Part, pf: Option<&ProgFilter>) -> bool {
    e.record == NO_RECORD
        && (p.arg == Part::EFFECT_CONTROLLER
            || p.filter.ctl != Rel::Any
            || e.reserve != 0
            || pf_reads_you(pf))
}

/// Mirrors `chars::dep::control::filters_by_controller` for `control_reached`.
fn filters_by_controller(e: &CeEntry, p: &Part, pf: Option<&ProgFilter>) -> bool {
    e.scope == ce_scope::NONE && (p.filter.ctl != Rel::Any || pf_reads_cand_ctl(pf))
}

/// The widest layer-2 entry range [`control_reached`] decodes in one pass;
/// a bigger range keeps its pairwise decode.
const CONTROL_MAX: usize = 32;

/// Whether layer-2 control entries may have a CR 613.8a dependency among the
/// `n` sorted entries in `ents` (06 "Layer 2's you", #353): either a static
/// control entry that reads its source's controller has its source reached by
/// another layer-2 control entry, a controller-filtered layer-2 control entry
/// coexists with another layer-2 control entry that could change its
/// membership, or a `CONTROLS_AT_LEAST`-gated layer-2 control entry coexists
/// with another control entry of its CDA class that could move its count
/// (CR 611.3a).
#[cold]
#[inline(never)]
pub(super) fn control_reached(f: &Facts<'_>, prog: &dyn Program, ents: &[u8], n: usize) -> bool {
    let start = (0..n)
        .take_while(|&i| super::layer_at(ents, i) < layer::L2)
        .count();
    let end = start
        + (start..n)
            .take_while(|&i| super::layer_at(ents, i) == layer::L2)
            .count();
    if end - start < 2 {
        return false;
    }
    // A range too big for the fixed array keeps the pairwise decode below
    // (the engine stalls on such a board anyway: `chars::dep` holds 32).
    if end - start > CONTROL_MAX {
        return control_reached_pairwise(f, prog, ents, start, end);
    }
    let pfs = prog.has_part_filters();
    // Decode the layer-2 range once: every control entry is compared with
    // every other one, so a decode inside the test would look up each entry's
    // part once per pair (`prog.part` is a virtual call).
    let mut got: [Option<(CeEntry, Part, Option<&ProgFilter>)>; CONTROL_MAX] = [None; CONTROL_MAX];
    let mut k = 0;
    for i in start..end {
        let e = entry_from_bytes(entry_at_bytes(ents, i));
        let Some(p) = super::part_of(prog, e.routine, e.part) else {
            continue;
        };
        if p.op != Op::Control {
            continue;
        }
        let pf = (pfs && e.record == NO_RECORD)
            .then(|| prog.part_filter(e.routine, e.part))
            .flatten();
        if let Some(slot) = got.get_mut(k) {
            *slot = Some((e, p, pf));
        }
        k += 1;
    }
    for (i, item) in got.iter().take(k).enumerate() {
        let Some((ex, px, pf_x)) = *item else {
            continue;
        };
        let reads_src = reads_source_controller(&ex, &px, pf_x);
        let filters_ctl = filters_by_controller(&ex, &px, pf_x);
        // Case C (CR 611.3a): the gate's count moves with any control change,
        // whatever the control effect's scope, so one condition check stands in
        // for the reach and candidate-controller tests. It implies `reads_src`
        // (`reads_source_controller` reads any reserve).
        let gated = ex.record == NO_RECORD && ex.reserve as u8 == static_cond::CONTROLS_AT_LEAST;
        if !reads_src && !filters_ctl {
            continue;
        }
        let src = ex.src as u16 as usize;
        for (j, other) in got.iter().take(k).enumerate() {
            if j == i {
                continue;
            }
            let Some((ey, _, _)) = *other else {
                continue;
            };
            if ey.effect != ex.effect
                && (filters_ctl
                    || (gated && (ey.flags & flag::CDA) == (ex.flags & flag::CDA))
                    || reaches(f, prog, &ey, src))
            {
                return true;
            }
        }
    }
    false
}

/// [`control_reached`] for a layer-2 range wider than [`CONTROL_MAX`]: the
/// same answer, decoding each part once per pair.
#[cold]
#[inline(never)]
fn control_reached_pairwise(
    f: &Facts<'_>,
    prog: &dyn Program,
    ents: &[u8],
    start: usize,
    end: usize,
) -> bool {
    let pfs = prog.has_part_filters();
    let control = |i: usize| {
        let e = entry_from_bytes(entry_at_bytes(ents, i));
        let p = super::part_of(prog, e.routine, e.part)?;
        (p.op == Op::Control).then_some((e, p))
    };
    for i in start..end {
        let Some((ex, px)) = control(i) else {
            continue;
        };
        let pf_x = (pfs && ex.record == NO_RECORD)
            .then(|| prog.part_filter(ex.routine, ex.part))
            .flatten();
        let reads_src = reads_source_controller(&ex, &px, pf_x);
        let filters_ctl = filters_by_controller(&ex, &px, pf_x);
        // Case C (CR 611.3a): the gate's count moves with any control change,
        // whatever the control effect's scope, so one condition check stands in
        // for the reach and candidate-controller tests. It implies `reads_src`
        // (`reads_source_controller` reads any reserve).
        let gated = ex.record == NO_RECORD && ex.reserve as u8 == static_cond::CONTROLS_AT_LEAST;
        if !reads_src && !filters_ctl {
            continue;
        }
        let src = ex.src as u16 as usize;
        for j in start..end {
            if j == i {
                continue;
            }
            if let Some((ey, _)) = control(j)
                && ey.effect != ex.effect
                && (filters_ctl
                    || (gated && (ey.flags & flag::CDA) == (ex.flags & flag::CDA))
                    || reaches(f, prog, &ey, src))
            {
                return true;
            }
        }
    }
    false
}

/// Whether some layer-6 `RemoveAll` entry's scope can reach the source of
/// another layer-6 static entry of the same CDA class (CR 613.8a, 613.1f):
/// gates `head::special::ABILITY_REACHED` so games with no such pair stay on
/// the plain timestamp loop.
pub(super) fn ability_reached(f: &Facts<'_>, prog: &dyn Program, ents: &[u8], n: usize) -> bool {
    let start = (0..n)
        .take_while(|&i| super::layer_at(ents, i) < layer::L6)
        .count();
    let end = start
        + (start..n)
            .take_while(|&i| super::layer_at(ents, i) == layer::L6)
            .count();
    let decode = |i: usize| {
        let e = entry_from_bytes(entry_at_bytes(ents, i));
        let p = super::part_of(prog, e.routine, e.part)?;
        Some((e, p))
    };
    for i in start..end {
        let Some((ex, _)) = decode(i) else {
            continue;
        };
        if ex.record != NO_RECORD {
            continue;
        }
        let src = ex.src as u16 as usize;
        for j in start..end {
            if j == i {
                continue;
            }
            if let Some((ey, py)) = decode(j)
                && py.op == Op::RemoveAll
                && ey.effect != ex.effect
                && (ey.flags & flag::CDA) == (ex.flags & flag::CDA)
                && reaches(f, prog, &ey, src)
            {
                return true;
            }
        }
    }
    false
}

/// Whether some layer-7 entry's filter reads power or toughness and another
/// entry of the same sublayer (`L7A..=L7D`) and CDA class writes them (CR
/// 613.8a, 613.4): gates `head::special::PT_REACHED` so games with no such
/// pair stay on the plain timestamp loop. Two parts of one effect are no pair:
/// a multi-part effect fixes its member set once (CR 613.6), so its parts
/// never depend on each other.
#[cold]
#[inline(never)]
pub(super) fn pt_reached(prog: &dyn Program, ents: &[u8], n: usize) -> bool {
    let start = (0..n)
        .take_while(|&i| super::layer_at(ents, i) < layer::L7A)
        .count();
    let end = start
        + (start..n)
            .take_while(|&i| super::layer_at(ents, i) <= layer::L7D)
            .count();
    if end - start < 2 {
        return false;
    }
    let decode = |i: usize| {
        let e = entry_from_bytes(entry_at_bytes(ents, i));
        let p = super::part_of(prog, e.routine, e.part)?;
        Some((e, p))
    };
    for i in start..end {
        let Some((ex, px)) = decode(i) else {
            continue;
        };
        let r = crate::chars::dep_reads_pt(prog, &ex, &px);
        if r == 0 {
            continue;
        }
        for j in start..end {
            if j == i || super::layer_at(ents, j) != ex.layer {
                continue;
            }
            if let Some((ey, py)) = decode(j)
                && ey.effect != ex.effect
                && (ex.flags & flag::CDA) == (ey.flags & flag::CDA)
                && crate::chars::dep_writes_pt(py.op) & r != 0
            {
                return true;
            }
        }
    }
    false
}

/// Whether some layer-6 entry's scope filter reads a keyword that another layer-6
/// entry of a different effect and the same CDA class gives or takes
/// (CR 613.8a), and whether any layer-6 entry's scope filter reads a keyword at
/// all (`head::KEYWORD_SCOPE`, for keyword counters, CR 122.1b, 613.7c). Two
/// parts of one effect are no pair (CR 613.6).
#[cold]
#[inline(never)]
pub(super) fn keyword_reached(prog: &dyn Program, ents: &[u8], n: usize) -> (bool, bool) {
    let start = (0..n)
        .take_while(|&i| super::layer_at(ents, i) < layer::L6)
        .count();
    let end = start
        + (start..n)
            .take_while(|&i| super::layer_at(ents, i) == layer::L6)
            .count();
    if start == end {
        return (false, false);
    }
    let decode = |i: usize| {
        let e = entry_from_bytes(entry_at_bytes(ents, i));
        let p = super::part_of(prog, e.routine, e.part)?;
        Some((e, p))
    };
    let mut scope = false;
    for i in start..end {
        let Some((ex, px)) = decode(i) else {
            continue;
        };
        let read = crate::chars::dep_reads_keywords(prog, &ex, &px);
        if read == 0 {
            continue;
        }
        scope = true;
        if end - start < 2 {
            return (false, true);
        }
        for j in start..end {
            if j != i
                && let Some((ey, py)) = decode(j)
                && ey.effect != ex.effect
                && (ex.flags & flag::CDA) == (ey.flags & flag::CDA)
                && crate::chars::dep_writes_keywords(&py) & read != 0
            {
                return (true, true);
            }
        }
    }
    (false, scope)
}

/// Whether some layer-5 entry's scope filter reads colours and another layer-5
/// entry of the same CDA class writes them (CR 613.8a, 613.1e): gates
/// `head::special::COLOUR_REACHED` so games with no such pair stay on the
/// plain timestamp loop. Two parts of one effect are no pair: a multi-part
/// effect fixes its member set once (CR 613.6).
#[cold]
#[inline(never)]
pub(super) fn colour_reached(prog: &dyn Program, ents: &[u8], n: usize) -> bool {
    let start = (0..n)
        .take_while(|&i| super::layer_at(ents, i) < layer::L5)
        .count();
    let end = start
        + (start..n)
            .take_while(|&i| super::layer_at(ents, i) == layer::L5)
            .count();
    if end - start < 2 {
        return false;
    }
    let decode = |i: usize| {
        let e = entry_from_bytes(entry_at_bytes(ents, i));
        let p = super::part_of(prog, e.routine, e.part)?;
        Some((e, p))
    };
    for i in start..end {
        let Some((ex, px)) = decode(i) else {
            continue;
        };
        let r = crate::chars::dep_reads_colours(prog, &ex, &px);
        if r == 0 {
            continue;
        }
        for j in start..end {
            if j == i {
                continue;
            }
            if let Some((ey, py)) = decode(j)
                && ey.effect != ex.effect
                && (ex.flags & flag::CDA) == (ey.flags & flag::CDA)
                && crate::chars::dep_writes_colours(py.op) & r != 0
            {
                return true;
            }
        }
    }
    false
}

/// Whether some static entry's program filter reads a status-only facet of
/// the object it tests (tapped, attacking or blocking; CR 611.3a, 506.4), or
/// some counted P/T part counts untapped objects (CR 110.5, 604.3): gates
/// `head::special::STATUS_SCOPE`, so `chars` walks a slot whose status alone
/// moved only when an entry reads it. Second: whether some static entry's
/// filter reads a per-object this-turn history flag (CR 400.7, 508.6).
#[cold]
#[inline(never)]
pub(super) fn status_scoped(prog: &dyn Program, ents: &[u8], n: usize) -> (bool, bool) {
    use crate::ce::part::COUNT_UNTAPPED;
    use gx_state::event::facet;
    if !prog.has_part_filters() && !prog.has_count_status() {
        return (false, false);
    }
    (0..n).fold((false, false), |(st, hi), i| {
        let e = entry_from_bytes(entry_at_bytes(ents, i));
        let f = (e.record == NO_RECORD).then(|| prog.part_filter(e.routine, e.part));
        let f = f.flatten();
        let counts = e.record == NO_RECORD
            && prog
                .part(e.routine, e.part)
                .is_some_and(|p| p.op.is_pt_count() && p.arg & COUNT_UNTAPPED != 0);
        let reads = f.map_or(0, |f| f.self_reads);
        let history = f.is_some_and(super::history::reads_history);
        (
            st || counts || reads & (facet::TAPPED | facet::COMBAT) != 0,
            hi || history,
        )
    })
}

/// Whether an effect that sets [`status_scoped`](super::status_scoped) hangs on what is tapped, not
/// only on what attacks or blocks (CR 506.4, 611.3a). A granted static counts: its own condition or
/// filter is not looked at.
#[cold]
#[inline(never)]
pub fn tap_scoped(v: &derive::View<'_>, prog: &dyn Program) -> bool {
    use crate::ce::part::COUNT_UNTAPPED;
    let reads = |f: &ProgFilter| f.self_reads & gx_state::event::facet::TAPPED != 0;
    super::entries(v)
        .filter(|e| e.record == NO_RECORD)
        .any(|e| {
            let taps = |p: Part| {
                p.op == Op::GrantStatic || p.op.is_pt_count() && p.arg & COUNT_UNTAPPED != 0
            };
            prog.part(e.routine, e.part).is_some_and(taps)
                || prog.part_filter(e.routine, e.part).is_some_and(reads)
        })
}
