//! What a payment is for and which classes of mana may pay it (CR 106.6, 601.2g, 602.2b, 118.12): the one
//! judge ([`mask_of`], [`source_mask`], [`cost_mask`]), without a context, so a harness that plans a payment
//! asks the same question as the listing and the payment do.
//!
//! A row of the program's table ([`gx_prog::mana_only`]) is one filter of the spells, one of the sources of
//! abilities and the other costs it pays. The spell is read as it is while it is paid for, or as it would be
//! on the stack (CR 601.3e, 613.1), with the zone it is cast from (CR 601.2a); a source as it is now.

use core::mem::offset_of;

use gx_prog::filter::{self, Candidate, FilterCx};
use gx_prog::mana_only::{FIRST, ROWS, Row, cost};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::d06_layers::ChEntry;
use gx_view::ce::part::layout;
use gx_view::chars::{self, ch_flag, kw};
use gx_view::derive::{Program, View};

use super::{FrameKind, FrameRef, StepError, type_classes, typed_bits, typed_source};
use crate::control::activate::flag;
use crate::control::cast::costmods::face_candidate;
use crate::control::cast::origin_sig::with_origin;

/// A spell or the source of an ability, as a row's filter reads it.
#[derive(Clone, Copy)]
pub(in crate::control) struct Of<'a> {
    /// Its card and face.
    pub(in crate::control) at: (u16, u8),
    /// The face-down profile it has, for one with no entry (CR 708.2a).
    pub(in crate::control) down: Option<u8>,
    /// What it is now or would be on the stack; `None` for one that is what its face says.
    pub(in crate::control) entry: Option<ChEntry>,
    /// The abilities given to the objects that have an entry (`View::chars_spill`).
    pub(in crate::control) spill: &'a [u8],
    /// Who pays.
    pub(in crate::control) by: u8,
    /// The zone code a spell is cast from (CR 601.2a), and its card's owner.
    pub(in crate::control) from: Option<(u8, u8)>,
    /// Its card is a commander (CR 903.3).
    pub(in crate::control) commander: bool,
    /// It is cast with a flashback it was given (CR 702.34a), which the spell has.
    pub(in crate::control) flashback: bool,
    /// What the X asked about adds to its mana value (CR 202.3e).
    pub(in crate::control) x: u8,
}

impl Of<'_> {
    /// What the row filter `f` tests.
    fn candidate(&self, prog: &dyn Program, f: &filter::Filter) -> Candidate {
        let (card, face) = self.at;
        let mut c = match &self.entry {
            Some(e) => {
                let mut c = chars::candidate(prog, e, 0, f, None);
                chars::fill_family(&mut c, f, self.spill, prog, e);
                c
            }
            None => {
                let mut c = face_candidate(prog, self.by, self.at, self.down, None, false, false);
                if self.down.is_none() {
                    let of = prog.face(card, face);
                    let every = of.keywords & kw::CHANGELING != 0;
                    let printed = filter::object_subtypes(prog.subtypes(card, face));
                    c.subtypes = chars::filter_subtypes(prog, printed, every, f);
                    c.family = f.family_byte(chars::families(prog, card, face));
                    c.printed = prog.printed_abilities(card, face);
                    if of.keywords != 0 {
                        c.printed |= filter::atom::printed::ANY;
                    }
                    // CR 202.3b: the back of a double-faced card has the mana value of its front.
                    if face != 0 && prog.layout(card) == layout::TRANSFORMING {
                        c.mana_value = prog.face(card, 0).mana_value;
                    }
                }
                c
            }
        };
        // Engine point: a flashback it was given is none.
        if self.flashback && !gx_state::mutant::on("mana-given-flashback-unread") {
            c.family |= f.family_byte(u16::from(filter::atom::family::FLASHBACK));
        }
        c.commander = self.commander;
        c.mana_value = c.mana_value.saturating_add(self.x);
        if let Some((zone, owner)) = self.from {
            c.sig = with_origin(c.sig, zone, Some(owner));
        }
        c
    }

    fn passes(&self, prog: &dyn Program, f: &filter::Filter) -> bool {
        let cx = FilterCx {
            controller: self.by,
            ..FilterCx::default()
        };
        filter::test(f, &self.candidate(prog, f), &cx)
    }

    /// Its card types and subtypes, and whether it has every creature type (CR 702.73a, 708.2a).
    fn kinds(&self, prog: &dyn Program) -> (u16, filter::ObjectSubtypes, bool) {
        let (card, face) = self.at;
        match (&self.entry, self.down) {
            (Some(e), _) => (
                chars::types(e),
                chars::subtypes(prog, e),
                e.flags & ch_flag::ALL_CREATURE_TYPES != 0,
            ),
            (None, Some(p)) => (
                prog.face_down(p).types,
                filter::object_subtypes(Default::default()),
                false,
            ),
            (None, None) => {
                let of = prog.face(card, face);
                let subs = filter::object_subtypes(prog.subtypes(card, face));
                (of.types, subs, of.keywords & kw::CHANGELING != 0)
            }
        }
    }
}

/// The classes of the rows of the program's table that `pays` holds for.
fn rows(prog: &dyn Program, pays: impl Fn(&Row) -> bool) -> u128 {
    (prog.mana_only().iter().take(ROWS).enumerate())
        .filter(|(_, r)| pays(r))
        .fold(0, |m, (k, _)| m | 1 << (usize::from(FIRST) + k))
}

/// The classes that pay for the spell `of` (CR 106.6, 601.2h).
pub(super) fn mask_of(prog: &dyn Program, of: &Of<'_>) -> Result<u128, StepError> {
    // Engine point: a row pays for every spell.
    let any = gx_state::mutant::on("mana-row-pays-any-spell");
    let pays = |r: &Row| any || (r.spells.as_ref()).is_some_and(|f| of.passes(prog, f));
    let (types, subs, every) = of.kinds(prog);
    Ok(typed_bits(prog, types, &subs, every, false)?
        | u128::from(type_classes(Some(types), None, true))
        | rows(prog, pays))
}

/// The classes that pay for an ability of the source `of`, on the battlefield iff `on_bf` (CR 106.6, 109.2,
/// 113.7, 602.2b).
pub(super) fn source_mask(prog: &dyn Program, of: &Of<'_>, on_bf: bool) -> Result<u128, StepError> {
    use gx_state::mutant;
    let pays = |r: &Row| {
        let ban = r.costs == cost::ALL;
        // Engine points: a row pays for no ability; one that only bars spells does not; none does off
        // the battlefield.
        if mutant::on("mana-row-pays-no-ability")
            || ban && mutant::on("mana-prohibition-ability-ignored")
        {
            return false;
        }
        (on_bf || r.any_zone && !mutant::on("mana-any-zone-ignored"))
            && (r.abilities.as_ref()).is_some_and(|f| of.passes(prog, f))
    };
    let (types, subs, every) = of.kinds(prog);
    Ok(typed_source(prog, types, &subs, every, on_bf)?
        | u128::from(type_classes(None, Some(types), on_bf))
        | rows(prog, pays))
}

/// The classes that pay a cost of the kinds `of` ([`cost`]), which is of no spell and no activated ability (CR
/// 116.2, 118.12, 508.1h, 708.7).
pub fn cost_mask(prog: &dyn Program, of: u16) -> u128 {
    // Engine point: mana that only bars spells pays for none of these.
    if gx_state::mutant::on("mana-prohibition-cost-ignored") {
        return 0;
    }
    rows(prog, |r| r.costs & of != 0)
}

/// The classes that pay for an ability of the object with the `chars` entry `e`, whose given abilities are
/// in `spill`, for the seat `by`: what a harness asks of a source.
pub fn ability_mask(
    prog: &dyn Program,
    (e, spill): (&ChEntry, &[u8]),
    by: u8,
    on_bf: bool,
) -> Result<u128, StepError> {
    let of = Of {
        at: (0, 0),
        down: None,
        entry: Some(*e),
        spill,
        by,
        from: None,
        commander: false,
        flashback: false,
        x: 0,
    };
    source_mask(prog, &of, on_bf)
}

/// The classes that pay what the frame `f` pays (CR 106.6a): for its spell, for the ability of its source, or
/// a cost an instruction makes, which is no activated ability (CR 116.2b, 118.12, 708.7). 0 for any other
/// frame. `v` is the view of the characteristics, without which an object is what its face says; `x` what the
/// X asked about adds to the spell's mana value.
pub fn frame_mask(
    prog: &dyn Program,
    (n, slots, frames): (usize, &[Slot], &[u8]),
    v: Option<&View<'_>>,
    f: FrameRef,
    x: u8,
) -> Result<u128, StepError> {
    let at = usize::from(f.at);
    let byte = |i: usize| frames.get(at + i).copied().unwrap_or(0);
    let activated = f.kind == FrameKind::Activate;
    if activated && byte(offset_of!(CastFrame, flags)) & flag::COST_ONLY != 0 {
        return Ok(cost_mask(prog, cost::OTHER));
    }
    if !activated && f.kind != FrameKind::Cast {
        return Ok(0);
    }
    let obj = offset_of!(CastFrame, obj);
    let o = ObjRef::from_u32(u32::from_le_bytes([
        byte(obj),
        byte(obj + 1),
        byte(obj + 2),
        byte(obj + 3),
    ]));
    let Some(s) = slots.get(usize::from(o.slot)) else {
        return Ok(0);
    };
    let of = object(s, o.slot, v);
    if activated {
        return source_mask(prog, &of, on_battlefield(s, n));
    }
    let from = Some((byte(offset_of!(CastFrame, from)), s.owner()));
    mask_of(prog, &Of { from, x, ..of })
}

/// The object in the slot row `s` of number `slot`, as `v` has it.
pub(super) fn object<'a>(s: &Slot, slot: u16, v: Option<&View<'a>>) -> Of<'a> {
    let down = s.status & gx_state::zone::status::FACE_DOWN != 0
        || s.cast_as == gx_state::event::emit::cast_as::FACE_DOWN;
    Of {
        at: (s.card, s.face),
        down: down.then_some(s.down),
        entry: v.and_then(|v| chars::get(v, usize::from(slot))),
        spill: v.map_or(&[], |v| v.chars_spill),
        by: s.controller(),
        from: None,
        commander: chars::is_commander(s),
        flashback: s.cast_as == crate::control::cast::origin::given::CAST_AS,
        x: 0,
    }
}

/// Whether the object of the slot row `s` is on the battlefield, in a game of `n` seats (CR 109.2).
pub(super) fn on_battlefield(s: &Slot, n: usize) -> bool {
    s.zone == gx_state::zone::battlefield(n) || gx_state::mutant::on("mana-ability-zone-ignored")
}
