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

use gx_prog::chosen::{self as table, kind};
use gx_state::event::emit::Regions;
use gx_state::event::{EmitStore, Event, EventKind};
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_view::chars::chosen::{Choices, wrong_seat};
pub use gx_view::chars::chosen::{Marks, set_cx};

/// `LinkSet` link id on an entering permanent holding its chosen creature
/// type (a subtype id; CR 614.1c, 205.3m), from the engine mark registry.
pub use crate::marks::link::CHOSEN_TYPE as CHOSEN_TYPE_LINK;
const _: () = assert!(CHOSEN_TYPE_LINK == gx_state::event::emit::CHOSEN_TYPE_LINK);

/// `LinkSet` link id on an entering permanent holding its chosen colour (an
/// index W U B R G; CR 614.1c, 105.1), from the engine mark registry.
pub use crate::marks::link::CHOSEN_COLOUR as CHOSEN_COLOUR_LINK;

/// `LinkSet` link id on an entering permanent holding the index of the word
/// its controller chose for it (0 first; CR 614.1c, 614.12b, 607.2f), from the
/// engine mark registry.
pub use crate::marks::link::CHOSEN_WORD as CHOSEN_WORD_LINK;

/// `LinkSet` link id on an entering permanent holding the seat of the player its controller chose for it
/// (CR 607.2d, 614.12), from the engine mark registry.
pub use crate::marks::link::CHOSEN_PLAYER as CHOSEN_PLAYER_LINK;

/// `LinkSet` link id on an entering permanent holding the number its controller chose, or the life they paid,
/// for it (CR 607.2d, 614.12), from the engine mark registry.
pub use crate::marks::link::CHOSEN_NUMBER as CHOSEN_NUMBER_LINK;

/// `LinkSet` link id on an entering permanent holding the index of the size
/// its controller chose for it (0 first; CR 208.2b, 614.12a), from the engine
/// mark registry.
pub use crate::marks::link::CHOSEN_SIZE as CHOSEN_SIZE_LINK;

/// `LinkSet` link id on an ability on the stack made with no choice
/// (CR 607.5a), from the engine mark registry.
pub use crate::marks::link::MADE_UNLINKED;

/// `LinkSet` link id on an entering permanent with riot holding the index its
/// controller chose (0 the +1/+1 counter, 1 haste; CR 702.136a), from the
/// engine mark registry.
pub use crate::marks::link::RIOT as RIOT_LINK;

/// `LinkSet` link id of a staged optional life payment, or else tapped, (CR 614.1c,
/// 119.4), its row operand the life; from the engine mark registry.
pub use crate::marks::link::ENTER_PRICE as ENTER_PRICE_LINK;

/// `LinkSet` link id of a staged choice between kinds of counter (CR 614.1c, 614.12a), its row operand
/// the kinds; from the engine mark registry.
pub use crate::marks::link::COUNTER_CHOICE as COUNTER_CHOICE_LINK;

/// Flag of a [`COUNTER_CHOICE_LINK`] row: the answer names the kind it goes without.
pub const ALL_BUT: u8 = 2;

/// `LinkSet` link id of a staged "if it is ..., it enters with ..." (CR 614.12), from the engine mark
/// registry.
pub use crate::marks::link::ENTERS_WHEN as ENTERS_WHEN_LINK;

/// The answer that pays nothing: the permanent enters tapped.
pub const ENTER_PRICE_DECLINE: u16 = 1;

/// Id of the staged question under which opponent's control a permanent enters (CR 616.1b).
pub use crate::marks::link::ENTERS_UNDER as ENTERS_UNDER_LINK;
/// `LinkSet` link id of a staged "may enter as a copy" choice (CR 614.1c, 707.2), from the registry.
pub use crate::marks::link::ENTRY_COPY as ENTRY_COPY_LINK;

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

/// The riot answer that gives haste instead of the counter (CR 702.136a).
pub const RIOT_HASTE: u16 = 1;

/// How many sizes an entering permanent's size choice offers (CR 208.2b):
/// two, the first at index 0.
pub const SIZE_COUNT: u8 = gx_prog::chosen::PAIR;

/// How many words an entering permanent's choice offers: the front lowers only
/// a two-word choice (CR 607.2f; `gx_ir::enter::Choose::Word`), so the engine
/// offers exactly two, `0` first.
pub const WORD_COUNT: u8 = gx_prog::chosen::PAIR;

/// The value a staged mark row holds until the controller answers: no stage
/// after the answer reads it, and no subtype id or colour is past
/// [`MARK_NONE`].
pub const MARK_PENDING: u16 = 0xFFFF;

pub use gx_prog::chosen::MARK_NONE;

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
    pub const COUNT: u8 = gx_prog::chosen::COLOURS;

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
pub(crate) fn obj_of<G: EmitStore + ?Sized>(g: &mut G, slot: usize) -> Option<u32> {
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

/// The creature type the permanent in `slot` had chosen as it entered
/// (a subtype id; CR 614.1c, 614.12, 205.3m), or `None` when it chose none.
pub fn chosen_type<G: EmitStore + ?Sized>(g: &mut G, slot: usize) -> Option<u16> {
    let obj = obj_of(g, slot)?;
    let r = g.regions();
    let from = choices(&r);
    borrowed(&from, from.linked(obj, table::one(kind::TYPE))).get(kind::TYPE)
}

/// The colour the permanent in `slot` had chosen as it entered (a
/// [`colour`] index; CR 614.1c, 614.12, 105.1), or `None` when it chose none.
pub fn chosen_colour<G: EmitStore + ?Sized>(g: &mut G, slot: usize) -> Option<u8> {
    let obj = obj_of(g, slot)?;
    let want = table::one(kind::COLOUR);
    choices(&g.regions()).kept(obj, want).col()
}

/// The word the permanent in `slot` had chosen as it entered, as the index of
/// its option (CR 614.1c, 614.12b, 607.2f), or `None` when it chose none. The
/// abilities anchored to a word read it (CR 607.2m): one of theirs functions
/// only while the mark is its own word (`gx_prog::spell::cond::CHOSEN_WORD`).
pub fn chosen_word<G: EmitStore + ?Sized>(g: &mut G, slot: usize) -> Option<u8> {
    let obj = obj_of(g, slot)?;
    let kept = choices(&g.regions()).kept(obj, table::one(kind::WORD));
    kept.get(kind::WORD).map(|i| i as u8)
}

/// The word chosen for the abilities the permanent in `slot` has now ([`Choices::linked`], CR 607.2d, 607.5).
pub(crate) fn word_now<G: EmitStore + ?Sized>(g: &mut G, slot: usize) -> Option<u8> {
    let obj = obj_of(g, slot)?;
    let now = choices(&g.regions()).linked(obj, table::one(kind::WORD));
    now.get(kind::WORD).map(|i| i as u8)
}

/// The player the permanent in `slot` had chosen as it entered (a seat;
/// CR 614.12, 607.2), or `None` when it chose none.
pub fn chosen_player<G: EmitStore + ?Sized>(g: &mut G, slot: usize) -> Option<u8> {
    let obj = obj_of(g, slot)?;
    let kept = choices(&g.regions()).kept(obj, table::one(kind::PLAYER));
    kept.get(kind::PLAYER).map(|s| s as u8)
}

/// The number the permanent in `slot` had chosen as it entered (CR 107.1, 607.2d, 614.12), or `None`
/// when it chose none for the abilities it has now (CR 607.5a).
pub(crate) fn chosen_number<G: EmitStore + ?Sized>(g: &mut G, slot: usize) -> Option<u16> {
    let obj = obj_of(g, slot)?;
    let want = table::one(kind::NUMBER);
    choices(&g.regions()).linked(obj, want).get(kind::NUMBER)
}

/// Whether the choice of the permanent in `slot` was made for none of the
/// abilities it has now ([`Choices::unlinked`], CR 607.5a).
pub(crate) fn unlinked<G: EmitStore + ?Sized>(g: &mut G, slot: usize) -> bool {
    obj_of(g, slot).is_some_and(|obj| choices(&g.regions()).unlinked(obj))
}

/// Whether the permanent in `slot` has the +1/+1 counter with which a creature that has unleash
/// can't block (CR 702.98a): the counter is read live, not what its controller chose.
pub(crate) fn counter_bars_block<G: EmitStore + ?Sized>(g: &mut G, slot: usize) -> bool {
    if gx_state::mutant::on("unleash-can-block") {
        return false;
    }
    crate::exec::counters::counters_on(g, slot, gx_view::sba_cand::counter::PLUS_ONE) > 0
        || gx_state::mutant::on("unleash-blocks-without-counter")
}

/// Whether the permanent in `slot` was asked about unleash as it entered. Read by a wrong engine
/// only: a granted unleash ends with its granter (CR 611.3a), and the mark does not.
pub(crate) fn unleash_asked<G: EmitStore + ?Sized>(g: &mut G, slot: usize) -> bool {
    obj_of(g, slot).is_some_and(|obj| {
        let r = g.regions();
        mark(r.links, r.links_free, obj, UNLEASH_LINK).is_some()
    })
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

/// The marks of the object `obj` (an `ObjRef::to_u32`; CR 607.2), of the kinds a
/// filter reads. One pass over the live rows, and none when no row is live.
pub fn marks<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> Marks {
    marks_of(&choices(&g.regions()), obj)
}

/// The slices of `r` a choice is read from.
pub fn choices<'a, B: ?Sized>(r: &'a Regions<'_, B>) -> Choices<'a> {
    Choices {
        links: r.links,
        links_free: r.links_free,
        ce: r.ce,
        ce_free: r.ce_free,
        locked: r.locked,
        slots: r.slots,
    }
}

/// [`choices`] for a caller that holds the store only to read it.
pub fn choices_ref<'a>(r: &gx_state::event::RegionsRef<'a>) -> Choices<'a> {
    Choices {
        links: r.links,
        links_free: r.links_free,
        ce: r.ce,
        ce_free: r.ce_free,
        locked: r.locked,
        slots: r.slots,
    }
}

/// [`marks`] for a caller that borrowed the regions already (a static's scope
/// filter, a prospective entry): none while a copy effect gives `obj` abilities
/// its choice was not made for (CR 607.5a).
pub fn marks_of(from: &Choices<'_>, obj: u32) -> Marks {
    borrowed(from, from.marks(obj))
}

/// The choice an ability of `source` reads as the stack object `stack_obj`
/// (CR 607.2): what its source was when the ability was made decides, not what
/// it is now or whether it is still there (CR 113.7a, 607.5a). An ability made
/// while the choice was unlinked carries [`MADE_UNLINKED`] and reads none; any
/// other reads the choice its source made, of the kinds `want`. With no such stack object (a static,
/// a cost, a mana ability), or for another object's choice, [`marks`].
///
/// A mana ability whose cost sacrificed its source, and a trigger whose source left before it was put on the
/// stack, are told by `crate::act::left_copy`. Known limit: without a card in the game whose ability is linked
/// to cards in exile there is no such row, and they read the choice as if the source had been no copy.
pub(crate) fn marks_resolving<G: EmitStore + ?Sized>(
    g: &mut G,
    stack_obj: u32,
    source: u32,
    want: table::Kinds,
) -> Marks {
    let r = g.regions();
    let from = choices(&r);
    let own = stack_obj != 0
        && gx_state::store::resolve(r.slots, ObjRef::from_u32(stack_obj))
            .and_then(|si| r.slots.get(usize::from(si)))
            .is_some_and(|s| s.stack_source == source);
    // Wrong engine: the source as it is now decides.
    if !own || gx_state::mutant::on("ability-reads-source-as-it-is-now") {
        return borrowed(&from, from.linked(source, want));
    }
    let m = match made(&from, stack_obj) {
        Some(by) => from.given(source, by, want),
        None => from.kept(source, want),
    };
    borrowed(&from, m)
}

/// [`kept`], and a player who left the game is no value (CR 800.4a).
pub(crate) fn value<G: EmitStore + ?Sized>(
    g: &mut G,
    stack_obj: u32,
    obj: u32,
    k: u8,
) -> Option<u16> {
    kept(g, stack_obj, obj, k)
        .filter(|&v| k != kind::PLAYER || !crate::exec::each::left(g, v as u8))
}

/// The value of kind `k` that `obj` keeps, as the instructions of the spell or
/// ability `stack_obj` read it (CR 607.2): one chosen as it resolves (CR 608.2d)
/// before the entry choice of its source. A player is one still when they have left the game.
pub(crate) fn kept<G: EmitStore + ?Sized>(
    g: &mut G,
    stack_obj: u32,
    obj: u32,
    k: u8,
) -> Option<u16> {
    let want = table::one(k);
    let slots = g.regions().slots;
    let own = stack_obj != obj
        && gx_state::store::resolve(slots, ObjRef::from_u32(stack_obj))
            .and_then(|si| slots.get(usize::from(si)))
            .is_some_and(|s| s.stack_source == obj);
    let now = if own {
        let r = g.regions();
        let from = choices(&r);
        borrowed(&from, from.linked(stack_obj, want)).get(k)
    } else {
        None
    };
    if k == kind::PLAYER && wrong_seat() {
        let slots = g.regions().slots;
        let si = gx_state::store::resolve(slots, ObjRef::from_u32(obj))?;
        return slots
            .get(usize::from(si))
            .map(|s| u16::from(s.controller()));
    }
    now.or_else(|| marks_resolving(g, stack_obj, obj, want).get(k))
}

/// The player "the chosen player" of the source `obj` is (CR 607.2d), as [`value`] reads it: the
/// one reader for the rows that name a seat and no object.
pub(crate) fn seat_of<G: EmitStore + ?Sized>(g: &mut G, stack_obj: u32, obj: u32) -> Option<u8> {
    value(g, stack_obj, obj, kind::PLAYER).map(|s| s as u8)
}

/// The value of the [`MADE_UNLINKED`] the ability on the stack as `stack_obj` carries.
pub(crate) fn made(from: &Choices<'_>, stack_obj: u32) -> Option<u16> {
    mark(from.links, from.links_free, stack_obj, MADE_UNLINKED)
}

/// The value of [`MADE_UNLINKED`] for an ability of `source` made now, when a copy effect gives the source
/// its abilities ([`Choices::copied`]) and the ability is linked to what it isn't linked to there: a
/// choice the source keeps (CR 607.5a), or, when `linked` says so, the cards exiled with it (CR 607.5). The
/// stack object then takes [`unlinked_row`]. `linked` reads the whole text of the ability, so it is asked
/// last, and only where `may` says that some card has linked abilities (`gx_prog::rare::LINKED`). One bitmap
/// test without such a card while no link row is live.
pub(crate) fn made_unlinked<G: EmitStore + ?Sized>(
    g: &mut G,
    source: u32,
    may: bool,
    linked: impl FnOnce() -> bool,
) -> Option<u16> {
    let r = g.regions();
    let none = crate::control::step::none_used(r.links_free, r.links.len());
    if !may && none {
        return None;
    }
    let from = choices(&r);
    let card = from.copied(source)?;
    let chose = || {
        !none
            && from.kept(source, table::ON_STACK).on_stack()
            // Wrong engine: the ability is put on the stack with no mark.
            && !gx_state::mutant::on("ability-made-unlinked-unmarked")
    };
    (may && linked() || chose()).then_some(card)
}

/// Whether `source` keeps a choice that an ability of it on the stack may read (CR 607.2d): none of it
/// is for an ability it was given (CR 607.5a).
pub(crate) fn has_choice<G: EmitStore + ?Sized>(g: &mut G, source: u32) -> bool {
    let r = g.regions();
    choices(&r).kept(source, table::ON_STACK).on_stack()
}

/// The row that marks the stack object `obj` [`MADE_UNLINKED`] in batch `b`. A
/// full links pool refuses it as a counted stall, so the mark is never lost.
pub(crate) fn unlinked_row(obj: u32, effect: u16, b: u16) -> Event {
    Event::new(EventKind::LinkSet, b)
        .with_a(obj)
        .with_b(u32::from(MADE_UNLINKED) | u32::from(effect) << 16)
}

/// `m`, what an object reads of a choice. Engine point
/// `choice-borrowed-from-another` (a debug build only, CR 607.5a): with no type
/// in it, the type some other live object chose.
#[inline(always)]
fn borrowed(from: &Choices<'_>, m: Marks) -> Marks {
    if m.ty() != 0 || !gx_state::mutant::on("choice-borrowed-from-another") {
        return m;
    }
    crate::marks::used_rows(from.links_free, from.links.len())
        .filter_map(|i| from.links.get(i))
        .filter(|rec| rec.link == CHOSEN_TYPE_LINK)
        .fold(m, |m, rec| m.with(kind::TYPE, rec.value))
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

/// [`fill_cx`] for a filter of the ability on the stack as `stack_obj`
/// ([`marks_resolving`]); `stack_obj` 0 names none.
pub(crate) fn fill_ability<G: EmitStore + ?Sized>(
    g: &mut G,
    cx: &mut gx_prog::filter::FilterCx,
    stack_obj: u32,
) {
    if cx.source == 0 {
        return;
    }
    set_cx(cx, marks_resolving(g, stack_obj, cx.source, table::FILTER));
}

/// [`fill_ability`] for a routine of the resolving spell or ability `stack_obj`
/// (`exec`), when `f` reads a choice: a creature type or card name chosen as it
/// resolves (CR 608.2d, 205.3m, 201.4) is a row of its kind's link on the stack object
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
    fill_ability(g, cx, stack_obj);
    if stack_obj != 0 && stack_obj != cx.source {
        let now = marks(g, stack_obj);
        if now.ty() != 0 {
            cx.chosen_type = now.ty();
        }
        // Engine point (CR 608.2c): wrong, only the source's own choice of a name is read.
        if now.name() != 0 && !gx_state::mutant::on("name-of-the-resolution-unread") {
            cx.chosen_name = now.name();
        }
    }
}

/// The row that gives the object `made`, an emblem, the creature type chosen as `stack_obj`
/// resolves (CR 114.4, 607.2d): the emblem keeps a copy of its own, as the ability is gone once it
/// has resolved and its source may leave. `None` when no type was chosen: one bitmap test while no
/// link row is live.
pub(crate) fn handed_on<G: EmitStore + ?Sized>(
    g: &mut G,
    stack_obj: u32,
    made: u32,
) -> Option<Event> {
    let ty = marks(g, stack_obj).ty();
    // Engine point (CR 607.2d): wrong, the emblem names no type.
    if stack_obj == 0 || ty == 0 || gx_state::mutant::on("emblem-forgets-chosen-type") {
        return None;
    }
    Some(
        Event::new(EventKind::LinkSet, 0)
            .with_a(made)
            .with_b(u32::from(CHOSEN_TYPE_LINK) | u32::from(ty) << 16),
    )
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
pub fn is_mark_record(rec: &LinkedAbilityRecord) -> bool {
    gx_prog::chosen::of_link(rec.link).is_some()
        || rec.link == RIOT_LINK
        || rec.link == UNLEASH_LINK
        || rec.link == DEVOUR_LINK
        || rec.link == AMPLIFY_LINK
        || rec.link == TRIBUTE_LINK
        || rec.link == MADE_UNLINKED
        || rec.link == gx_prog::chosen::given::LINK
}
