//! What a payment is for and which classes of mana may pay it (CR 106.6, 601.2g, 602.2b, 118.12): the one
//! judge ([`mask_of`], [`source_mask`], [`cost_mask`]), without a context, so a harness that plans a payment
//! asks the same question as the listing and the payment do.
//!
//! A row of the program's table ([`gx_prog::mana_only`]) is one filter of the spells, one of the sources of
//! abilities and the other costs it pays. The spell is read as it is while it is paid for, or as it would be
//! on the stack (CR 601.3e, 613.1), with the zone it is cast from (CR 601.2a); a source as it is now.

use core::mem::offset_of;

use gx_prog::filter::{self, Candidate, FilterCx};
use gx_prog::mana_only::{FIRST, ROWS, Row, TYPED_ROWS, cost};
use gx_prog::spell::ability_sort;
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
    /// The [`cost`] kinds of what is paid.
    pub(in crate::control) costs: u16,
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
                    // Engine point (CR 106.6): wrong, a keyword without a bit of its own is not read.
                    c.family = match gx_state::mutant::on("mana-reads-no-keyword-word") {
                        true => f.family_byte(chars::families(prog, card, face)),
                        false => chars::face_family(prog, f, card, face),
                    };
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
        // CR 708.4: a spell cast face down is face down, as the permanent it becomes.
        if self.down.is_some() {
            c.sig |= 1 << (filter::sig::STATUS + filter::status::FACE_DOWN);
        }
        c.commander = self.commander;
        c.mana_value = c.mana_value.saturating_add(self.x);
        if let Some((zone, owner)) = self.from {
            c.sig = with_origin(c.sig, zone, Some(owner));
        }
        c
    }

    pub(super) fn passes(&self, prog: &dyn Program, f: &filter::Filter) -> bool {
        let cx = FilterCx {
            controller: self.by,
            ..FilterCx::default()
        };
        filter::test(f, &self.candidate(prog, f), &cx)
    }

    /// Its card types and subtypes, and whether it has every creature type (CR 702.73a, 708.2a).
    pub(super) fn kinds(&self, prog: &dyn Program) -> (u16, filter::ObjectSubtypes, bool) {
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

/// The bits of the rows of `Program::typed_mana` that `pays` holds for, and of those whose other spells `also`
/// passes (`crate::mana::typed::row_bits`).
fn typed_rows(
    prog: &dyn Program,
    pays: impl Fn(&Row) -> bool,
    also: impl Fn(&filter::Filter) -> bool,
) -> u128 {
    use gx_state::mutant;
    let rows = prog.typed_mana().iter().take(TYPED_ROWS).enumerate();
    rows.fold(0, |m, (k, r)| {
        // Engine points (CR 106.6): the words beside the type are not read, or those for any type.
        let with = pays(&r.of_type) || mutant::on("typed-mana-row-pays-its-type");
        let any = r.any.as_ref().is_some_and(&also) && !mutant::on("typed-mana-other-spells-lost");
        m | crate::mana::typed::row_bits(k, with, any)
    })
}

/// Whether the row `r` names a kind of the cost of a spell or an ability in `costs`. A prohibition names none.
fn named(r: &Row, costs: u16) -> bool {
    // Engine point: a row that names a kind of cost pays any.
    let costs = match gx_state::mutant::on("mana-named-cost-is-any") {
        true => !0,
        false => costs,
    };
    r.costs != cost::ALL && r.costs & costs != 0
}

/// The place of the {C} pips in a cost (`gx_prog::spell::Pips`).
const C: usize = 5;

/// [`cost::COLOURLESS`] for a cost of `pips` with a {C} in it (CR 107.4c), else 0.
fn colourless(pips: &[u8]) -> u16 {
    match pips.get(C) {
        Some(&n) if n != 0 => cost::COLOURLESS,
        _ => 0,
    }
}

/// The [`cost`] kinds of casting the card and face `at` from the zone `from`, `paid` its total once that is
/// known: a cast transformed from a graveyard of a card with disturb is for that cost (CR 702.146a).
pub(super) fn spell_costs(
    prog: &dyn Program,
    (card, face): (u16, u8),
    from: Option<u8>,
    paid: &[u8],
) -> u16 {
    let yard = from == Some(crate::exec::zone_code::GRAVEYARD);
    let turned = (yard && face != 0 && prog.has_casting())
        .then(|| chars::casting_active(prog, card, 0).find(|c| c.disturb()))
        .flatten();
    let kinds = turned.map_or(0, |_| cost::DISTURB);
    if paid.iter().any(|&n| n != 0) {
        return kinds | colourless(paid);
    }
    let printed = turned.map(|c| c.pips);
    let printed = printed.or_else(|| prog.spell(card, face).map(|s| s.cost));
    kinds | printed.map_or(0, |p| colourless(&p))
}

/// The [`cost`] kinds of activating the ability with the routine `routine` for `paid` (CR 602.2b).
pub(super) fn ability_costs(prog: &dyn Program, routine: u16, paid: &[u8]) -> u16 {
    let sort = match prog.ability_sort(routine) {
        ability_sort::EQUIP => cost::EQUIP,
        ability_sort::CLASS_LEVEL => cost::CLASS_LEVEL,
        ability_sort::POWER_UP => cost::POWER_UP,
        _ => 0,
    };
    sort | colourless(paid)
}

/// The [`cost`] kinds of a cost of no spell and no ability: `key` says what is paid for
/// (`crate::marks::routine`), `types` are the card types of its object.
pub(super) fn other_costs(key: u16, types: u16, paid: &[u8]) -> u16 {
    use crate::marks::routine::{COST_KEY, COST_KEY_DOOR, COST_KEY_FORETELL, COST_KEY_MANA};
    let of = match key {
        COST_KEY | COST_KEY_MANA if types & super::ty::CREATURE != 0 => {
            cost::TURN_UP | cost::TURN_CREATURE_UP
        }
        COST_KEY | COST_KEY_MANA => cost::TURN_UP,
        COST_KEY_FORETELL => cost::FORETELL,
        k if k == COST_KEY_DOOR.0 || k == COST_KEY_DOOR.1 => cost::DOOR,
        _ => 0,
    };
    cost::OTHER | of | colourless(paid)
}

/// The classes that pay for the spell `of` (CR 106.6, 601.2h).
pub(super) fn mask_of(prog: &dyn Program, of: &Of<'_>) -> Result<u128, StepError> {
    // Engine point: a row pays for every spell.
    let any = gx_state::mutant::on("mana-row-pays-any-spell");
    let pays = |r: &Row| {
        any || named(r, of.costs) || (r.spells.as_ref()).is_some_and(|f| of.passes(prog, f))
    };
    let (types, subs, every) = of.kinds(prog);
    Ok(typed_bits(prog, types, &subs, every, false)?
        | u128::from(type_classes(Some(types), None, true))
        | typed_rows(prog, pays, |f| of.passes(prog, f))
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
        named(r, of.costs)
            || (on_bf || r.any_zone && !mutant::on("mana-any-zone-ignored"))
                && (r.abilities.as_ref()).is_some_and(|f| of.passes(prog, f))
    };
    let (types, subs, every) = of.kinds(prog);
    Ok(typed_source(prog, types, &subs, every, on_bf)?
        | u128::from(type_classes(None, Some(types), on_bf))
        | typed_rows(prog, pays, |_| false)
        | rows(prog, pays))
}

/// The classes that pay a cost of the kinds `of` ([`cost`]), which is of no spell and no activated ability (CR
/// 116.2, 118.12, 508.1h, 708.7).
pub fn cost_mask(prog: &dyn Program, of: u16) -> u128 {
    // Engine point: mana that only bars spells pays for none of these.
    if gx_state::mutant::on("mana-prohibition-cost-ignored") {
        return 0;
    }
    rows(prog, |r| r.costs == cost::ALL || named(r, of))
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
        costs: 0,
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
    let of = slots
        .get(usize::from(o.slot))
        .map(|s| (s, object(s, o.slot, v)));
    // The total, all 0 before it is fixed (CR 601.2f).
    let plan = at + offset_of!(CastFrame, plan);
    let paid = frames.get(plan..plan + 8).unwrap_or(&[]);
    let key = offset_of!(CastFrame, ability);
    let key = u16::from_le_bytes([byte(key), byte(key + 1)]);
    if activated && byte(offset_of!(CastFrame, flags)) & flag::COST_ONLY != 0 {
        let types = of.map_or(0, |(_, of)| of.kinds(prog).0);
        return Ok(cost_mask(prog, other_costs(key, types, paid)));
    }
    let Some((s, of)) = of else {
        return Ok(0);
    };
    if activated {
        let costs = ability_costs(prog, key, paid);
        return source_mask(prog, &Of { costs, ..of }, on_battlefield(s, n));
    }
    let from = byte(offset_of!(CastFrame, from));
    let costs = match of.down {
        Some(_) => 0,
        None => spell_costs(prog, of.at, Some(from), paid),
    };
    let from = Some((from, s.owner()));
    mask_of(
        prog,
        &Of {
            from,
            x,
            costs,
            ..of
        },
    )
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
        costs: 0,
    }
}

/// Whether the object of the slot row `s` is on the battlefield, in a game of `n` seats (CR 109.2).
pub(super) fn on_battlefield(s: &Slot, n: usize) -> bool {
    s.zone == gx_state::zone::battlefield(n) || gx_state::mutant::on("mana-ability-zone-ignored")
}
