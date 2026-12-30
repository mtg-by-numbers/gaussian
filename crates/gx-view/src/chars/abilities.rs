//! `gx-view::chars::abilities`: which kinds of ability an object has now
//! ([`printed::NOW`], CR 113.1a, 605.1), what a filter that asks "with no abilities" or "with a
//! mana ability" tests.
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md) ("Granted abilities").
//!
//! | Where the ability is from | Read of | CR |
//! |---|---|---|
//! | the faces the object has ([`value_faces`]), unless it lost all of them; none face down | `Program::printed_abilities`, `Program::ability`, `Program::trigger` | 113.1a, 613.1f, 708.2a |
//! | a keyword, printed, granted or from a counter | the signature's keyword bits | 113.10, 122.1b |
//! | an effect that gave it | the grants of layer 6 ([`Given`]) | 113.10, 613.1f |
//! | the mana ability a basic land prints, unless it lost that type | `act_sets::printed_lost` | 305.6, 205.1a |
//! | a basic land type of a land, unless layer 6 took it | the subtypes as the layers stand | 305.6, 305.7 |
//!
//! An effect that says something of an object without giving it an ability ("can't be blocked")
//! leaves no trace here (CR 113.12).

use super::pile_faces::value_faces;
use super::{ChEntry, ch_flag, granted};
use crate::ce::part::Program;
use gx_prog::filter::atom::printed;
use gx_prog::filter::{self as pf, Candidate};
use gx_prog::spell::{Ability, On, Trigger, this};
use gx_prog::subtype_kinds::ty;
use gx_state::facts::chars_spill_kind as k;
use gx_state::store::d11_copy_faces::Patch;

/// Where the grants of the object stand.
#[derive(Clone, Copy)]
pub(super) enum Given<'a> {
    /// The committed chain of its entry in the view's `chars_spill`; empty for an object that is
    /// gone, whose given abilities are counted and not kept.
    Pool(&'a [u8]),
    /// The records of the walk, which writes its chains last, for this slot.
    Walk(&'a [u32], usize),
}

impl Given<'_> {
    /// Hands `f` each record of what the object of `e` was given, its kind and its word, in walk order.
    pub(super) fn each(self, e: &ChEntry, f: impl FnMut((u8, u16))) {
        match self {
            Given::Pool(spill) => granted::records(spill, e.spill, e.granted).for_each(f),
            Given::Walk(table, slot) => granted::recorded(table, slot).for_each(f),
        }
    }
}

/// Fills the [`printed::NOW`] bits of `c.printed` for the object of `e` when `f` asks for them:
/// one test of the filter's needs for a filter that does not.
#[inline]
pub(super) fn fill(
    c: &mut Candidate,
    f: &pf::Filter,
    prog: &dyn Program,
    e: &ChEntry,
    (given, patches): (Given<'_>, &[Patch]),
) {
    if f.reads_abilities_now() {
        c.printed |= now(prog, patches, e, given);
    }
    if f.reads_abilities_printed() {
        c.printed |= cycling(prog, patches, e, given);
    }
    if f.reads_base_size() {
        c.set_base_size(base_size(prog, e, given));
    }
}

/// [`printed::CYCLING`] when the object of `e` has it: it was given it (CR 113.10), or a face it has now prints
/// it and it did not lose its abilities (CR 613.1f, 702.29b).
#[cold]
#[inline(never)]
fn cycling(prog: &dyn Program, patches: &[Patch], e: &ChEntry, given: Given<'_>) -> u8 {
    let gives = |(kind, r): (u8, u16)| {
        kind == k::GRANTED_TRIGGER && prog.ability_by_routine(r).is_some_and(|a| a.cycles())
    };
    let is_given = prog.gives_hand_abilities()
        && match given {
            Given::Pool(spill) => granted::records(spill, e.spill, e.granted).any(gives),
            Given::Walk(table, slot) => granted::recorded(table, slot).any(gives),
        };
    // Engine point (CR 113.10, 702.29b): wrong, only a card that prints it has cycling.
    if is_given && !gx_state::mutant::on("given-cycling-is-not-had") {
        return printed::CYCLING;
    }
    // Engine point (CR 702.29b): no card has it.
    if lost_all(e) && !gx_state::mutant::on("cycling-is-never-lost")
        || super::subtype::seen_in_a_hand_alone()
    {
        return 0;
    }
    value_faces(prog, patches, e.copy).fold(0, |m, (card, face)| {
        m | prog.printed_abilities(card, face) & printed::CYCLING
    })
}

/// The base power and toughness of the object of `e` (CR 208.4b): what the walk kept after layer
/// 7b, else what its copied face prints. A static's scope reads it in layer 7c or later, when the
/// walk has them all (`gx-compile` refuses an earlier one), and an object that is gone has no
/// record: a filter over one refuses too.
#[cold]
#[inline(never)]
fn base_size(prog: &dyn Program, e: &ChEntry, given: Given<'_>) -> (i16, i16) {
    let kept = match given {
        Given::Pool(spill) => granted::base_size(granted::records(spill, e.spill, e.granted)),
        Given::Walk(table, slot) => granted::base_size(granted::recorded(table, slot)),
    };
    // Wrong engines: the size it has now, or the printed one whatever an effect set.
    if gx_state::mutant::on("base-size-is-the-size-now") {
        return (e.power, e.toughness);
    }
    let kept = kept.filter(|_| !gx_state::mutant::on("base-size-kept-unread"));
    kept.unwrap_or_else(|| {
        let face = super::copy::face_of(prog, e.copy);
        (face.power, face.toughness)
    })
}

/// Whether the object of `e` lost all its abilities (CR 613.1f).
pub(super) fn lost_all(e: &ChEntry) -> bool {
    // Engine point: an object keeps what it lost.
    e.flags & ch_flag::LOST_ALL != 0 && !gx_state::mutant::on("abilities-now-keep-the-lost")
}

/// Whether the object of `e` lost the keyword words of its face with its other abilities (CR 613.1f).
pub(super) fn lost_words(e: &ChEntry) -> bool {
    // Engine point (CR 613.1f): an object that lost its abilities still has the words of its face.
    lost_all(e) && !gx_state::mutant::on("words-outlast-lost-abilities")
}

/// The [`printed::NOW`] bits of the object of `e`.
#[cold]
#[inline(never)]
fn now(prog: &dyn Program, patches: &[Patch], e: &ChEntry, given: Given<'_>) -> u8 {
    let mut m = 0;
    // Wrong engine: an object has only what it prints.
    let printed_only = gx_state::mutant::on("abilities-now-printed-only");
    if !lost_all(e) {
        // CR 702.140e: the cards under a merged card give it theirs.
        for (i, of) in value_faces(prog, patches, e.copy).enumerate() {
            // CR 305.6: what the face prints for a basic land type goes with the type.
            let lost = match i {
                0 => crate::act_sets::printed_lost(prog, e, Some(of)),
                _ => 0,
            };
            m |= of_face(prog, of, lost);
        }
    }
    if printed_only {
        return m;
    }
    if super::keywords(e) != 0 || e.protection != 0 {
        m |= printed::ANY;
    }
    match given {
        Given::Pool(spill) => {
            // Without its chain, an object with a record is taken to have an ability.
            if spill.is_empty() && e.granted != 0 {
                m |= printed::ANY;
            }
            for r in granted::records(spill, e.spill, e.granted) {
                m |= of_record(prog, r);
            }
        }
        Given::Walk(table, slot) => {
            for r in granted::recorded(table, slot) {
                m |= of_record(prog, r);
            }
        }
    }
    if e.flags & ch_flag::LOST_LAYER6 == 0
        && super::types(e) & ty::LAND != 0
        && !gx_state::mutant::on("abilities-now-land-type-unread")
        && basic_land(prog, e)
    {
        m |= printed::ANY | printed::MANA | printed::MANA_ACTIVATED;
    }
    m
}

/// Whether the land of `e` has a basic land type (CR 305.6).
fn basic_land(prog: &dyn Program, e: &ChEntry) -> bool {
    let ids = super::subtype::of(prog, e);
    (prog.basic_land_subtypes().iter()).any(|b| *b != 0 && ids.contains(b))
}

/// The [`printed::NOW`] bits of what face `face` of `card` prints beside its keyword bits, but
/// for its abilities `lost`, one bit an index.
fn of_face(prog: &dyn Program, (card, face): (u16, u8), lost: u16) -> u8 {
    let mut m = prog.printed_abilities(card, face) & printed::ANY;
    // A basic land prints no ability but that of its type.
    if lost != 0 && prog.face(card, face).supertypes & crate::sba_cand::ty::BASIC != 0 {
        m = 0;
    }
    for i in 0..crate::act_sets::MAX_ABILITIES {
        let Some(a) = prog.ability(card, face, i) else {
            break;
        };
        if lost >> i & 1 == 0 {
            m |= of_ability(&a);
        }
    }
    for i in 0..gx_prog::spell::MAX_TRIGGERS {
        let Some(t) = prog.trigger(card, face, i) else {
            break;
        };
        m |= of_trigger(&t);
    }
    m
}

/// The bits of one record of the grants: none for a size, which is no ability ([`base_size`]).
fn of_record(prog: &dyn Program, (kind, word): (u8, u16)) -> u8 {
    match kind {
        k::BASE_SIZE => 0,
        k::GRANTED_TRIGGER => printed::ANY | of_routine(prog, word),
        _ => printed::ANY,
    }
}

/// The bits of the granted ability whose routine is `r`: an activated one, a triggered one, or
/// a static one.
fn of_routine(prog: &dyn Program, r: u16) -> u8 {
    (prog.ability_by_routine(r).map(|a| of_ability(&a)))
        .or_else(|| prog.trigger_by_routine(r).map(|t| of_trigger(&t)))
        .unwrap_or(printed::ANY)
}

fn of_ability(a: &Ability<'_>) -> u8 {
    if a.mana {
        printed::ANY | printed::MANA | printed::MANA_ACTIVATED
    } else {
        printed::ANY | printed::ACTIVATED
    }
}

/// A row that hears mana being made or a permanent sacrificed for it is a triggered mana ability
/// (CR 605.1b). A doubtful reading: a row that hears a sacrifice is one only when the sacrifice
/// belongs to a mana ability, and "has a mana ability" counts it always.
fn of_trigger(t: &Trigger<'_>) -> u8 {
    if matches!(t.on, On::Tapped | On::Sacrifice) && t.this & this::FOR_MANA != 0 {
        printed::ANY | printed::MANA
    } else {
        printed::ANY
    }
}
