//! `gx-view::chars::count`: the readers of a counted set over the committed
//! `chars` (CR 107.1a, 604.3), for a filter that compares with "the number of
//! ..." or "the greatest power among ..." (CR 601.2c, 608.2b).
//!
//! The packed `arg` is the one a counted P/T part carries
//! (`gx_compile::count`), and the meaning is the layer walk's: the phased-in
//! battlefield permanents, the cards in graveyards, or both, each matching
//! the type mask, relation, subtype and the tests past them (an "other"
//! object, untapped, a keyword, card types it must not have; CR 611.3a,
//! 110.5, 702, 205.2); or the length of a hand (CR 402.1). The walk reads
//! entries it is still building; these read the entries the view holds.
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md); module map row
//! in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{ChEntry, Facts, field, has_subtype, keyword, sig, sig_of, types};
use crate::ce::part::{
    COUNT_CMDR_MV, COUNT_HAND, COUNT_HAND_ALL, COUNT_HAND_HOST, COUNT_KEYWORD_SHIFT,
    COUNT_OTHER_ATTACHED, COUNT_OTHER_SOURCE, COUNT_TYPES_NOT_SHIFT, COUNT_UNTAPPED, COUNT_YARD,
    COUNT_YARDS, Program, zone_bit,
};
use crate::derive::{self, View};
use gx_prog::count::{
    COUNT_DISTINCT_SHIFT, COUNT_FACE_DOWN, COUNT_HOST_CREATURE, DISTINCT_COLOURS,
    DISTINCT_LAND_TYPES, EXT_ATTACHED_SOURCE, EXT_COLOURS, EXT_COLOURS_SHIFT, EXT_DISTINCT_TYPES,
    EXT_FLAGS, EXT_SUPERTYPES, EXT_TOKEN,
};

use gx_prog::filter::{atom, status};
use gx_state::zone;
use gx_state::zone::status as slot_status;

/// A creature's card-type bit (02-signature bit order).
const CREATURE: u16 = 1 << 3;

/// Whom a count is for: the objects its relation and "other" bits name.
#[derive(Clone, Copy, Debug, Default)]
pub struct Whose {
    /// The seat "you" is (CR 109.5).
    pub ctl: u8,
    /// The slot of the ability's source, skipped by a count of "other"
    /// permanents ([`COUNT_OTHER_SOURCE`], CR 611.3a).
    pub source: Option<usize>,
    /// The slot of the object the source is attached to, skipped by
    /// [`COUNT_OTHER_ATTACHED`] and whose controller's hand [`COUNT_HAND_HOST`]
    /// counts (CR 301.5f, 303.4m).
    pub attached: Option<usize>,
}

/// Characteristic `prop` (an `atom::POWER`, `TOUGHNESS` or `MANA_VALUE`) of
/// `e`: 0 for the size of a noncreature object, which has none (CR 208.3).
pub fn prop_of(e: &ChEntry, prop: u8) -> i32 {
    match prop {
        atom::POWER if types(e) & CREATURE != 0 => i32::from(e.power),
        atom::TOUGHNESS if types(e) & CREATURE != 0 => i32::from(e.toughness),
        atom::MANA_VALUE => i32::from(e.mana_value),
        _ => 0,
    }
}

/// [`prop_of`], with `None` for the power or toughness of a noncreature: it has
/// none, so no comparison with it exists (CR 208.3).
pub fn prop_if_any(e: &ChEntry, prop: u8) -> Option<i32> {
    match prop {
        atom::POWER | atom::TOUGHNESS if types(e) & CREATURE == 0 => None,
        _ => Some(prop_of(e, prop)),
    }
}

/// The number of objects the packed set `arg` names (CR 107.1a, 604.3): the
/// same objects the layer walk counts for a counted part, read from the
/// committed entries.
pub fn count(
    prog: &dyn Program,
    f: &Facts<'_>,
    v: &View<'_>,
    arg: u64,
    ext: u16,
    who: Whose,
) -> i32 {
    if arg & COUNT_HAND != 0 {
        return hand(f, v, arg, who);
    }
    if ext & EXT_DISTINCT_TYPES != 0 && arg & (COUNT_YARDS | COUNT_CMDR_MV) == 0 {
        let what = arg >> COUNT_DISTINCT_SHIFT & 0x3F;
        if matches!(what, DISTINCT_LAND_TYPES | DISTINCT_COLOURS) {
            let set = arg & !(0x3F << COUNT_DISTINCT_SHIFT);
            return distinct(prog, f, v, (what, set, ext), who);
        }
    }
    let mut n = 0;
    each(prog, f, v, (arg, ext), who, |_, _| n += 1);
    n
}

/// How many basic land types (CR 305.6: one land has several) or colours (CR 105.2) the permanents of the set
/// `(arg, ext)` have among them, as `what` asks.
#[cold]
fn distinct(
    prog: &dyn Program,
    f: &Facts<'_>,
    v: &View<'_>,
    (what, arg, ext): (u64, u64, u16),
    who: Whose,
) -> i32 {
    let mut all = 0u32;
    each(prog, f, v, (arg, ext), who, |_, w| {
        all |= values(prog, what, w)
    });
    all.count_ones() as i32
}

/// The basic land types of `w` (`what` [`DISTINCT_LAND_TYPES`]; CR 205.3i, 305.6) or its colours
/// ([`DISTINCT_COLOURS`]; CR 105.2: colourless is none), a bit each.
pub(super) fn values(prog: &dyn Program, what: u64, w: &ChEntry) -> u32 {
    if what != DISTINCT_LAND_TYPES {
        return field(sig_of(w), sig::COLOURS, 8) as u32 & 0x1F;
    }
    let basics = prog.basic_land_subtypes();
    let has = basics.iter().enumerate();
    has.filter(|&(_, &id)| has_subtype(prog, w, id))
        .fold(0, |m, (k, _)| m | 1 << k)
}

/// The greatest `prop` over the phased-in battlefield permanents the packed
/// set `arg` names; 0 for none. Cards in a graveyard or a hand are not read.
pub fn most(
    prog: &dyn Program,
    f: &Facts<'_>,
    v: &View<'_>,
    arg: u64,
    ext: u16,
    prop: u8,
    who: Whose,
) -> i32 {
    let mut best: Option<i32> = None;
    let bf = arg & !(COUNT_YARDS | COUNT_HAND);
    each(prog, f, v, (bf, ext), who, |_, e| {
        let x = prop_of(e, prop);
        best = Some(best.map_or(x, |b| b.max(x)));
    });
    best.unwrap_or(0)
}

/// CR 402.1, 800.4a: the length of the hand of seat `who.ctl`, of the
/// controller of the object the source is attached to, or of all living
/// players combined ([`COUNT_HAND_ALL`]).
fn hand(f: &Facts<'_>, v: &View<'_>, arg: u64, who: Whose) -> i32 {
    if arg & (COUNT_HAND_HOST | COUNT_HAND_ALL) == COUNT_HAND_ALL {
        let mut total = 0i32;
        for seat in 0..f.n {
            if f.left & derive::seat_bit(seat) != 0 {
                continue;
            }
            total +=
                zone::cards_in(f.order, f.zones, f.index, f.slots, zone::hand(seat), f.n) as i32;
        }
        return total;
    }
    let seat = if arg & COUNT_HAND_HOST == 0 {
        Some(who.ctl)
    } else {
        who.attached
            .and_then(|a| super::get(v, a))
            .map(|e| e.controller())
    };
    let Some(seat) = seat else {
        return 0;
    };
    zone::cards_in(
        f.order,
        f.zones,
        f.index,
        f.slots,
        zone::hand(usize::from(seat)),
        f.n,
    ) as i32
}

/// Calls `visit` with each slot and committed entry the set `(arg, ext)` names.
pub(super) fn each(
    prog: &dyn Program,
    f: &Facts<'_>,
    v: &View<'_>,
    (arg, ext): (u64, u16),
    who: Whose,
    mut visit: impl FnMut(usize, &ChEntry),
) {
    let types_any = arg as u16;
    let supers = (ext & EXT_SUPERTYPES) as u64;
    let rel = ((arg >> 16) & 3) as u8;
    let (rel, ctl) = if rel == 3 {
        let Some(h) = who
            .attached
            .and_then(|a| super::get(v, a))
            .map(|e| e.controller())
        else {
            return;
        };
        (1, h)
    } else {
        (rel, who.ctl)
    };
    // The tests under `EXT_FLAGS` or `COUNT_FACE_DOWN`: a count of ext 0 pays for none of them.
    let more = More::of(arg, ext, who);
    let subtype = (arg >> 32) as u16;
    let not_types = (arg >> COUNT_TYPES_NOT_SHIFT) as u16;
    let keyword_at = keyword_index(arg, ext);
    let skip = if arg & COUNT_OTHER_SOURCE != 0 {
        who.source
    } else if arg & COUNT_OTHER_ATTACHED != 0 {
        who.attached
    } else {
        None
    };
    // CR 301.5, 303.4: "attached to a creature", the host's walked types.
    let host_creature = arg & (COUNT_HOST_CREATURE | COUNT_CMDR_MV) == COUNT_HOST_CREATURE;
    // The tests past the type mask and relation, on a candidate's entry.
    let passes = |si: usize, w: &ChEntry| {
        let s = sig_of(w);
        skip != Some(si)
            && (subtype == 0 || has_subtype(prog, w, subtype))
            && (not_types == 0 || field(s, sig::TYPES, 16) as u16 & not_types == 0)
            // CR 110.5: the signature's status field, bit 0 a tapped permanent.
            && (arg & COUNT_UNTAPPED == 0 || field(s, sig::STATUS, 16) & (1 << status::TAPPED) == 0)
            // A count of ext 0 pays no read of the supertypes byte.
            && (supers == 0 || field(s, sig::SUPER, 8) & supers == supers)
            && (keyword_at == 0 || keyword::has(w, 1u64 << (keyword_at - 1)))
            && more.as_ref().is_none_or(|m| m.passes(f, si, s))
            && (!host_creature
                || f.slots
                    .get(si)
                    .and_then(|x| f.resolve(x.attached))
                    .and_then(|h| super::get(v, h))
                    .is_some_and(|h| field(sig_of(&h), sig::TYPES, 16) as u16 & CREATURE != 0))
    };
    let typed =
        |w: &ChEntry| types_any == 0 || field(sig_of(w), sig::TYPES, 16) as u16 & types_any != 0;
    if arg & COUNT_YARD == 0 {
        let bf = zone::segment(f.order, f.zones, f.index, zone::battlefield(f.n));
        for &si in bf {
            let si = usize::from(si);
            let Some(slot) = f.slots.get(si) else {
                continue;
            };
            if slot.status & slot_status::PHASED_OUT != 0 {
                continue;
            }
            let Some(w) = super::get(v, si) else {
                continue;
            };
            if field(sig_of(&w), sig::ZONE, 8) as u8 != zone_bit::BATTLEFIELD || !typed(&w) {
                continue;
            }
            let ok = match rel {
                1 => w.controller() == ctl,
                2 => w.controller() != ctl,
                _ => true,
            };
            if ok && passes(si, &w) {
                visit(si, &w);
            }
        }
    }
    if arg & COUNT_YARDS == 0 {
        return;
    }
    // CR 404.1, 800.4a: the cards in graveyards, whose owner is still in the game.
    for seat in 0..f.n {
        for &si in zone::segment(f.order, f.zones, f.index, zone::graveyard(seat)) {
            let si = usize::from(si);
            let Some(slot) = f.slots.get(si).filter(|s| !zone::no_card(s, f.n)) else {
                continue;
            };
            let owner = slot.owner();
            let ok = match rel {
                1 => owner == ctl,
                2 => owner != ctl,
                _ => true,
            };
            if !ok || f.left & derive::seat_bit(usize::from(owner)) != 0 {
                continue;
            }
            let Some(w) = super::get(v, si) else {
                continue;
            };
            if typed(&w) && passes(si, &w) {
                visit(si, &w);
            }
        }
    }
}

/// Whether `(arg, ext)` carries a keyword index (0 when `COUNT_FACE_DOWN` uses those bits).
fn keyword_index(arg: u64, ext: u16) -> u8 {
    let bits = ((arg >> COUNT_KEYWORD_SHIFT) & 0x3F) as u8;
    if ext & EXT_DISTINCT_TYPES != 0 && u64::from(bits) == COUNT_FACE_DOWN {
        0
    } else {
        bits
    }
}

/// The tests of a count `ext` under `EXT_FLAGS` or `COUNT_FACE_DOWN`: a colour,
/// "is a token", "attached to the effect's source" and "is face down"
/// (CR 105.2, 111.1, 301.5, 708.2).
struct More {
    /// The colour bits the counted object has any of (0 none).
    colours: u64,
    token: bool,
    /// Whether the counted object must be attached to the source.
    attached: bool,
    /// Whether the counted object must be face down (CR 708.2).
    face_down: bool,
    /// The slot of the source, `None` when it is gone.
    source: Option<usize>,
}

impl More {
    fn of(arg: u64, ext: u16, who: Whose) -> Option<Self> {
        let face_down = ext & EXT_DISTINCT_TYPES != 0
            && ((arg >> COUNT_DISTINCT_SHIFT) & 0x3F) == COUNT_FACE_DOWN;
        if ext & EXT_FLAGS == 0 && !face_down {
            return None;
        }
        let flags = ext & EXT_FLAGS != 0;
        Some(Self {
            colours: if flags {
                u64::from((ext & EXT_COLOURS) >> EXT_COLOURS_SHIFT)
            } else {
                0
            },
            token: flags && ext & EXT_TOKEN != 0,
            attached: flags && ext & EXT_ATTACHED_SOURCE != 0,
            face_down,
            source: who.source,
        })
    }

    /// Whether slot `si`, whose signature is `s`, passes.
    fn passes(&self, f: &Facts<'_>, si: usize, s: u128) -> bool {
        (self.colours == 0 || field(s, sig::COLOURS, 8) & self.colours != 0)
            && (!self.token || field(s, sig::STATUS, 16) & (1 << status::TOKEN) != 0)
            && (!self.face_down || field(s, sig::STATUS, 16) & (1 << status::FACE_DOWN) != 0)
            && (!self.attached
                || self.source.is_some_and(|src| {
                    f.slots.get(si).and_then(|x| f.resolve(x.attached)) == Some(src)
                }))
    }
}
