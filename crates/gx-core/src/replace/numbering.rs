//! 07's pinned entry numbering (`gx-core::replace`; 07 "Entry numbering").

use gx_state::store::ObjRef;
use gx_state::zone::status;
use gx_view::ce::part::Program;
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, Source};
use gx_view::repl_index::{self, NIL, ReplDef, ReplIndex, active_defs, skip_step};

/// Whether the current `repl_index` in `d` follows 07's pinned entry
/// numbering ("Entry numbering"): the battlefield and command-zone emblem
/// indexed slots in slot order, each slot's definitions in definition order (a Class's up to its level), the
/// steps it has players skip (614.10), the ones it was given (113.10), its counters' rules entries (122.1c, 122.1h) after them, a commander's 903.9b
/// rules entry after those (any zone but the command zone), an unearthed permanent's 702.84a rules entry after that, then
/// the live shield rows in row order, with nothing else live. A slot is indexed
/// when it is neither phased out nor face down and its `chars` entry has not
/// lost all abilities (CR 613.1f; the same test as the refresh). A `Replace` frame's sets and a
/// `ChoiceMade` action name entries by this
/// number, so it must be a function of the store alone (`chars` is one, D17);
/// the frame checks it before it reads a set back. Pull first. `prog` names
/// each slot's definitions ([`active_defs`]).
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
    let attractions = gx_view::attraction::any(prog);
    let grants = repl_index::yard_grant::collect(prog, &f, (ch.chars, copies));
    let given = repl_index::given::Given::of(prog, (ch.chars, ch.chars_spill), f.n);
    for (si, slot) in f.slots.iter().enumerate().take(f.slot_high) {
        let src = ObjRef {
            slot: si as u16,
            incarnation: slot.incarnation,
        }
        .to_u32();
        let visible =
            gx_view::emblem::functions(slot, prog, f.n) && slot.status & hidden == 0 && !lost(si);
        if visible {
            // CR 702.140e: a merged permanent's are every component's, the top's first.
            let faces = chars::ability_faces(prog, (copies, f.patches), slot, ch.chars, si);
            for ((card, face), nth) in faces.zip(0u8..) {
                let own = active_defs(prog, slot.ctl_base, (card, face))
                    .iter()
                    .copied();
                let own = own.filter(repl_index::everywhere::on_battlefield);
                let Some(next) = numbered(&idx, i, (src, nth), own) else {
                    return false;
                };
                i = next;
            }
        } else if (prog.has_repl_defs() || slot.card >= repl_index::stub::FIRST)
            && slot.zone != gx_state::zone::NONE
            && slot.status & hidden == 0
            && !lost(si)
            && let Some((card, face)) = chars::ability_face(prog, copies, slot, ch.chars, si)
        {
            // CR 113.6, 702.52a: outside the battlefield, definitions that
            // function in every zone or in the owner's graveyard.
            let own = active_defs(prog, slot.ctl_base, (card, face))
                .iter()
                .copied();
            let own = own.filter(|d| repl_index::everywhere::active_off_bf(d, slot));
            let Some(next) = numbered(&idx, i, (src, 0), own) else {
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
        let skips = skip_step::listed(prog, (copies, f.patches), (slot, ch.chars, si), visible);
        let Some(next) = numbered(&idx, i, (src, 0), skips) else {
            return false;
        };
        i = next;
        // CR 113.10, 613.1f: the replacement effects it was given.
        let given = repl_index::given::defs(given, slot, si);
        // The rules entries that follow, in this order: its shield and finality counters' (CR 122.1c,
        // 122.1h), a commander's (903.9b), its draw entry while it is in a library (121.1), an
        // Attraction card's (718.6), an
        // unearthed permanent's (702.84a) and a spell's own (702.88a, 614.1a, 702.27a).
        let rules = [
            (commanders && repl_index::commander_here(slot, f.n)).then(repl_index::commander_def),
            (commanders && repl_index::commander_drawable(slot, f.n))
                .then(repl_index::commander_draw_def),
            (attractions && repl_index::junkyard::here(prog, slot, f.n))
                .then(repl_index::junkyard::def),
            repl_index::unearth_here(&f, slot, si).then(repl_index::unearth_def),
        ];
        let rules = given
            .chain(repl_index::counter_defs(&f, slot))
            .chain(rules.into_iter().flatten())
            .chain(repl_index::rebound::own(prog, &f, slot, si));
        let Some(next) = numbered(&idx, i, (src, 0), rules) else {
            return false;
        };
        i = next;
    }
    shields_numbered(g, &idx, i)
}

/// The entry after those of `defs`, of component `nth` of the source `src`, when they stand in order from entry `i`.
fn numbered(
    idx: &ReplIndex<'_>,
    mut i: usize,
    (src, nth): (u32, u8),
    defs: impl Iterator<Item = ReplDef>,
) -> Option<usize> {
    for def in defs {
        if idx.entry(i) != repl_index::of_component(repl_index::entry_of(&def, src, NIL), nth) {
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
