//! `gx-core::chosen`: the creature type or colour an entering permanent's
//! controller chose for it (CR 614.1c, 614.12, 607.2, 205.3m, 105.1).
//!
//! "As this enters, choose a creature type" is a replacement effect that
//! applies before the permanent enters (614.1c, 614.12), so the choice
//! exists from the moment it is on the battlefield; the abilities that read
//! "the chosen type" are linked to it (607.2). The choice is posed while the
//! move is proposed (`crate::act::entering`, `crate::control::replace`'s
//! entry stage) and written as one links-pool row naming the object the move
//! makes, beside the exert mark (`crate::control::combat::require::EXERT_LINK`):
//! link [`CHOSEN_TYPE_LINK`] holding the subtype id, or [`CHOSEN_COLOUR_LINK`]
//! holding the colour index (`colour::WHITE` to `colour::GREEN`).
//!
//! The row names the object, so it goes with it: a new object is a new
//! permanent with no choice (CR 400.7), and the links sweep frees the row
//! when the object leaves. The reserved ids are ARCH1-b's; after M1 the
//! chosen colour moves to the facts word (D-ARCH1) while the chosen type
//! stays a link (16 bits).
//!
//! Cost: [`chosen_type`], [`chosen_colour`] and [`chosen_word`] return `None`
//! in O(1) when no link row is live, else one pass over the live rows.

use gx_state::event::EmitStore;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;

/// `LinkSet` link id on an entering permanent holding its chosen creature
/// type (a subtype id; CR 614.1c, 205.3m), from the engine mark registry.
pub use crate::marks::link::CHOSEN_TYPE as CHOSEN_TYPE_LINK;

/// `LinkSet` link id on an entering permanent holding its chosen colour (an
/// index W U B R G; CR 614.1c, 105.1), from the engine mark registry.
pub use crate::marks::link::CHOSEN_COLOUR as CHOSEN_COLOUR_LINK;

/// `LinkSet` link id on an entering permanent holding the index of the word
/// its controller chose for it (0 first; CR 614.1c, 614.12b, 607.2f), from the
/// engine mark registry.
pub use crate::marks::link::CHOSEN_WORD as CHOSEN_WORD_LINK;

/// `LinkSet` link id on an entering permanent holding the index of the size
/// its controller chose for it (0 first; CR 208.2b, 614.12a), from the engine
/// mark registry.
pub use crate::marks::link::CHOSEN_SIZE as CHOSEN_SIZE_LINK;

/// `LinkSet` link id on an entering permanent with riot holding the index its
/// controller chose (0 the +1/+1 counter, 1 haste; CR 702.136a), from the
/// engine mark registry.
pub use crate::marks::link::RIOT as RIOT_LINK;

/// `LinkSet` link id on a reveal land holding the index its controller chose
/// (0 reveal a card, 1 enter tapped; CR 701.20a, 118.12), from the engine mark
/// registry.
pub use crate::marks::link::REVEAL as REVEAL_LINK;

/// `LinkSet` link id of a staged "may enter as a copy" choice (CR 614.1c, 707.2), from the registry.
pub use crate::marks::link::ENTRY_COPY as ENTRY_COPY_LINK;

/// The reveal-land answer that declines the reveal: it enters tapped.
pub const REVEAL_DECLINE: u16 = 1;

/// `LinkSet` link id on an entering permanent with unleash holding the index
/// its controller chose (0 the +1/+1 counter, 1 none; CR 702.98a), from the
/// engine mark registry.
pub use crate::marks::link::UNLEASH as UNLEASH_LINK;

/// `LinkSet` link id on an entering permanent with devour holding the number of
/// creatures it devoured (CR 702.82a, 702.82b), from the engine mark registry.
pub use crate::marks::link::DEVOUR as DEVOUR_LINK;

/// `LinkSet` link id of a staged amplify pick of cards to reveal (CR 702.38a),
/// from the engine mark registry.
pub use crate::marks::link::AMPLIFY as AMPLIFY_LINK;

/// `LinkSet` link id on an entering permanent with tribute (CR 702.104a,
/// 702.104b), from the engine mark registry.
pub use crate::marks::link::TRIBUTE as TRIBUTE_LINK;

/// The tribute mark's value once its opponent answered: they did not have the
/// permanent enter with the counters (CR 702.104b).
pub const TRIBUTE_UNPAID: u16 = 0;

/// The tribute mark's value once its opponent answered: they did.
pub const TRIBUTE_PAID: u16 = 1;

/// The tribute mark's value while its opponent has not answered yet: this plus
/// the seat that is asked, in the low byte (a staged mark is
/// [`MARK_PENDING`] before an opponent is chosen).
pub const TRIBUTE_ASKING: u16 = 0x100;

/// The unleash answer that declines the counter (CR 702.98a).
pub const UNLEASH_DECLINED: u16 = 1;

/// A bit of the unleash mark's value: every instance behind the mark is a
/// granted one. A granted unleash's bar on blocking is read from the granter's
/// static as it applies now (CR 611.3a, 613.1f), so this mark alone never bars.
pub const UNLEASH_GRANTED: u16 = 0x4000;

/// The riot answer that gives haste instead of the counter (CR 702.136a).
pub const RIOT_HASTE: u16 = 1;

/// How many sizes an entering permanent's size choice offers (CR 208.2b):
/// two, the first at index 0.
pub const SIZE_COUNT: u8 = 2;

/// How many words an entering permanent's choice offers: the front lowers only
/// a two-word choice (CR 607.2f; `gx_ir::enter::Choose::Word`), so the engine
/// offers exactly two, `0` first.
pub const WORD_COUNT: u8 = 2;

/// The value a staged mark row holds until the controller answers: no stage
/// after the answer reads it, and no subtype id or colour is past
/// [`MARK_NONE`].
pub const MARK_PENDING: u16 = 0xFFFF;

/// A value past every subtype id and colour: the mark of a choice that was
/// never made (its controller left the game, CR 800.4a), which
/// [`chosen_type`] and [`chosen_colour`] read as no choice.
pub const MARK_NONE: u16 = 0xFFFE;

/// The five colours, in the order a colour choice lists them (CR 105.1).
pub mod colour {
    /// White (CR 105.1).
    pub const WHITE: u8 = 0;
    /// Blue.
    pub const BLUE: u8 = 1;
    /// Black.
    pub const BLACK: u8 = 2;
    /// Red.
    pub const RED: u8 = 3;
    /// Green.
    pub const GREEN: u8 = 4;
    /// How many colours a colour choice offers.
    pub const COUNT: u8 = 5;

    /// The colour word of index `i` (`W U B R G`), for a report.
    pub const fn word(i: u8) -> Option<char> {
        Some(match i {
            WHITE => 'W',
            BLUE => 'U',
            BLACK => 'B',
            RED => 'R',
            GREEN => 'G',
            _ => return None,
        })
    }

    /// The colour index of the word `w` (`W U B R G`).
    pub fn index(w: &str) -> Option<u8> {
        Some(match w {
            "W" => WHITE,
            "U" => BLUE,
            "B" => BLACK,
            "R" => RED,
            "G" => GREEN,
            _ => return None,
        })
    }
}

/// The object in `slot` (`usize`) is an `ObjRef` of its slot and current
/// incarnation (CR 400.7: the mark of the object that is there now).
fn obj_of<G: EmitStore + ?Sized>(g: &mut G, slot: usize) -> Option<u32> {
    let r = g.regions();
    r.slots.get(slot).map(|s| {
        ObjRef {
            slot: slot as u16,
            incarnation: s.incarnation,
        }
        .to_u32()
    })
}

/// The value of the live link row of `obj` with `link` in the links pool
/// slices `links`/`links_free`, if it has one.
fn mark(links: &[LinkedAbilityRecord], links_free: &[u32], obj: u32, link: u16) -> Option<u16> {
    if crate::control::step::none_used(links_free, links.len()) {
        return None;
    }
    crate::marks::used_rows(links_free, links.len())
        .filter_map(|i| links.get(i))
        .find(|rec| rec.owner == obj && rec.link == link)
        .map(|rec| rec.value)
}

/// Whether a copy effect has given the permanent in `slot` other abilities
/// than it chose with as it entered: a colour or type its abilities name is
/// then undefined (CR 607.5a). Caller pulled `ViewId::Chars` into `v`.
pub(crate) fn copied_over<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    v: &gx_view::derive::View<'_>,
    slot: usize,
) -> bool {
    // Wrong engine (point `chosen-read-through-a-copy`): the choice is read.
    !gx_state::mutant::on("chosen-read-through-a-copy")
        && gx_view::chars::copies(v.ce_orders)
        && other_values(g, prog, v, slot)
}

/// The body of [`copied_over`], reached only with a copy effect.
fn other_values<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    v: &gx_view::derive::View<'_>,
    slot: usize,
) -> bool {
    let r = g.regions();
    let Some(s) = r.slots.get(slot) else {
        return false;
    };
    let obj = ObjRef {
        slot: slot as u16,
        incarnation: s.incarnation,
    }
    .to_u32();
    gx_view::chars::copied_over(
        prog,
        v.ce_orders,
        (r.ce, r.ce_free),
        (s, obj),
        v.chars,
        slot,
    )
}

/// The creature type the permanent in `slot` had chosen as it entered
/// (a subtype id; CR 614.1c, 614.12, 205.3m), or `None` when it chose none.
pub fn chosen_type<G: EmitStore + ?Sized>(g: &mut G, slot: usize) -> Option<u16> {
    let obj = obj_of(g, slot)?;
    Some(marks(g, obj).ty).filter(|&t| t != 0)
}

/// The colour the permanent in `slot` had chosen as it entered (a
/// [`colour`] index; CR 614.1c, 614.12, 105.1), or `None` when it chose none.
pub fn chosen_colour<G: EmitStore + ?Sized>(g: &mut G, slot: usize) -> Option<u8> {
    let obj = obj_of(g, slot)?;
    let r = g.regions();
    mark(r.links, r.links_free, obj, CHOSEN_COLOUR_LINK)
        .filter(|&v| v < MARK_NONE)
        .and_then(|v| u8::try_from(v).ok())
        .filter(|&v| v < colour::COUNT)
}

/// The word the permanent in `slot` had chosen as it entered, as the index of
/// its option (CR 614.1c, 614.12b, 607.2f), or `None` when it chose none. The
/// abilities anchored to a word read it (CR 607.2m): one of theirs functions
/// only while the mark is its own word (`gx_prog::spell::cond::CHOSEN_WORD`).
pub fn chosen_word<G: EmitStore + ?Sized>(g: &mut G, slot: usize) -> Option<u8> {
    let obj = obj_of(g, slot)?;
    let r = g.regions();
    let v = mark(r.links, r.links_free, obj, CHOSEN_WORD_LINK)?;
    u8::try_from(v).ok().filter(|&i| i < WORD_COUNT)
}

/// Whether the permanent in `slot` entered with unleash of its own (CR 702.98a) and has a
/// +1/+1 counter on it now: it can't block ("as long as it has a +1/+1
/// counter", so the counter is read live, not what its controller chose).
/// O(1) with no link row live.
pub fn unleash_bars_block<G: EmitStore + ?Sized>(g: &mut G, slot: usize) -> bool {
    let Some(obj) = obj_of(g, slot) else {
        return false;
    };
    if gx_state::mutant::on("unleash-can-block") {
        return false;
    }
    let r = g.regions();
    mark(r.links, r.links_free, obj, UNLEASH_LINK).is_some_and(|v| {
        v < MARK_NONE
            && (v & UNLEASH_GRANTED == 0 || gx_state::mutant::on("granted-unleash-mark-bars"))
    }) && (crate::exec::counters::counters_on(g, slot, gx_view::sba_cand::counter::PLUS_ONE) > 0
        || gx_state::mutant::on("unleash-blocks-without-counter"))
}

/// Whether the permanent `obj` (an `ObjRef::to_u32`) entered with tribute and
/// the opponent chosen as it entered did not have it enter with the counters
/// (CR 702.104a, 702.104b): "if tribute wasn't paid". A permanent with no
/// tribute mark never did.
pub fn tribute_unpaid<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> bool {
    let r = g.regions();
    let unpaid = mark(r.links, r.links_free, obj, TRIBUTE_LINK) == Some(TRIBUTE_UNPAID);
    // Engine point (CR 702.104b): the test reads backwards.
    unpaid != gx_state::mutant::on("tribute-cond-inverted")
}

/// The chapter number the Saga `obj` (an `ObjRef::to_u32`) chose as it entered
/// with read ahead (CR 702.155b, 715.3b), `None` when it has no live mark: it
/// has no read ahead, or the turn it entered is over (the mark is per-turn).
pub(crate) fn read_ahead_of(
    links: &[LinkedAbilityRecord],
    links_free: &[u32],
    obj: u32,
) -> Option<u16> {
    mark(links, links_free, obj, crate::marks::link::READ_AHEAD).filter(|&v| v < MARK_NONE)
}

/// Both marks of the object `obj` (an `ObjRef::to_u32`; CR 607.2): the
/// creature type it chose (0 for none) and the colour it chose (`None` for
/// none). One pass over the live rows, and none when no row is live.
pub fn marks<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> Marks {
    let r = g.regions();
    marks_in(r.links, r.links_free, obj)
}

/// [`marks`] read from the links pool slices, for a caller that borrowed the
/// regions already (a static's scope filter, a prospective entry).
pub fn marks_in(links: &[LinkedAbilityRecord], links_free: &[u32], obj: u32) -> Marks {
    let ty = mark(links, links_free, obj, CHOSEN_TYPE_LINK)
        .filter(|&v| v < MARK_NONE && v != 0)
        .unwrap_or_else(|| another_objects_type(links, links_free));
    let col = mark(links, links_free, obj, CHOSEN_COLOUR_LINK)
        .filter(|&v| v < MARK_NONE)
        .and_then(|v| u8::try_from(v).ok())
        .filter(|&v| v < colour::COUNT);
    Marks { ty, col }
}

/// Engine point `choice-borrowed-from-another` (a debug build only): an
/// object with no choice of its own reads the type some other live object
/// chose. 0 (no choice) otherwise, which is every normal build (CR 607.5a).
#[inline(always)]
fn another_objects_type(links: &[LinkedAbilityRecord], links_free: &[u32]) -> u16 {
    if !gx_state::mutant::on("choice-borrowed-from-another") {
        return 0;
    }
    crate::marks::used_rows(links_free, links.len())
        .filter_map(|i| links.get(i))
        .find(|rec| rec.link == CHOSEN_TYPE_LINK && rec.value < MARK_NONE && rec.value != 0)
        .map_or(0, |rec| rec.value)
}

/// What a filter context reads of a source's choice (CR 607.2): the creature
/// type it chose and the colour it chose, with [`Marks::EMPTY`] for a source
/// that chose none.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Marks {
    /// The chosen creature type id, 0 for none.
    pub ty: u16,
    /// The chosen colour index, `None` for none (0 is white, CR 105.1).
    pub col: Option<u8>,
}

impl Marks {
    /// No choice made: a source that never chose, or that left the game
    /// before answering (CR 800.4a).
    pub const EMPTY: Self = Self { ty: 0, col: None };
}

/// Fills `cx`'s chosen marks from its source's live link rows (CR 607.2), so
/// a filter with an [`atom::CHOSEN_TYPE`](gx_prog::filter::atom::CHOSEN_TYPE)
/// or [`atom::CHOSEN_COLOUR`](gx_prog::filter::atom::CHOSEN_COLOUR) atom
/// answers from the choice the ability is linked to. A builder calls it only
/// when [`Filter::reads_chosen`](gx_prog::filter::Filter::reads_chosen), so a
/// filter without those atoms never reaches the store here.
pub fn fill_cx<G: EmitStore + ?Sized>(g: &mut G, cx: &mut gx_prog::filter::FilterCx) {
    if cx.source == 0 {
        return;
    }
    set_cx(cx, marks(g, cx.source));
}

/// [`fill_cx`] for a routine of the resolving spell or ability `stack_obj`
/// (`exec`), when `f` reads a choice: a creature type chosen as it resolves
/// (CR 608.2d, 205.3m) is a [`CHOSEN_TYPE_LINK`] row on the stack object
/// (`control::choose::chosen`), and the instructions after the choice read it
/// as "the chosen type" before the source's own entry choice (CR 607.2).
pub(crate) fn fill_resolving<G: EmitStore + ?Sized>(
    g: &mut G,
    f: &gx_prog::filter::Filter,
    cx: &mut gx_prog::filter::FilterCx,
    stack_obj: u32,
) {
    if !f.reads_chosen() {
        return;
    }
    fill_cx(g, cx);
    if stack_obj != 0 && stack_obj != cx.source {
        let ty = marks(g, stack_obj).ty;
        if ty != 0 {
            cx.chosen_type = ty;
        }
    }
}

/// [`fill_cx`] from marks already read, for a caller that holds the regions.
pub fn set_cx(cx: &mut gx_prog::filter::FilterCx, m: Marks) {
    cx.chosen_type = m.ty;
    cx.chosen_colour = m.col.unwrap_or(gx_prog::filter::NO_CHOSEN_COLOUR);
}

/// The seat that protects the ability's source (CR 310.9e): its battle
/// `PROTECTOR` designation (CR 310.9), or [`gx_prog::filter::NO_PROTECTOR`]
/// when the source is absent, departed or carries none. A filter with no
/// `PROTECTOR` atom never asks.
#[cold]
#[inline(never)]
pub(crate) fn protector_of(
    slots: &[gx_state::store::d01_store_identity_zones::Slot],
    source: u32,
) -> u8 {
    let si = match gx_state::store::resolve(slots, ObjRef::from_u32(source)) {
        Some(si) => si,
        None => return gx_prog::filter::NO_PROTECTOR,
    };
    slots
        .get(usize::from(si))
        .and_then(|s| gx_state::event::emit::protector_of(s.cmdr))
        .unwrap_or(gx_prog::filter::NO_PROTECTOR)
}

/// [`protector_of`] for a filter that tests the player who protects the
/// ability's source (CR 310.9e), and
/// [`NO_PROTECTOR`](gx_prog::filter::NO_PROTECTOR) for every other filter: one
/// atom scan, so a filter with no `PROTECTOR` atom never reads the store.
pub(crate) fn protector_cx<G: EmitStore + ?Sized>(
    g: &mut G,
    f: &gx_prog::filter::Filter,
    source: u32,
) -> u8 {
    if !f.reads_protector() {
        return gx_prog::filter::NO_PROTECTOR;
    }
    let slots = g.regions().slots;
    // Engine point (CR 310.9e): wrong, the player who protects it is the
    // source's controller.
    if gx_state::mutant::on("protector-reads-controller") {
        return gx_state::store::resolve(slots, ObjRef::from_u32(source))
            .and_then(|si| slots.get(usize::from(si)))
            .map_or(gx_prog::filter::NO_PROTECTOR, |s| s.controller());
    }
    protector_of(slots, source)
}

/// Whether live link record `rec` is a mark of ours (CR 614.1c), riot's
/// included (CR 702.136a).
pub const fn is_mark_record(rec: &LinkedAbilityRecord) -> bool {
    rec.link == CHOSEN_TYPE_LINK
        || rec.link == CHOSEN_COLOUR_LINK
        || rec.link == CHOSEN_WORD_LINK
        || rec.link == RIOT_LINK
        || rec.link == REVEAL_LINK
        || rec.link == UNLEASH_LINK
        || rec.link == DEVOUR_LINK
        || rec.link == AMPLIFY_LINK
        || rec.link == TRIBUTE_LINK
}
