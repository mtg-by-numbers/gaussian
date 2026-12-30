//! `gx-view::chars::scope::entries`: what a scope test reads of the member it
//! tests beyond its entry: its counters and its attachments (CR 122.1, 700.9, 611.3a).

use crate::chars::abilities::{self, Given};
use crate::chars::{ChEntry, entry_at};
use crate::derive::{Facts, Program};
use gx_prog::filter::{self as pf, Candidate};
use gx_state::store::d01_store_identity_zones::Slot;

/// Where a scope test reads the entry of another slot (an attachment): the
/// walk's own entries as it stands, or the committed `chars` bytes.
#[derive(Clone, Copy)]
pub(in crate::chars) enum Entries<'a> {
    /// The walk's own entries for slots in R, committed `chars` bytes outside R; R; the grants the
    /// walk recorded.
    Walk(&'a [ChEntry], &'a [u8], &'a [u32], &'a [u32]),
    /// The committed `chars` bytes, and their pool of grants.
    Committed(&'a [u8], &'a [u8]),
}

impl Entries<'_> {
    pub(super) fn get(&self, x: usize) -> Option<ChEntry> {
        match self {
            Entries::Walk(w, c, r, _) => {
                if crate::derive::has(r, x) {
                    w.get(x).copied()
                } else {
                    (x < w.len()).then(|| entry_at(c, x))
                }
            }
            Entries::Committed(b, _) => Some(entry_at(b, x)),
        }
    }

    /// The name of the static's source `src` as the layers stand, else its
    /// printed face name when the entry holds none, and `0` when the source is
    /// gone (CR 201.2a, 201.5, 611.3a): what a self-name atom tests against.
    pub(in crate::chars) fn source_name(
        &self,
        (facts, prog): (&Facts<'_>, &dyn Program),
        src: u32,
    ) -> u32 {
        let Some(si) = facts.resolve(src) else {
            return 0;
        };
        let name = self.get(si).map_or(0, |e| e.name);
        if name != 0 {
            return name;
        }
        facts
            .slots
            .get(si)
            .map_or(0, |sl| prog.face(sl.card, sl.face).name)
    }

    /// Fills `c` for the member in slot `o` (`slot`, entry `w`) from what `f`
    /// reads: its counters, which its `COUNTERS` slot input re-walks it on
    /// (CR 122.1, FILT-14), and its attachments as the layers stand, which
    /// `ce::head::special::WORN_SCOPE` re-walks it on (CR 700.9, 611.3a).
    pub(in crate::chars) fn fill(
        &self,
        c: &mut Candidate,
        f: &pf::Filter,
        (facts, prog): (&Facts<'_>, &dyn Program),
        (slot, o, w, you): (&Slot, usize, &ChEntry, u8),
    ) {
        if !gx_state::mutant::on("static-scope-counters-unread") {
            crate::chars::fill_counters(c, f, facts.counter_spill, Some(slot));
        }
        let given = match *self {
            Entries::Walk(_, _, _, grants) => Given::Walk(grants, o),
            Entries::Committed(_, spill) => Given::Pool(spill),
        };
        abilities::fill(c, f, prog, w, (given, facts.patches));
        // CR 716.1, 702.14a: the families of a card in exile, the words of anything.
        if f.reads_printed() {
            crate::chars::subtype::fill_families(c, f, (given, facts.patches), prog, w);
        }
        crate::chars::fill_worn_walk(
            c,
            f,
            (&|x| self.get(x), prog),
            (facts.slots, facts.counter_spill),
            (o, w, you),
        );
    }
}
