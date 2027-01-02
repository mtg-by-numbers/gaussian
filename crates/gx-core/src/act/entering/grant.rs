//! `gx_core::act::entering::grant`: entering-counter grants from permanents
//! already on the battlefield (CR 614.1c, 614.12, 122.6).
//!
//! When a permanent or token enters the battlefield under a seat's control,
//! each phased-in, face-up permanent that seat controls on the battlefield
//! whose face carries [`Grant`] records may add counters to the entering
//! object as it enters. Fixed grants add `n` counters; scaling grants
//! ([`Grant::per`]) add `n * count` for each phased-in permanent that seat
//! already controls matching `per_types` and `per_subtype`, read before the
//! entering batch is written so neither the entering object nor anything
//! entering with it is counted (CR 614.12). An object entering face down
//! (or a token copying a face-down profile) meets grants as a 2/2 creature
//! with no subtypes (CR 708.2a, 707.2), while a face-up changeling is every
//! creature type (CR 702.73a). Grants are read for the seat the entering
//! object will be controlled by (CR 614.12): the resolving spell's controller
//! from the stack, the card's owner otherwise, exactly as
//! `gx_state::zone::reset_transient` writes it (CR 110.2a, 608.3). Its own
//! entry's and the granted counters accumulate per kind ([`Counters`], CR
//! 122.6).
//!
//! The granters are read before the batch is written, so a granter is already
//! a battlefield permanent and is never one of the objects entering: a grant
//! reaches *other* objects only (CR 614.1c "other creatures"). A grant whose
//! filter is the granter's chosen creature type
//! ([`grant_flags::CHOSEN_TYPE`](gx_prog::enter::grant_flags::CHOSEN_TYPE))
//! reads that permanent's chosen-type mark once in [`Granters::read`]
//! (CR 607.2, 205.3m): an entering object of that type gets the counters, and
//! a granter with no choice recorded grants nothing.
//!
//! Cost: [`Granters::read`] pulls `chars` once and walks the battlefield once
//! for a whole batch, keeping the granters' grants (read once each) and, per
//! (granter, grant), a scaling grant's count ([`Granters::per`]) — the
//! entering objects are not on the battlefield before the batch is written, so
//! that count does not depend on which of them enters (CR 614.12). A batch of
//! one entering object therefore reads the same, and a batch of many pays for
//! the battlefield once instead of once per object. A chosen-type grant adds
//! one mark read per granter that carries one, and none when no face does.

use super::exceptions::Exceptions;
use gx_prog::enter::{Grant, grant_flags};
use gx_prog::filter::{FilterCx, ObjectSubtypes, sig, test};
use gx_prog::spell::tally;
use gx_state::event::{EmitStore, Event};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, Cause, status};
use gx_view::ce::part::{Program, copy_val};
use gx_view::chars::{self, ch_flag, has_subtype, values_patched};
use gx_view::derive::{Buffer, PullCx, Source, View, ViewId};

use crate::replace::{ReplError, Rows};

/// Entering counters for one object: up to [`KINDS`] distinct
/// `(counter_id, amount)` pairs, unused cells `(0, 0)` after the used ones.
/// Amounts are `u16` so merging the own entry's and the granted counters of
/// one kind loses none (`AddCounters` carries 24 bits of amount).
pub(super) type Counters = [(u8, u16); KINDS];

/// No counters at all.
pub(super) const NO_COUNTERS: Counters = [(0, 0); KINDS];

/// The distinct counter kinds one entering object can receive in one entry
/// (its own entry's and every grant's, CR 122.6, 614.1c).
pub(super) const KINDS: usize = 8;

/// The signature's bit of an object that is face down (CR 708.2a).
const FACE_DOWN: u128 = 1 << (sig::STATUS + gx_prog::filter::status::FACE_DOWN);

/// Accumulates `amount` of counter kind `kind` into `out`, merging equal
/// kinds (saturating `u16`; CR 122.6: one event puts them all). A kind past
/// [`KINDS`] distinct ones is a counted capacity stall
/// ([`ReplError::Staging`]), never a dropped kind.
pub(super) fn add_counter(out: &mut Counters, kind: u8, amount: u16) -> Result<(), ReplError> {
    if amount == 0 {
        return Ok(());
    }
    for pair in out.iter_mut() {
        if pair.1 == 0 {
            *pair = (kind, amount);
            return Ok(());
        }
        if pair.0 == kind {
            pair.1 = pair.1.saturating_add(amount);
            return Ok(());
        }
    }
    Err(ReplError::Staging)
}

/// The characteristics an object enters with, as entry grants test them
/// (CR 614.12: as it would exist on the battlefield).
#[derive(Clone, Copy)]
pub(crate) struct Entering {
    /// Card types.
    types: u16,
    /// Subtype ids (empty cells 0).
    subtypes: ObjectSubtypes,
    /// Whether the face has changeling (CR 702.73a): every creature type.
    changeling: bool,
    /// The seat that will control it.
    ctl: u8,
    /// The card and face it enters as: the printed one, a melded or copied one, or
    /// `copy_val::PROFILE` and the face-down profile (CR 708.2a).
    face: (u16, u8),
    /// The copy exceptions the face is read with (CR 707.9b).
    patch: Exceptions,
    /// The counters it enters with by itself, before they are rows of the batch (CR 614.12).
    with: Counters,
    /// The object under the battlefield's continuous effects, once read ([`Entering::project`]).
    seen: Option<super::remove_all::Projected>,
    /// The same once its own counters have come, where its own statics or others' count them
    /// ([`Entering::read`]; CR 616.1f).
    grown: Option<super::remove_all::Projected>,
    /// Whether it is a token the move creates (CR 111.1): a granted choice
    /// for "creatures that aren't tokens" skips it.
    token: bool,
    /// Whether it enters face down (CR 708.2a); a token that copies a face-down permanent does not.
    down: bool,
    /// Whether this is the token its card's own embalm ability made (CR 702.128a).
    pub(crate) embalmed: bool,
}

impl Entering {
    /// Whether it is a creature as it would enter (CR 205.2, 614.12).
    pub(crate) const fn is_creature(&self) -> bool {
        self.types & crate::control::combat::ty::CREATURE != 0
    }

    /// What the projection reads for this object in slot `si`: the face it enters as, whichever
    /// way it was found, and that face's exceptions.
    pub(super) const fn target(&self, si: usize) -> super::remove_all::Target {
        (si, Some(self.face), self.patch, NO_COUNTERS)
    }

    /// Takes `with`, the counters it enters with by itself, for [`Entering::read`].
    pub(super) fn enters_with(&mut self, with: Counters) {
        // Engine point (CR 614.12, wrong): a grant reads the object without its own counters.
        if !gx_state::mutant::on("entry-grant-own-counters-unread") {
            self.with = with;
        }
    }

    /// Reads it with `project` as it would exist on the battlefield, and again with its own counters if the
    /// first reading asked for them. Its controller may apply its own counters before or after what
    /// others give it, so a grant that reaches either reading applies (CR 614.12, 616.1, 616.1f).
    pub(super) fn read(
        &mut self,
        si: usize,
        mut project: impl FnMut(
            super::remove_all::Target,
        ) -> Result<Option<super::remove_all::Projected>, ReplError>,
    ) -> Result<(), ReplError> {
        let target = self.target(si);
        let Some(p) = project(target)? else {
            return Ok(());
        };
        self.project(p);
        if p.counted && self.with[0].1 != 0 {
            self.grown = project((target.0, target.1, target.2, self.with))?;
        }
        Ok(())
    }

    /// It with its own counters, where that may make it something else.
    fn grown(&self) -> Option<Self> {
        let mut it = *self;
        it.project(self.grown?);
        Some(it)
    }

    /// Whether it enters with the face-down profile's values (CR 708.2a, 707.2).
    pub(super) const fn is_profile(&self) -> bool {
        self.face.1 & copy_val::PROFILE != 0
    }

    /// Engine point (CR 614.12, 708.2a, wrong): a face-down object is read by its profile alone,
    /// with no zone, status or effect of the battlefield.
    pub(super) fn bare(&self) -> bool {
        self.is_profile() && gx_state::mutant::on("entering-face-down-types-only")
    }

    /// The seat that will control it.
    pub(crate) const fn controller(&self) -> u8 {
        self.ctl
    }

    /// The designation bits it has as it enters: embalmed if its own embalm made it (CR 702.128a).
    pub(crate) const fn desig(&self) -> u16 {
        if self.embalmed { 1u16 << 15 } else { 0 }
    }

    /// The object as a `chars` entry, for a filter row to test (CR 614.12): the face or face-down
    /// profile it enters as, under the seat that will control it, with the zone, status, size and
    /// types it would have on the battlefield once [`Entering::project`] has read them.
    pub(crate) fn entry(&self, prog: &dyn Program) -> gx_state::store::d06_layers::ChEntry {
        let (card, face) = self.face;
        let mut e = chars::value_entry(prog, copy_val::pack(card, face, self.patch.id()));
        if let Some(p) = &self.seen {
            e.signature = p.sig.to_le_bytes();
            (e.power, e.toughness, e.mana_value) = (p.power, p.toughness, p.mana_value);
            e.subtypes = self.subtypes;
            e.flags |= ch_flag::SUBTYPES;
            e.flags |= u8::from(self.changeling) * ch_flag::ALL_CREATURE_TYPES;
        }
        if self.down {
            let s = u128::from_le_bytes(e.signature) | FACE_DOWN;
            e.signature = s.to_le_bytes();
        }
        e.set_controller(self.ctl);
        e
    }

    /// Takes the characteristics `p` the entering object has after the
    /// battlefield's continuous effects (CR 614.12, 701.7b, 613.1d).
    pub(super) fn project(&mut self, p: super::remove_all::Projected) {
        self.types = p.types;
        self.subtypes = p.subtypes;
        self.changeling = p.changeling;
        self.seen = Some(p);
    }

    /// Adds creature type `id` to what it enters as (CR 614.12, 205.3m): the
    /// type its own static makes it, in addition to its others.
    pub(super) fn with_subtype(&mut self, id: u16) {
        if !self.subtypes.contains(&id)
            && let Some(cell) = self.subtypes.iter_mut().find(|c| **c == 0)
        {
            *cell = id;
        }
    }

    /// The same, as a token the move creates (CR 111.1).
    const fn made(mut self) -> Self {
        self.token = true;
        self
    }

    /// The same, face down if `down` (CR 708.2a).
    const fn lying(mut self, down: bool) -> Self {
        self.down = down;
        self
    }

    /// Face `face` of `card`, or a face-down profile (`copy_val::PROFILE`; CR 708.2a, 701.58a: a 2/2
    /// creature with no subtypes, changeling included), with copy exceptions `patch`, under `ctl`.
    fn face<G: EmitStore + ?Sized>(
        (g, prog): (&mut G, &dyn Program),
        (card, face): (u16, u8),
        (patch, ctl): (Exceptions, u8),
    ) -> Self {
        let v = copy_val::pack(card, face, patch.id());
        let (shown, subtypes) = patch.over(g.regions().patches, |all| values_patched(prog, all, v));
        Self {
            types: shown.types,
            subtypes,
            patch,
            changeling: chars::every_creature_type(&shown),
            ctl,
            face: (card, face),
            with: NO_COUNTERS,
            seen: None,
            grown: None,
            token: false,
            down: false,
            embalmed: false,
        }
    }
}

/// Whether entering characteristics `e` meet grant `gr`, whose subtype test is
/// `subtype` (0: any): its fixed [`Grant::subtype`], or the granter's chosen
/// creature type (CR 607.2). A bare subtype grant also meets a face-up
/// changeling entering, which is every creature type (CR 702.73a), exactly as
/// [`has_subtype`] counts one.
fn matches_entering(e: &Entering, prog: &dyn Program, gr: &Grant, subtype: u16) -> bool {
    (gr.types_any == 0 || e.types & gr.types_any != 0)
        && (subtype == 0
            || e.subtypes.contains(&subtype)
            || (subtype != 0 && e.changeling && prog.is_creature_subtype(subtype)))
}

/// The seat whose filter and choice a grant reads: the granter's controller, or the
/// entering object's under the engine point that reads a grant for any seat (CR 614.1c).
fn grant_ctl(granter: &Granter<'_>, entering_ctl: u8) -> u8 {
    if gx_state::mutant::on("yard-entry-grant-any-seat") {
        entering_ctl
    } else {
        granter.ctl
    }
}

/// Whether the object `me` that enters as `ent` passes filter row `k` of the granter in slot
/// `granter` as it would exist on the battlefield (CR 614.1c, 614.12).
#[cold]
#[inline(never)]
fn passes_row<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    (ent, me): (&Entering, u32),
    (granter, k): (&Granter<'_>, u16),
) -> bool {
    let si = usize::from(granter.slot);
    let (Some(_e), Some(source)) = (chars::get(ch, si), crate::chosen::obj_of(g, si)) else {
        return false;
    };
    let Some(f) = prog.repl_filter(granter.at.0, granter.at.1, k) else {
        return false;
    };
    // Engine point (CR 614.1c): the row is not tested, so every object gets the counters.
    if gx_state::mutant::on("entry-grant-row-ignored") {
        return true;
    }
    let fx = FilterCx {
        controller: grant_ctl(granter, ent.ctl),
        source,
        ..FilterCx::default()
    };
    let as_it_enters = ent.entry(prog);
    let mut c = chars::candidate(prog, &as_it_enters, me, f, None);
    c.desig |= ent.desig();
    chars::fill_family(
        &mut c,
        f,
        (&[][..], &*g.regions().patches),
        prog,
        &as_it_enters,
    );
    // CR 601.2a: the spell it was says where it was cast from; what was not cast says nothing.
    if f.reads_cast_from() && !gx_state::mutant::on("entry-grant-cast-unread") {
        let from = gx_state::facts::get(crate::facts::of(g, None, me), gx_state::facts::ZONE);
        if let Some(z) = from.checked_sub(1) {
            c.sig |= 1u128 << (sig::CAST_FROM + z as u32);
        }
    }
    test(f, &c, &fx)
}

/// What the object slot `si` enters as for `ZoneMove` `ev` (CR 614.12):
/// face down (CR 708.2a: a 2/2 creature with no subtypes) when it is a
/// face-down spell leaving the stack (CR 708.4), when `down` names the
/// profile of the `TurnFaceDown` paired with the move (CR 701.40a,
/// 701.58a), or when a token copies a face-down permanent's profile
/// (`copy_val::PROFILE`, CR 707.2); else its printed face.
pub(crate) fn entering_info<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    rows: &[Event],
    si: usize,
    ev: &Event,
    down: Option<u8>,
) -> Option<Entering> {
    let mut ent = printed_info(g, prog, rows, si, ev, down)?;
    // CR 616.1c, 614.12a, 707.5: the copy its controller chose is applied before any other
    // replacement effect, so the object is read as the copied card it enters as.
    if down.is_none()
        && let Some(v) = super::copying::staged_copy(rows, ev)
        // Engine point (CR 707.2, 708.2a, wrong): a copy of a face-down object is read as printed.
        && !(copy_val::face(v) & copy_val::PROFILE != 0
            && gx_state::mutant::on("entering-copy-of-face-down-unread"))
    {
        let f = (copy_val::card(v), copy_val::face(v));
        let embalmed = ent.embalmed;
        ent = Entering::face(
            (g, prog),
            f,
            (Exceptions::named(rows, copy_val::patch(v)), ent.ctl),
        );
        ent.embalmed = embalmed;
    }
    Some(ent)
}

/// The seat that controls the card in `slot` once the move `ev` has put it onto a battlefield of
/// `n` seats, as `Regions::enter_under` and `zone::reset_transient` write it. A resolving spell keeps
/// its controller (CR 608.3), otherwise it is the seat the move names ([`named_seat`]) or else the owner's.
/// Every test of the entering object as it would exist there reads it (CR 614.12).
pub(super) fn enters_under(n: usize, slot: &Slot, ev: &Event) -> u8 {
    if slot.zone == zone::stack(n) && zone::under(ev.c()).is_none() {
        slot.controller()
    } else {
        named_seat(n, ev).unwrap_or(slot.owner())
    }
}

/// The seat of `n` that the move `ev` names for what it puts onto the battlefield: the player an effect
/// puts it under (CR 110.2a, 400.6), or the one who plays the land, whoever owns it (CR 305.1).
/// What replaces who it enters under goes before both (CR 616.1b).
pub(super) fn named_seat(n: usize, ev: &Event) -> Option<u8> {
    if let Some(seat) = zone::under(ev.c()) {
        // Engine point (CR 614.12, wrong): the rest reads the player it would have entered under.
        if !gx_state::mutant::on("enters-under-read-late") {
            return (usize::from(seat) < n).then_some(seat);
        }
    }
    let names = [Cause::Effect as u8, Cause::Play as u8].contains(&ev.cause);
    (names && usize::from(ev.seat()) < n).then(|| ev.seat())
}

fn printed_info<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    rows: &[Event],
    si: usize,
    ev: &Event,
    down: Option<u8>,
) -> Option<Entering> {
    if ev.cause == Cause::Create as u8 {
        let (card, face, ctl) = (ev.b as u16, (ev.b >> 16) as u8, super::own::create_ctl(ev));
        let mut ent =
            Entering::face((g, prog), (card, face), (Exceptions::of(rows, ev), ctl)).made();
        ent.embalmed = pending_embalm(rows, ev);
        return Some(ent);
    }
    let r = g.regions();
    let slot = r.slots.get(si)?;
    let ctl = enters_under(r.n, slot, ev);
    let spell = slot.status & status::FACE_DOWN != 0 && slot.zone == zone::stack(r.n);
    let shown = if let Some(profile) = spell.then_some(slot.down).or(down) {
        (slot.card, copy_val::PROFILE | profile)
    } else {
        super::meld::face(rows, ev).unwrap_or((slot.card, super::enter_face_of(ev, slot)))
    };
    let down = shown.1 & copy_val::PROFILE != 0;
    Some(Entering::face((g, prog), shown, (Exceptions::NONE, ctl)).lying(down))
}

/// Whether the batch carries a `Designate` row marking the token `ev` creates as
/// made by its card's own embalm ability (CR 702.128a), read before it is written.
fn pending_embalm(rows: &[Event], ev: &Event) -> bool {
    if gx_state::mutant::on("embalm-condition-unread") {
        return false;
    }
    let slot = gx_state::store::ObjRef::from_u32(ev.a).slot;
    rows.iter().any(|r| {
        r.kind == gx_state::event::EventKind::Designate as u8
            && gx_state::store::ObjRef::from_u32(r.a).slot == slot
            && r.c() & 0xff == u32::from(gx_state::facts::id::EMBALMED)
    })
}

/// What `ev` puts onto the battlefield as it would exist there (CR 614.12, 701.7b).
pub(crate) fn entering_read<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    staged: &[Event],
    ev: &Event,
) -> Option<Entering> {
    let si = gx_state::store::ObjRef::from_u32(ev.a).slot as usize;
    let down = super::face_down_profile(staged, ev);
    let mut ent = entering_info(g, prog, staged, si, ev, down)?;
    if !ent.bare()
        && !gx_state::mutant::on("repl-entering-read-printed")
        && let Some((p, _)) =
            super::remove_all::project_in(g, prog, ch, ent.target(si), (ev, staged))
    {
        ent.project(p);
    }
    if let Some(ty) = super::retype::named(g, prog, staged, (si, ev)) {
        ent.with_subtype(ty);
    }
    Some(ent)
}

/// The card and face whose printed abilities the object `ev` puts onto the battlefield has there
/// (CR 614.12): none face down (CR 708.2a) or when an effect takes them all (CR 613.1f).
pub(crate) fn own_face<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    staged: &[Event],
    ev: &Event,
) -> Option<(u16, u8)> {
    let si = gx_state::store::ObjRef::from_u32(ev.a).slot as usize;
    let down = super::face_down_profile(staged, ev);
    let ent = entering_info(g, prog, staged, si, ev, down)?;
    let lost = super::remove_all::project_in(g, prog, ch, ent.target(si), (ev, staged));
    (!ent.is_profile() && !lost.is_some_and(|(_, all)| all)).then_some(ent.face)
}

/// How many granters one batch keeps ([`Granters`]): a battlefield with more
/// is a counted capacity stall ([`ReplError::Staging`]), never a dropped
/// granter.
pub(super) const GRANTERS: usize = 32;

/// The scaling-grant counts one granter memoizes; a grant past this many is
/// counted again for each entering object.
pub(super) const PER_CELLS: usize = 4;

/// A permanent already on the battlefield whose face carries grants
/// (CR 614.1c, 614.12): the seat that controls it, its slot (for the mark a
/// chosen-type grant reads, CR 607.2), the creature type it chose as it
/// entered (0 for none), and its grants, read once.
#[derive(Clone, Copy)]
struct Granter<'a> {
    ctl: u8,
    slot: u16,
    chosen: u16,
    /// The card and face they are on: of a merged permanent, any of its cards' (CR 702.140e).
    at: (u16, u8),
    grants: &'a [Grant],
}

/// The batch's active granters and their scaling-grant counts, read by
/// [`Granters::read`] once instead of once per entering object.
pub(super) struct Granters<'a> {
    list: [Granter<'a>; GRANTERS],
    n: usize,
    /// Counts by granter and index into its grants: the same for every
    /// entering object of that controller (CR 614.12).
    per: [[Option<u16>; PER_CELLS]; GRANTERS],
}

impl<'a> Granters<'a> {
    /// No granter: the empty list, for a program with no entry grants.
    const NONE: Self = Self {
        list: [Granter {
            ctl: 0,
            slot: 0,
            chosen: 0,
            at: (0, 0),
            grants: &[],
        }; GRANTERS],
        n: 0,
        per: [[None; PER_CELLS]; GRANTERS],
    };

    /// Whether some granter makes what enters something besides ([`become_so`]).
    #[inline]
    pub(super) fn make_something(&self) -> bool {
        let list = self.list.iter().take(self.n);
        list.flat_map(|x| x.grants).any(|gr| gr.becomes.is_some())
    }

    /// Adds the granters in their owners' graveyards (CR 113.6b, 614.1c): the card
    /// itself grants from there, its owner controls its grant.
    fn add_yard<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        pcx: &mut PullCx<'a>,
    ) -> Result<(), ReplError> {
        if gx_state::mutant::on("yard-entry-grant-skipped") {
            return Ok(());
        }
        let prog = pcx.prog;
        if !prog.has_yard_entry_grants() {
            return Ok(());
        }
        let r = g.regions();
        let n = r.n;
        for seat in 0..n {
            let seg = zone::segment(r.order, r.zones, r.index, zone::graveyard(seat));
            for &raw in seg {
                let si = usize::from(raw);
                let Some(s) = r.slots.get(si) else {
                    continue;
                };
                let face = chars::printed_face(prog, s.card, s.face);
                let grants = prog.entry_grants(s.card, face);
                if s.status & (status::PHASED_OUT | status::FACE_DOWN) != 0
                    || s.zone != zone::graveyard(usize::from(s.owner()))
                    || !super::gate::is_yard_entry_grant(prog, s.card, face, grants)
                {
                    continue;
                }
                let k = self.n;
                let Some(cell) = self.list.get_mut(k) else {
                    return Err(ReplError::Staging);
                };
                *cell = Granter {
                    ctl: s.owner(),
                    slot: raw,
                    chosen: 0,
                    at: (s.card, face),
                    grants,
                };
                self.n += 1;
            }
        }
        Ok(())
    }

    /// Reads, once and before the batch is written (CR 614.12), the amount of
    /// each grant that reads its granter: its toughness or its counters of the
    /// kind it adds (CR 614.1c, 208.1, 122.1).
    fn read_own_amounts<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        pcx: &mut PullCx<'_>,
        d: &mut G::Derived,
    ) -> Result<(), ReplError>
    where
        G::Derived: Buffer,
    {
        for gi in 0..self.n {
            let Some(&Granter {
                ctl, slot, grants, ..
            }) = self.list.get(gi)
            else {
                continue;
            };
            for (k, gr) in grants.iter().enumerate() {
                let si = usize::from(slot);
                if gr.flags & grant_flags::GRANTER_AMOUNT == 0 && gr.counted().is_none() {
                    continue;
                }
                // What enters says how much of this one: [`counters`] asks it of each object.
                if gr.counted().is_some_and(super::spell_fact::of_entering) {
                    continue;
                }
                let v = if let Some(c) = gr.counted() {
                    let source = crate::chosen::obj_of(g, si).unwrap_or(0);
                    let n = super::granted_amount(g, d, pcx, c, (ctl, source))?;
                    u16::from(gr.n).saturating_mul(n)
                } else if gr.flags & grant_flags::TALLY != 0 {
                    // CR 500.4, 614.12: the granter's controller's tally, before the batch.
                    u16::from(gr.n).saturating_mul(tally_of(g, pcx.prog, ctl, gr.per_types))
                } else if gr.flags & grant_flags::GRANTER_TOUGHNESS != 0 {
                    let t = chars::toughness(&d.view(), si).unwrap_or(0).max(0);
                    u16::try_from(t).unwrap_or(0)
                } else {
                    // Engine point (CR 122.1): counters of every kind, not the kind it adds.
                    let kind = if gx_state::mutant::on("granter-counters-any-kind") {
                        0
                    } else {
                        gr.counter
                    };
                    u16::try_from(crate::exec::counters::counters_on(g, si, kind))
                        .unwrap_or(u16::MAX)
                };
                let Some(cell) = self.per.get_mut(gi).and_then(|cells| cells.get_mut(k)) else {
                    return Err(ReplError::Staging);
                };
                *cell = Some(v);
            }
        }
        Ok(())
    }

    /// Reads the battlefield's granters: phased-in, face-up permanents whose
    /// face carries grants (CR 614.1c, 614.12), for one `chars` pull and one
    /// walk of the battlefield.
    pub(super) fn read<G: EmitStore + Source>(
        g: &mut G,
        d: &mut G::Derived,
        pcx: &mut PullCx<'a>,
    ) -> Result<Self, ReplError>
    where
        G::Derived: Buffer,
    {
        let mut out = Self::NONE;
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        {
            let prog = pcx.prog;
            let r = g.regions();
            let ch = d.view();
            let bf = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
            for &raw in bf {
                let si = usize::from(raw);
                let Some(src) = r.slots.get(si) else {
                    continue;
                };
                if src.status & (status::PHASED_OUT | status::FACE_DOWN) != 0 {
                    continue;
                }
                let Some(e) = chars::get(&ch, si) else {
                    continue;
                };
                if e.flags & ch_flag::LOST_ALL != 0 {
                    continue;
                }
                for at in chars::value_faces(prog, r.patches, e.copy) {
                    let grants = super::gate::battlefield_grants_of(prog, at.0, at.1);
                    if grants.is_empty() {
                        continue;
                    }
                    let n = out.n;
                    let Some(cell) = out.list.get_mut(n) else {
                        return Err(ReplError::Staging);
                    };
                    *cell = Granter {
                        ctl: e.controller(),
                        slot: raw,
                        chosen: 0,
                        at,
                        grants,
                    };
                    out.n += 1;
                }
            }
        }
        out.add_yard(g, pcx)?;
        // A chosen-type grant reads the mark its granter's own entry wrote
        // (CR 607.2, 205.3m): once per granter that carries one, and none
        // when no face on the battlefield names a chosen type.
        for cell in out.list.iter_mut().take(out.n) {
            if cell.grants.iter().any(Grant::reads_chosen_type) {
                let si = usize::from(cell.slot);
                let own = crate::chosen::chosen_type(g, si).unwrap_or(0);
                cell.chosen = if own != 0 && crate::chosen::unlinked(g, si) {
                    0
                } else {
                    own
                };
            }
        }
        out.read_own_amounts(g, pcx, d)?;
        Ok(out)
    }
}

/// The this-turn tally `id` of seat `ctl` (CR 500.4), or with
/// `tally::ANY_OPPONENT` 1 when some opponent has at least one point of it
/// (CR 102.2, [`crate::exec::tally::forgets`]), else 0.
fn tally_of<G: EmitStore + ?Sized>(g: &mut G, prog: &dyn Program, ctl: u8, id: u16) -> u16 {
    let read = |g: &mut G, s: u8, id: u16| crate::exec::tally::read(g, usize::from(s), id);
    if id & tally::ANY_OPPONENT == 0 {
        // Engine point (CR 700.4): every seat's creatures that died, not the controller's own.
        let id = if gx_state::mutant::on("entry-tally-every-seat") {
            id | tally::EVERY_SEAT
        } else {
            id
        };
        return read(g, ctl, id).map_or(0, |n| u16::try_from(n).unwrap_or(u16::MAX));
    }
    let id = id & !tally::ANY_OPPONENT;
    // Engine point (CR 102.2): the controller's own tally stands for an opponent's.
    let own = gx_state::mutant::on("entry-tally-reads-controller");
    let n = crate::exec::seats(g).min(8) as u8;
    u16::from((0..n).any(|s| {
        (s != ctl || own)
            && !crate::exec::tally::forgets(g, prog, s, id)
            && read(g, s, id).is_some_and(|v| v >= 1)
    }))
}

/// Counts phased-in battlefield permanents controlled by `ctl` whose layer
/// types meet `gr.per_types` (0: any) and that have `gr.per_subtype` (0:
/// any). The entering objects are not on the battlefield before the batch is
/// written, so the count is the same for every one of them (CR 614.12).
fn count_per(
    bf: &[u16],
    slots: &[Slot],
    ch: &View<'_>,
    prog: &dyn Program,
    ctl: u8,
    gr: &Grant,
) -> u16 {
    let mut n = 0u16;
    for &raw in bf {
        let Some(s) = slots.get(usize::from(raw)) else {
            continue;
        };
        if s.status & status::PHASED_OUT != 0 {
            continue;
        }
        let Some(e) = chars::get(ch, usize::from(raw)) else {
            continue;
        };
        if e.controller() != ctl {
            continue;
        }
        if gr.per_types != 0 && chars::types(&e) & gr.per_types == 0 {
            continue;
        }
        if gr.per_subtype != 0 && !has_subtype(prog, &e, gr.per_subtype) {
            continue;
        }
        n = n.saturating_add(1);
    }
    n
}

/// Whether grant `gr` of `granter` reaches the object `me` that enters as `ent` (CR 614.1c, 614.12).
/// No recorded choice reaches nothing: the grant names no subtype of its own (CR 607.2).
fn reaches<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    (ent, me): (&Entering, u32),
    (granter, gr): (&Granter<'_>, &Grant),
) -> bool {
    if gr.reads_chosen_type() && granter.chosen == 0 {
        return false;
    }
    let subtype = if gr.reads_chosen_type() {
        granter.chosen
    } else {
        gr.subtype
    };
    let mut meets = |ent: &Entering| match gr.row() {
        Some(k) => passes_row(g, prog, ch, (ent, me), (granter, k)),
        None => matches_entering(ent, prog, gr, subtype),
    };
    // Engine point (CR 616.1, wrong): its own counters always come before what others give it.
    let first = ent.grown.is_none() || !gx_state::mutant::on("entry-own-counters-always-first");
    let reached = first && meets(ent) || ent.grown().is_some_and(|e| meets(&e));
    reached && !(gr.flags & grant_flags::NONTOKEN != 0 && ent.token)
}

/// Stages at `at` what the permanents of `granters` make the object of the move `ev` (slot `si`) besides as
/// it enters ([`Grant::becomes`]; CR 614.1c, 614.12), and reads `ent` anew under it; returns the row after.
/// What one makes of it can bring it under the next (CR 616.1f), so the granters are asked again until none
/// is left that reaches it, each once (CR 614.5). They only add to what it is, so any order ends the same.
#[cold]
#[inline(never)]
pub(super) fn become_so<G: EmitStore + Source>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    rows: &mut Rows<'_>,
    granters: &Granters<'_>,
    (ent, si, mut at): (&mut Entering, usize, usize),
    ev: &Event,
) -> Result<usize, ReplError>
where
    G::Derived: Buffer,
{
    let me = super::made_ref_of(g, ev, si);
    let mut used = [0u8; GRANTERS];
    // Engine point (CR 614.12, wrong): the object enters as it is.
    if gx_state::mutant::on("entry-becomes-nothing") {
        return Ok(at);
    }
    loop {
        let mut found = None;
        'all: for (gi, granter) in granters.list.iter().take(granters.n).enumerate() {
            for (k, gr) in grants_of(granter).take(8) {
                let free = used.get(gi).is_some_and(|u| u & (1 << k) == 0);
                let Some(what) = gr.becomes.filter(|_| free && granter.ctl == ent.ctl) else {
                    continue;
                };
                if reaches(g, pcx.prog, &d.view(), (ent, ev.a), (granter, gr)) {
                    found = Some((gi, k, what));
                    break 'all;
                }
            }
        }
        let Some((gi, k, (routine, part))) = found else {
            return Ok(at);
        };
        if let Some(u) = used.get_mut(gi) {
            *u |= 1 << k;
        }
        let layer = pcx
            .prog
            .part(routine, part)
            .ok_or(ReplError::Staging)?
            .layer;
        let free = super::copying::free_record(g, rows.rows()).ok_or(ReplError::Staging)?;
        let obj = (me, ent.ctl, ev.batch);
        super::insert(
            rows,
            at,
            super::changed::made(obj, (routine, part), (layer, free)),
        )?;
        at += 1;
        super::retype::project(g, d, pcx, ent, si, (ev, rows.rows()))?;
        // Engine point (CR 616.1f, wrong): what it became brings no other effect with it.
        if gx_state::mutant::on("entry-becomes-once") {
            return Ok(at);
        }
    }
}

/// The grants of `granter`, by number.
fn grants_of<'a>(granter: &Granter<'a>) -> impl Iterator<Item = (usize, &'a Grant)> {
    granter.grants.iter().enumerate()
}

/// The "as it enters" choices battlefield grants pose to an entering object,
/// one for each instance of riot or unleash (CR 702.136b, 702.98a); read ahead
/// is redundant when repeated (CR 702.155c).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) struct Asked {
    pub riot: u8,
    pub unleash: u8,
    pub ahead: bool,
    /// The object asks read ahead already (its own, or one a grant posed).
    held: bool,
}

impl Asked {
    /// Whether no choice was posed.
    pub(crate) const fn none(&self) -> bool {
        self.riot == 0 && self.unleash == 0 && !self.ahead
    }

    /// Poses the choice of a grant with `flags` to `ent`; whether the grant's
    /// counter is added (riot's or unleash's, not read ahead's).
    fn pose(&mut self, flags: u8, ent: &Entering, prog: &dyn Program) -> bool {
        if flags & grant_flags::CHOICE != grant_flags::READ_AHEAD {
            // CR 702.136b: each instance works separately, so each asks.
            let n = if flags & grant_flags::CHOICE == grant_flags::UNLEASH {
                &mut self.unleash
            } else {
                &mut self.riot
            };
            *n = n.saturating_add(1);
            return true;
        }
        // CR 702.155b: a Saga with no chapter has nothing to choose; read ahead
        // is redundant when repeated (CR 702.155c).
        if !ent.is_profile() && prog.final_chapter(ent.face.0, ent.face.1) != 0 && !self.held {
            self.held = true;
            self.ahead = true;
        }
        false
    }
}

/// Adds to `out` the entering counters granted to an object entering as `ent`
/// (CR 614.1c, 614.12, 122.6) by the batch's `granters`, and returns it with
/// the "as it enters" choices they grant (riot, unleash, read ahead, CR 614.1c):
/// each riot or unleash instance asks, read ahead only when `ahead` says the
/// object does not ask it already.
pub(super) fn counters<G: EmitStore + ?Sized>(
    g: &mut G,
    d: &G::Derived,
    granters: &mut Granters<'_>,
    prog: &dyn Program,
    (ent, me, ahead): (&Entering, u32, bool),
    mut out: Counters,
) -> Result<(Counters, Asked), ReplError>
where
    G::Derived: Buffer,
{
    let ch = d.view();
    let mut asked = Asked {
        held: ahead,
        ..Asked::default()
    };
    for gi in 0..granters.n {
        let Some(&granter) = granters.list.get(gi) else {
            continue;
        };
        let ctl = grant_ctl(&granter, ent.ctl);
        for (k, gr) in grants_of(&granter) {
            // Engine point (CR 614.12, 113.10): a granted choice reaches the
            // objects of every seat, not only the granter's controller's.
            let any_seat = gr.flags & grant_flags::CHOICE != 0
                && gx_state::mutant::on("granted-choice-any-seat");
            if ctl != ent.ctl && !any_seat {
                continue;
            }
            if gr.n == 0 || !reaches(g, prog, &ch, (ent, me), (&granter, gr)) {
                continue;
            }
            if gr.flags & grant_flags::CHOICE != 0 && !asked.pose(gr.flags, ent, prog) {
                continue;
            }
            let amount = if gr.per() {
                let r = g.regions();
                let bf = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
                let c = match granters.per.get_mut(gi).and_then(|cells| cells.get_mut(k)) {
                    Some(cell) => {
                        *cell.get_or_insert_with(|| count_per(bf, r.slots, &ch, prog, ctl, gr))
                    }
                    None => count_per(bf, r.slots, &ch, prog, ctl, gr),
                };
                u16::from(gr.n).saturating_mul(c)
            } else if let Some(c) = gr.counted().filter(|c| super::spell_fact::of_entering(c)) {
                let of = if ent.token { 0 } else { me };
                let n = super::spell_fact::mana_spent(g, c, of).unwrap_or(0);
                u16::from(gr.n)
                    .saturating_mul(n)
                    .saturating_mul(super::counted_times(c))
            } else if gr.flags & grant_flags::GRANTER_AMOUNT != 0 || gr.counted().is_some() {
                granters
                    .per
                    .get(gi)
                    .and_then(|cells| cells.get(k))
                    .copied()
                    .flatten()
                    .unwrap_or(0)
            } else {
                u16::from(gr.n)
            };
            add_counter(&mut out, gr.counter, amount)?;
        }
    }
    Ok((out, asked))
}
