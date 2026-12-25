//! 07's pinned entry numbering (`gx-core::replace`; 07 "Entry numbering").

use gx_state::store::ObjRef;
use gx_state::zone::status;
use gx_view::ce::part::Program;
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, Source};
use gx_view::repl_index::{self, NIL, ReplDef, ReplIndex, defs, skip_step};

/// Whether the current `repl_index` in `d` follows 07's pinned entry
/// numbering ("Entry numbering"): the battlefield and command-zone emblem
/// indexed slots in slot order, each slot's definitions in definition order, the
/// steps it has players skip (614.10), its counters' rules entries (122.1c, 122.1h) after them, a commander's 903.9b
/// rules entry after those (any zone but the command zone), an unearthed permanent's 702.84a rules entry after that, then
/// the live shield rows in row order, with nothing else live. A slot is indexed
/// when it is neither phased out nor face down and its `chars` entry has not
/// lost all abilities (CR 613.1f; the same test as the refresh). A `Replace` frame's sets and a
/// `ChoiceMade` action name entries by this
/// number, so it must be a function of the store alone (`chars` is one, D17);
/// the frame checks it before it reads a set back. Pull first. `prog` names
/// each slot's definitions ([`defs`]).
pub fn numbering_ok<G: Source + ?Sized, D: Buffer + ?Sized>(
    g: &G,
    d: &D,
    prog: &dyn Program,
) -> bool {
    let Ok(idx) = repl_index::read(d) else {
        return false;
    };
    let ch = d.view();
    let f = g.facts();
    let copies = chars::copies(ch.ce_orders);
    let hidden = status::PHASED_OUT | status::FACE_DOWN;
    let lost = |si: usize| chars::get(&ch, si).is_some_and(|e| e.flags & ch_flag::LOST_ALL != 0);
    let mut i = 0;
    // Slots from the high-water mark on were never used (no entry, no
    // commander), and 903.9b is tested only in a game that can hold a
    // commander, as the refresh does (W5-8, W6-8).
    let commanders = repl_index::commander::game_has(&f);
    let grants = repl_index::yard_grant::collect(prog, &f, (ch.chars, copies));
    for (si, slot) in f.slots.iter().enumerate().take(f.slot_high) {
        let src = ObjRef {
            slot: si as u16,
            incarnation: slot.incarnation,
        }
        .to_u32();
        let visible =
            gx_view::emblem::functions(slot, prog, f.n) && slot.status & hidden == 0 && !lost(si);
        if visible && let Some((card, face)) = chars::ability_face(prog, copies, slot, ch.chars, si)
        {
            let own = defs(prog, card, face).iter().copied();
            let own = own.filter(repl_index::everywhere::on_battlefield);
            let Some(next) = numbered(&idx, i, src, own) else {
                return false;
            };
            i = next;
        } else if (prog.has_repl_defs() || slot.card >= repl_index::stub::FIRST)
            && slot.zone != gx_state::zone::NONE
            && slot.status & hidden == 0
            && !lost(si)
            && let Some((card, face)) = chars::ability_face(prog, copies, slot, ch.chars, si)
        {
            // CR 113.6, 702.52a: outside the battlefield, definitions that
            // function in every zone or in the owner's graveyard.
            let own = defs(prog, card, face).iter().copied();
            let own = own.filter(|d| repl_index::everywhere::active_off_bf(d, slot));
            let Some(next) = numbered(&idx, i, src, own) else {
                return false;
            };
            i = next;
        }
        // CR 702.52a, 113.10: dredge granted to land cards in their owner's graveyard.
        if let Some(def) = repl_index::yard_grant::def_for(&grants, ch.chars, si, slot) {
            if idx.entry(i) != repl_index::entry_of(&def, src, NIL) {
                return false;
            }
            i += 1;
        }
        // CR 614.10: the steps its abilities have players skip.
        let skips = skip_step::listed(prog, (copies, f.piles), (slot, ch.chars, si), visible);
        let Some(next) = numbered(&idx, i, src, skips) else {
            return false;
        };
        i = next;
        // CR 122.1c, 122.1h: its shield and finality counters' rules entries follow.
        let rules = repl_index::counter_defs(&f, slot);
        let Some(next) = numbered(&idx, i, src, rules) else {
            return false;
        };
        i = next;
        // A commander's 903.9b rules entry follows its slot's own entries.
        if commanders && repl_index::commander_here(slot, f.n) {
            if idx.entry(i) != repl_index::entry_of(&repl_index::commander_def(), src, NIL) {
                return false;
            }
            i += 1;
        }
        // Its draw entry, while it is in a library (CR 121.1).
        if commanders && repl_index::commander_drawable(slot, f.n) {
            if idx.entry(i) != repl_index::entry_of(&repl_index::commander_draw_def(), src, NIL) {
                return false;
            }
            i += 1;
        }
        // An unearthed permanent's 702.84a rules entry follows.
        if repl_index::unearth_here(&f, slot, si) {
            if idx.entry(i) != repl_index::entry_of(&repl_index::unearth_def(), src, NIL) {
                return false;
            }
            i += 1;
        }
        // A rebound spell's 702.88a rules entry follows.
        if repl_index::rebound::here(prog, &f, slot, si) {
            if idx.entry(i) != repl_index::entry_of(&repl_index::rebound::def(), src, NIL) {
                return false;
            }
            i += 1;
        }
    }
    shields_numbered(g, &idx, i)
}

/// The entry after those of `defs`, sourced by `src`, when they stand in order from entry `i`.
fn numbered(
    idx: &ReplIndex<'_>,
    mut i: usize,
    src: u32,
    defs: impl Iterator<Item = ReplDef>,
) -> Option<usize> {
    for def in defs {
        if idx.entry(i) != repl_index::entry_of(&def, src, NIL) {
            return None;
        }
        i += 1;
    }
    Some(i)
}

/// The shield part of [`numbering_ok`] from entry `first`.
fn shields_numbered<G: Source + ?Sized>(g: &G, idx: &ReplIndex<'_>, first: usize) -> bool {
    let f = g.facts();
    let mut i = first;
    for (row, sh) in f.shields.iter().enumerate() {
        let free = f
            .shields_free
            .get(row / 32)
            .is_none_or(|w| w & (1 << (row % 32)) != 0);
        if free || sh.remaining == 0 {
            continue;
        }
        let e = idx.entry(i);
        if e.source != sh.recipient || usize::from(e.shield) != row {
            return false;
        }
        i += 1;
    }
    repl_index::count(&idx.live()) as usize == i
}
