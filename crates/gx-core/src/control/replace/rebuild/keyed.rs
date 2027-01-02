//! The keyed applied entries of a `Replace` frame across a departure (07
//! "Entry numbering", CR 614.5): each entry's key, its place among equal
//! entries of its source, and the old-to-new translation of entry numbers.
//! Split from [`super`] (`rebuild.rs`), which reads the frame and drops rows.

use gx_state::event::EmitStore;
use gx_state::store::ObjRef;
use gx_state::store::d07_replacement::ReplEntry;
use gx_view::derive::{Buffer, DeriveError, PullCx, Source};
use gx_view::repl_index::{self, Bits};

/// Keyed applied entries of the open `Replace` frame, in ascending old-index
/// order (and therefore monotonic in [`group_of`]).
pub(in crate::control::replace) struct Entries {
    pub(super) old: [u16; repl_index::MAX_E],
    key: [u128; repl_index::MAX_E],
    len: usize,
}

impl Entries {
    pub(in crate::control::replace) const EMPTY: Self = Self {
        old: [0; repl_index::MAX_E],
        key: [0; repl_index::MAX_E],
        len: 0,
    };

    pub(in crate::control::replace) const fn len(&self) -> usize {
        self.len
    }

    /// The key of entry `i` of them.
    pub(in crate::control::replace) fn key(&self, i: usize) -> u128 {
        self.key.get(i).copied().unwrap_or(0)
    }

    pub(in crate::control::replace) fn push(&mut self, old: u16, key: u128) {
        if let (Some(o), Some(k)) = (self.old.get_mut(self.len), self.key.get_mut(self.len)) {
            *o = old;
            *k = key;
            self.len += 1;
        }
    }
}

/// Keys every live entry named in `applied_union` in ascending entry order,
/// using [`PlaceTracker`] so no backwards scan is needed.
pub(super) fn collect_entries<G: EmitStore + Source + ?Sized>(
    (g, d, pcx): (&G, &mut G::Derived, &mut PullCx<'_>),
    applied_union: &Bits,
) -> Result<Entries, DeriveError>
where
    G::Derived: Buffer,
{
    if repl_index::is_empty(applied_union) {
        return Ok(Entries::EMPTY);
    }
    let idx = repl_index::pull(g, d, &pcx.prog, &mut pcx.work)?;
    Ok(collect(&idx, applied_union))
}

/// [`collect_entries`] from an index that is current.
pub(in crate::control::replace) fn collect(
    idx: &repl_index::ReplIndex<'_>,
    applied_union: &Bits,
) -> Entries {
    let mut entries = Entries::EMPTY;
    let live_all = idx.live();
    let mut want = *applied_union;
    for (w, l) in want.iter_mut().zip(live_all.iter()) {
        *w &= *l;
    }
    if repl_index::is_empty(&want) {
        return entries;
    }
    let mut tracker = PlaceTracker::new();
    let mut m = live_all;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        let e = idx.entry(i);
        let key = tracker.next_entry(idx, i, &e, &live_all);
        if repl_index::has(&want, i) {
            repl_index::remove(&mut want, i);
            entries.push(i as u16, key);
            if repl_index::is_empty(&want) {
                break;
            }
        }
    }
    entries
}

/// Incremental `place` counter for an ascending walk over `repl_index`
/// entries: tracks the current `(source, shield)` run and resets whenever
/// `(source, shield)` changes (07 "Entry numbering": a source's entries are
/// consecutive). Equal identities of one source pair off in order; a departure
/// that adds or removes another entry of the source moves no key (CR 614.5).
struct PlaceTracker {
    run_ss: Option<u64>,
    run_start: usize,
    last_id: u128,
    streak: u16,
    uniform: bool,
}

impl PlaceTracker {
    const fn new() -> Self {
        Self {
            run_ss: None,
            run_start: 0,
            last_id: 0,
            streak: 0,
            uniform: true,
        }
    }

    /// Key of live entry `j` (`e == idx.entry(j)`), given every earlier live
    /// entry of the same `(source, shield)` was already passed in ascending
    /// order.
    fn next_entry(
        &mut self,
        idx: &repl_index::ReplIndex<'_>,
        j: usize,
        e: &ReplEntry,
        live: &Bits,
    ) -> u128 {
        self.next_with(j, e, |r| repl_index::has(live, r).then(|| idx.entry(r)))
    }

    fn next_with(
        &mut self,
        j: usize,
        e: &ReplEntry,
        mut entry_at: impl FnMut(usize) -> Option<ReplEntry>,
    ) -> u128 {
        let me = ident(e);
        let ss = (me >> SOURCE_SHIELD) as u64;
        let place = if self.run_ss != Some(ss) {
            self.run_ss = Some(ss);
            self.run_start = j;
            self.last_id = me;
            self.streak = 1;
            self.uniform = true;
            0
        } else if self.uniform && me == self.last_id {
            let p = self.streak;
            self.streak = self.streak.saturating_add(1);
            p
        } else if self.uniform {
            self.uniform = false;
            self.last_id = me;
            0
        } else {
            (self.run_start..j)
                .filter(|&r| entry_at(r).is_some_and(|o| ident(&o) == me))
                .count() as u16
        };
        // At most `MAX_E` entries: the place fits its `PLACE` bits.
        me | u128::from(place)
    }
}

/// Bits of a key below its identity: the place among equal identities.
const PLACE: u32 = 16;
const _: () = assert!(repl_index::MAX_E < 1 << PLACE);

/// Bit of a key where its source and shield row start.
const SOURCE_SHIELD: u32 = 80;

/// What entry `e` is, above the [`PLACE`] bits: its source (bits 96..128)
/// and shield row (80..96), routine (64..80), event kind (56..64),
/// qualifier (48..56) and its class and flags byte (40..48; the flags carry
/// the 903.9b `RULES` marker).
fn ident(e: &ReplEntry) -> u128 {
    u128::from(e.source) << 96
        | u128::from(e.shield) << SOURCE_SHIELD
        | u128::from(e.routine) << 64
        | u128::from(e.kind) << 56
        | u128::from(e.qualifier) << 48
        | u128::from(e.class() | e.flags() << 3) << 40
}

/// Monotonic group coordinate of a `repl_index` entry (07 "Entry numbering"):
/// slot entries (`0`, ascending slot) precede shield entries (`1`, ascending
/// shield row).
fn group_of(source: u32, shield: u16) -> (u8, u16) {
    if shield == repl_index::NIL {
        (0, ObjRef::from_u32(source).slot)
    } else {
        (1, shield)
    }
}

/// [`group_of`] decoded from a packed entry key.
fn group_of_key(key: u128) -> (u8, u16) {
    group_of((key >> 96) as u32, (key >> SOURCE_SHIELD) as u16)
}

/// Records `to[old] = j` if `key` appears among `entries[k..]` in group `g`.
fn match_in_group(
    entries: &Entries,
    k: usize,
    g: (u8, u16),
    key: u128,
    j: usize,
    to: &mut [u16; repl_index::MAX_E],
) {
    for (&old, &ek) in entries
        .old
        .iter()
        .zip(entries.key.iter())
        .take(entries.len)
        .skip(k)
    {
        if group_of_key(ek) != g {
            break;
        }
        if ek == key {
            if let Some(t) = to.get_mut(usize::from(old)) {
                *t = j as u16;
            }
            break;
        }
    }
}

/// One merge walk over the post-departure live entries and the pre-departure
/// keyed entries (both ascending in [`group_of`] order), computing `place`
/// incrementally with [`PlaceTracker`].
pub(in crate::control::replace) fn match_live(
    idx: &repl_index::ReplIndex<'_>,
    entries: &Entries,
) -> [u16; repl_index::MAX_E] {
    let mut to = [u16::MAX; repl_index::MAX_E];
    let live_all = idx.live();
    let mut live = live_all;
    let mut tracker = PlaceTracker::new();
    let mut k = 0;
    while let Some(j) = repl_index::first(&live) {
        repl_index::remove(&mut live, j);
        let e = idx.entry(j);
        let g = group_of(e.source, e.shield);
        while k < entries.len && entries.key.get(k).is_some_and(|&key| group_of_key(key) < g) {
            k += 1;
        }
        let Some(&first_key) = entries.key.get(k).filter(|_| k < entries.len) else {
            break;
        };
        if group_of_key(first_key) > g {
            continue;
        }
        let key = tracker.next_entry(idx, j, &e, &live_all);
        match_in_group(entries, k, g, key, j, &mut to);
    }
    to
}

/// Builds the old-to-new `repl_index` entry translation table for `entries`
/// against the index as it stands now (`u16::MAX` means the source left).
pub(in crate::control::replace) fn build_translation<G: EmitStore + Source + ?Sized>(
    (g, d, pcx): (&G, &mut G::Derived, &mut PullCx<'_>),
    entries: &Entries,
) -> Result<[u16; repl_index::MAX_E], DeriveError>
where
    G::Derived: Buffer,
{
    if entries.len == 0 {
        return Ok([u16::MAX; repl_index::MAX_E]);
    }
    let idx = repl_index::pull(g, d, &pcx.prog, &mut pcx.work)?;
    Ok(match_live(&idx, entries))
}

/// The effects that were applied to rows which wait while others of their batch are written, by key:
/// what is written may add an entry to the index or take one from it, and number the others anew.
pub(crate) struct Waiting(Entries);

impl Waiting {
    /// Before the write. `None` when nothing was applied to `rows`.
    pub(crate) fn of<G: EmitStore + Source + ?Sized>(
        at: (&G, &mut G::Derived, &mut PullCx<'_>),
        applied: &[Bits],
    ) -> Result<Option<Self>, DeriveError>
    where
        G::Derived: Buffer,
    {
        let mut all = repl_index::EMPTY;
        for a in applied {
            for (u, w) in all.iter_mut().zip(a) {
                *u |= *w;
            }
        }
        // Engine point (CR 614.5): wrong, the sets keep the numbers of before the write.
        if repl_index::is_empty(&all) || gx_state::mutant::on("waiting-draw-keeps-old-numbers") {
            return Ok(None);
        }
        collect_entries(at, &all).map(|e| Some(Self(e)))
    }

    /// After the write: moves the sets to the numbers of now (CR 614.5).
    pub(crate) fn renumber<G: EmitStore + Source + ?Sized>(
        &self,
        at: (&G, &mut G::Derived, &mut PullCx<'_>),
        applied: &mut [Bits],
    ) -> Result<(), DeriveError>
    where
        G::Derived: Buffer,
    {
        let to = build_translation(at, &self.0)?;
        for a in applied {
            *a = remap_set(*a, &to);
        }
        Ok(())
    }
}

/// Remaps one applied set through `to`; entries mapped to `u16::MAX` drop.
pub(in crate::control::replace) fn remap_set(set: Bits, to: &[u16; repl_index::MAX_E]) -> Bits {
    let mut m = set;
    let mut out = repl_index::EMPTY;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        if let Some(&j) = to.get(i).filter(|&&j| j != u16::MAX) {
            repl_index::insert(&mut out, usize::from(j));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(slot: u16, inc: u16, shield: u16, routine: u16) -> ReplEntry {
        ReplEntry {
            source: ObjRef {
                slot,
                incarnation: inc,
            }
            .to_u32(),
            routine,
            affected_filter: 0,
            source_filter: 0,
            kind: 1,
            qualifier: 0,
            bits_class: 0,
            reserve: 0,
            shield,
        }
    }

    #[test]
    fn place_tracker_matches_duplicates_and_resets_across_sources() {
        let list = [
            mk(3, 2, repl_index::NIL, 10),
            mk(3, 2, repl_index::NIL, 20),
            mk(3, 2, repl_index::NIL, 10),
            mk(3, 2, repl_index::NIL, 20),
            mk(5, 1, repl_index::NIL, 10),
            mk(5, 1, repl_index::NIL, 10),
            mk(1, 1, 0, 99),
            mk(1, 1, 1, 99),
        ];
        let mut t = PlaceTracker::new();
        let places: [u16; 8] = core::array::from_fn(|j| {
            let k = t.next_with(j, &list[j], |r| list.get(r).copied());
            (k & 0xFFFF) as u16
        });
        assert_eq!(places, [0, 0, 1, 1, 0, 1, 0, 0]);
        assert!(group_of_key(ident(&list[0])) < group_of_key(ident(&list[4])));
        assert!(group_of_key(ident(&list[4])) < group_of_key(ident(&list[6])));
        assert!(group_of_key(ident(&list[6])) < group_of_key(ident(&list[7])));
    }
}
