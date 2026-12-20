//! `gx-view::chars::scope::count::extra`: the tests a counted P/T part makes
//! past its type mask, relation and subtype, moved out of [`super`].
//!
//! Design: [06-layers.md](../../../../../../docs/hld/06-layers.md) ("Algorithms", counted parts).

use crate::ce::part::{
    COUNT_CMDR_MV, COUNT_KEYWORD_SHIFT, COUNT_OTHER_ATTACHED, COUNT_OTHER_SOURCE,
    COUNT_TYPES_NOT_SHIFT, COUNT_UNTAPPED,
};
use crate::chars::{ChEntry, Walk, field, keyword, sig, sig_of};
use crate::derive::Facts;
use gx_prog::count::{
    COUNT_HOST_CREATURE, EXT_ATTACHED_SOURCE, EXT_COLOURS, EXT_COLOURS_SHIFT, EXT_FLAGS,
    EXT_SUPERTYPES, EXT_TOKEN,
};
use gx_prog::filter as pf;
use gx_state::store::d06_layers::CeEntry;

/// A creature's card-type bit (02-signature bit order).
const CREATURE: u16 = 1 << 3;

/// The tests a counted P/T part makes past its type mask, relation and subtype
/// (`Op::SetPtCount`'s bits 23..32 and 48..64; CR 110.5, 611.3a, 301.5f,
/// 702, 205.2): a count of "each untapped permanent your opponents control",
/// "each other creature you control with flying" or "each noncreature,
/// nonland card in your graveyard".
#[derive(Clone, Copy, Default)]
pub(super) struct Extra {
    /// Card types the counted object must have none of (0 none).
    not_types: u16,
    /// The supertypes the counted object must have all of (0 none).
    supers: u8,
    /// Whether the counted object must be untapped (CR 110.5).
    untapped: bool,
    /// A keyword bit index + 1 the counted object must have (0 none).
    keyword: u8,
    /// The one slot the count skips: the effect's source or its host
    /// ([`COUNT_OTHER_SOURCE`], [`COUNT_OTHER_ATTACHED`]).
    skip: Option<usize>,
    /// The colour bits the counted object has any of (0 none; `ext` under
    /// `EXT_FLAGS`, CR 105.2).
    colours: u8,
    /// The counted object must be a token (CR 111.1).
    token: bool,
    /// The counted object must be attached to the effect's source (CR 301.5);
    /// the source's slot, `None` when it is gone.
    attached: Option<Option<usize>>,
    /// The counted object must be attached to a creature ([`COUNT_HOST_CREATURE`],
    /// CR 301.5, 303.4): read from the host's walked types, layer 4 done.
    host_creature: bool,
}

impl Extra {
    /// The tests `arg` names, or `None` when it names none (the count is the
    /// type mask, the relation and the subtype alone). `e` is the counted
    /// part's own entry, whose source and host the "other" bits name.
    pub(super) fn of(arg: u64, ext: u16, f: &Facts<'_>, e: &CeEntry) -> Option<Self> {
        let mut not_types = (arg >> COUNT_TYPES_NOT_SHIFT) as u16;
        // Engine point (CR 205.2): wrong, only the lowest excluded card type is excluded.
        if gx_state::mutant::on("count-negated-types-first-only") {
            not_types &= not_types.wrapping_neg();
        }
        let keyword = ((arg >> COUNT_KEYWORD_SHIFT) & 0x3F) as u8;
        let supers = (ext & EXT_SUPERTYPES) as u8;
        let untapped = arg & COUNT_UNTAPPED != 0;
        // CR 611.3a, 109.2: "other" skips the source itself; on an Aura or
        // Equipment (CR 301.5f, 303.4m) it skips the object it is attached to.
        let skip = if arg & COUNT_OTHER_SOURCE != 0 {
            f.resolve(e.src)
        } else if arg & COUNT_OTHER_ATTACHED != 0 {
            f.slots
                .get(e.src as u16 as usize)
                .and_then(|x| f.resolve(x.attached))
        } else {
            None
        };
        let (colours, token, attached) = if ext & EXT_FLAGS != 0 {
            (
                if gx_state::mutant::on("count-colour-test-ignored") {
                    0
                } else {
                    ((ext & EXT_COLOURS) >> EXT_COLOURS_SHIFT) as u8
                },
                ext & EXT_TOKEN != 0,
                (ext & EXT_ATTACHED_SOURCE != 0
                    && !gx_state::mutant::on("count-attached-test-ignored"))
                .then(|| f.resolve(e.src)),
            )
        } else {
            (0, false, None)
        };
        // Under `COUNT_CMDR_MV` bit 22 is the commanders' sum, not this test.
        let host_creature = arg & (COUNT_HOST_CREATURE | COUNT_CMDR_MV) == COUNT_HOST_CREATURE
            && !gx_state::mutant::on("count-host-test-ignored");
        let any = host_creature
            || not_types != 0
            || supers != 0
            || keyword != 0
            || untapped
            || skip.is_some()
            || colours != 0
            || token
            || attached.is_some();
        any.then_some(Self {
            not_types,
            supers,
            untapped,
            keyword,
            skip,
            colours,
            token,
            attached,
            host_creature,
        })
    }

    /// Whether slot `o`'s walked entry `w` passes these tests (CR 611.3a).
    pub(super) fn passes(&self, walk: &Walk<'_, '_>, w: &ChEntry, o: usize) -> bool {
        let f = walk.f;
        if self.skip == Some(o) {
            return false;
        }
        let s = sig_of(w);
        // The walked colours: layer 5 is done when a layer-7 count reads them
        // (CR 613.1e), and a face-down permanent has none (CR 708.2).
        if self.colours != 0 && field(s, sig::COLOURS, 8) as u8 & self.colours == 0 {
            return false;
        }
        if self.token && field(s, sig::STATUS, 16) & (1 << pf::status::TOKEN) == 0 {
            return false;
        }
        if let Some(src) = self.attached
            && (src.is_none() || f.slots.get(o).and_then(|x| f.resolve(x.attached)) != src)
        {
            return false;
        }
        // CR 301.5, 303.4: an unattached object has no host to be a creature.
        if self.host_creature
            && !f
                .slots
                .get(o)
                .and_then(|x| f.resolve(x.attached))
                .and_then(|h| walk.entry(h))
                .is_some_and(|h| field(sig_of(&h), sig::TYPES, 16) as u16 & CREATURE != 0)
        {
            return false;
        }
        if self.not_types != 0 && field(s, sig::TYPES, 16) as u16 & self.not_types != 0 {
            return false;
        }
        if self.supers != 0 && field(s, sig::SUPER, 8) as u8 & self.supers != self.supers {
            return false;
        }
        // CR 110.5: the signature's status field, bit 0 a tapped permanent.
        if self.untapped && field(s, sig::STATUS, 16) & (1 << pf::status::TAPPED) != 0 {
            return false;
        }
        self.keyword == 0 || keyword::has(w, 1u64 << (self.keyword - 1))
    }
}
