//! `gx-core::control::cast::costmods`: the cost increases and reductions
//! of static abilities (CR 601.2f, 118.7), collected once per listing and
//! once per `TOTAL` stage and applied to each spell's characteristics.
//!
//! [`Active::collect`] walks the battlefield's slots once and keeps, for
//! each permanent whose face has a cost modifier and whose controller's
//! relation to the caster the modifier names, where to find the modifier
//! (card, face, index) and the context its filter reads (the permanent's
//! controller and object). It keeps at most [`MAX_ACTIVE`]: a seventeenth
//! is a counted capacity stall (D6). [`Active::apply`] tests the spell's
//! candidate against each and sums the pips of the ones that pass, ready
//! for [`crate::cost::total`], which applies 118.7a to 118.7d.
//!
//! Cost: with no program modifier, `has_cost_mods` is one read and the
//! walk is skipped. Otherwise one walk of the battlefield per listing, then
//! one filter test per kept row per listed card.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::costmod::flag;
use gx_prog::filter::{self as pf, Candidate, FilterCx, sig};
use gx_prog::spell::{Pips, Spell};
use gx_state::journal::{Capacity, CapacityExceeded, FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::ce::part::level_src;
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, Program, ViewId, seat_bit};

use super::super::{Ctx, FrameRef, GameStore, StepError, stall};
use super::Listing;
use crate::chosen::Marks;

/// The most modifiers kept for one caster.
pub(super) const MAX_ACTIVE: usize = 16;

/// The signature `status` bits of a spell on the stack (`chars` layer 0):
/// a spell, and a card.
const SPELL_CARD: u64 = 1 << 11 | 1 << pf::status::CARD;

/// Where one active modifier is, and what its filter reads: its permanent's
/// card, its face and index (`meta`, face in the low nibble), the permanent's
/// controller, its per-counter multiplier (`scale`, 1 when constant) and, for
/// a filter that reads the permanent's choice, the marks it made as it entered
/// (`chosen`, CR 607.2, 601.2f). A row's filter never reads its source object
/// (compile refuses one that does), so the permanent itself is not kept.
#[derive(Clone, Copy, Default)]
struct Row {
    card: u16,
    meta: u8,
    ctl: u8,
    scale: u8,
    chosen: Marks,
}

/// The cost modifiers that apply to one caster's spells.
pub(super) struct Active {
    n: usize,
    rows: [Row; MAX_ACTIVE],
    /// Some kept filter tests a subtype, so candidates fill them.
    subtypes: bool,
    /// Some kept filter tests the commander marker (CR 903.3), so candidates
    /// read it.
    commanders: bool,
    /// Some kept filter tests the zone the spell is cast from (CR 601.2a), so
    /// candidates are given it.
    cast_from: bool,
}

/// `sig` with the zone code `from` set as the zone a spell is cast from
/// ([`sig::CAST_FROM`], CR 601.2a), and, given a card's `owner`, that seat as its
/// owner: a card in a hand or a graveyard is its owner's (CR 404.1, 108.3), which
/// is not the caster's when a graveyard of another player is cast from.
fn with_origin(sig: u128, from: u8, owner: Option<u8>) -> u128 {
    let from_bits = if gx_state::mutant::on("cast-from-of-cost-ignored") {
        0x7f
    } else {
        1u128 << from
    };
    let sig = sig | from_bits << sig::CAST_FROM;
    match owner {
        Some(o) => {
            (sig & !(0xff << sig::OWNER)) | u128::from(seat_bit(usize::from(o))) << sig::OWNER
        }
        None => sig,
    }
}

/// `sig` of the card in `slot`, with the zone it would be cast from and its owner (CR 601.2a, 404.1).
fn listing_origin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    reads: bool,
    slot: u16,
    sig: u128,
) -> u128 {
    if !reads {
        return sig;
    }
    let r = cx.g.regions();
    match r.slots.get(usize::from(slot)) {
        Some(s) => match crate::target::code_of(s.zone, r.n) {
            Some(from) => with_origin(sig, from, Some(s.owner())),
            None => sig,
        },
        None => sig,
    }
}

impl Active {
    /// No modifier.
    pub(super) const NONE: Active = Active {
        n: 0,
        rows: [Row {
            card: 0,
            meta: 0,
            ctl: 0,
            scale: 0,
            chosen: Marks::EMPTY,
        }; MAX_ACTIVE],
        subtypes: false,
        commanders: false,
        cast_from: false,
    };

    /// The modifiers that change what `caster` pays (CR 601.2f): those of
    /// battlefield permanents, not phased out (CR 702.26b), that have not
    /// lost all abilities (CR 613.1f), whose controller (layer 2) is
    /// `caster` for a "you" modifier or another seat for an "opponents" one.
    pub(super) fn collect<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        caster: u8,
        a: &mut Active,
    ) -> Result<(), StepError> {
        let prog = cx.env.derive.prog;
        cx.pull(ViewId::Chars)?;
        let v = cx.d.view();
        let copies = chars::copies(v.ce_orders);
        let r = cx.g.regions();
        let bf = zone::battlefield(r.n);
        let (first, mut typed) = (a.n, false);
        for &si in zone::segment(r.order, r.zones, r.index, bf) {
            let Some(s) = r.slots.get(usize::from(si)) else {
                continue;
            };
            if s.status & status::PHASED_OUT != 0 {
                continue;
            }
            let Some((card, face)) = chars::ability_face(prog, copies, s, v.chars, usize::from(si))
            else {
                continue;
            };
            let mods = prog.cost_mods(card, face);
            if mods.is_empty() {
                continue;
            }
            let Some(e) = chars::get(&v, usize::from(si)) else {
                continue;
            };
            if e.flags & ch_flag::LOST_ALL != 0 {
                continue;
            }
            let ctl = e.controller();
            let mine = if ctl == caster {
                flag::YOU
            } else {
                flag::OPPONENTS
            };
            let level = chars::level_of(prog, s.ctl_base);
            for (at, m) in mods.iter().enumerate() {
                // CR 717.2a: a Class level gates each modifier.
                if m.flags & mine == 0
                    || !chars::record_active(
                        prog,
                        level,
                        (card, face),
                        level_src::COST_MOD,
                        at as u8,
                    )
                {
                    continue;
                }
                // CR 601.2f, 122.1: a per-counter modifier scales its pips by
                // the count of that counter kind on its source permanent; zero
                // counters contribute nothing.
                let scale = if m.per_type != 0 {
                    // CR 702.41a: counted below, from the battlefield, once.
                    typed = true;
                    0
                } else if m.per_counter == 0 {
                    1
                } else {
                    let n = gx_view::sba_cand::counters_in(r.counter_spill, s, m.per_counter);
                    if n == 0 {
                        continue;
                    }
                    u8::try_from(n).unwrap_or(u8::MAX)
                };
                let Some(slot) = a.rows.get_mut(a.n) else {
                    return Err(stall(CapacityExceeded {
                        what: Capacity::Pool,
                        need: a.n as u32 + 1,
                        free: MAX_ACTIVE as u32,
                    }));
                };
                *slot = Row {
                    card,
                    meta: face | (at as u8) << 4,
                    ctl,
                    scale,
                    chosen: if m.filter.reads_chosen()
                        && !gx_state::mutant::on("second-linked-reader-unread")
                    {
                        // CR 607.2: "of the chosen type" reads what this
                        // permanent chose as it entered.
                        let obj = ObjRef {
                            slot: si,
                            incarnation: s.incarnation,
                        };
                        crate::chosen::marks_in(r.links, r.links_free, obj.to_u32())
                    } else {
                        Marks::EMPTY
                    },
                };
                a.n += 1;
                a.subtypes |= m.filter.reads_subtypes();
                a.commanders |= m.filter.reads_commander();
                a.cast_from |= m.filter.reads_cast_from();
            }
        }
        if typed {
            Self::count_typed(cx, first, a)?;
        }
        Ok(())
    }

    /// CR 601.2f, 702.41a: each kept row from `first` on whose modifier counts a card
    /// type ("spells you cast have affinity for artifacts") takes, as its scale, the
    /// phased-in permanents of those types its controller controls: one walk of the
    /// battlefield for all of them.
    fn count_typed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        first: usize,
        a: &mut Active,
    ) -> Result<(), StepError> {
        let prog = cx.env.derive.prog;
        cx.pull(ViewId::Chars)?;
        let v = cx.d.view();
        let r = cx.g.regions();
        let any_controller = gx_state::mutant::on("granted-affinity-counts-every-controller");
        let bf = zone::battlefield(r.n);
        for &si in zone::segment(r.order, r.zones, r.index, bf) {
            let Some(s) = r.slots.get(usize::from(si)) else {
                continue;
            };
            let Some(e) = chars::get(&v, usize::from(si)) else {
                continue;
            };
            if s.status & status::PHASED_OUT != 0 {
                continue;
            }
            let types = chars::types(&e);
            for row in a.rows.iter_mut().take(a.n).skip(first) {
                let per = prog
                    .cost_mods(row.card, row.meta & 15)
                    .get(usize::from(row.meta >> 4))
                    .map_or(0, |m| m.per_type);
                if per & types != 0 && (e.controller() == row.ctl || any_controller) {
                    row.scale = row.scale.saturating_add(1);
                }
            }
        }
        Ok(())
    }

    /// Whether a kept filter reads the commander marker or the zone a spell is cast from,
    /// so two copies of a card are not priced alike (CR 903.3, 601.2a).
    fn per_zone(&self) -> bool {
        self.commanders || self.cast_from
    }

    /// Whether no modifier applies.
    pub(super) fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// The (increase, reduction, coloured-only reduction) pips of the
    /// modifiers whose filter the spell `c` passes (CR 601.2f, 118.7).
    pub(super) fn apply(
        &self,
        prog: &dyn Program,
        c: &Candidate,
        entry: Option<&gx_state::store::d06_layers::ChEntry>,
    ) -> (Pips, Pips, Pips) {
        let (mut inc, mut red, mut only): (Pips, Pips, Pips) = ([0; 8], [0; 8], [0; 8]);
        for r in self.rows.iter().take(self.n) {
            let Some(m) = prog
                .cost_mods(r.card, r.meta & 15)
                .get(usize::from(r.meta >> 4))
            else {
                continue;
            };
            let mut fx = FilterCx {
                controller: r.ctl,
                source: 0,
                attached: 0,
                source_card: 0,
                ..FilterCx::default()
            };
            crate::chosen::set_cx(&mut fx, r.chosen);
            // CR 205.3m, 702.73a: every creature type (layer-4 flag on the stack,
            // changeling keyword in hand); skip the copy and lookup otherwise.
            let all_creature = match entry {
                Some(e) => e.flags & ch_flag::ALL_CREATURE_TYPES != 0,
                None => c.sig & (u128::from(chars::kw::CHANGELING) << sig::KEYWORDS) != 0,
            };
            let expanded;
            let cand = if m.filter.reads_subtypes() && all_creature {
                expanded = Candidate {
                    subtypes: chars::filter_subtypes(prog, c.subtypes, true, &m.filter),
                    ..*c
                };
                &expanded
            } else {
                c
            };
            if !pf::test(&m.filter, cand, &fx) {
                continue;
            }
            let to = if m.flags & flag::INCREASE != 0 {
                &mut inc
            } else if m.flags & flag::COLOURED_ONLY != 0 {
                &mut only
            } else {
                &mut red
            };
            if r.scale == 1 {
                for (t, p) in to.iter_mut().zip(m.pips) {
                    *t = t.saturating_add(p);
                }
            } else {
                for (t, p) in to.iter_mut().zip(m.pips) {
                    *t = t.saturating_add(p.saturating_mul(r.scale));
                }
            }
        }
        (inc, red, only)
    }

    /// The candidate of a spell not yet cast: face `face` of card `card`
    /// as `caster` would cast it (or face-down profile `face_down`, CR 708.2a),
    /// with derived all-zone CDA power/toughness `chars_pt` when available
    /// (CR 604.3, 613.4a, 601.2f), the slot's commander marker `commander`
    /// (CR 903.3), and the signature of a card spell on the stack under
    /// `caster`'s control.
    pub(super) fn face_candidate(
        &self,
        prog: &dyn Program,
        caster: u8,
        (card, face): (u16, u8),
        face_down: Option<u8>,
        chars_pt: Option<(i16, i16)>,
        commander: bool,
    ) -> Candidate {
        face_candidate(
            prog,
            caster,
            (card, face),
            face_down,
            chars_pt,
            commander,
            self.subtypes,
        )
    }

    /// The candidate of the spell `o` on the stack: its `chars` entry
    /// (CR 601.2f reads the characteristics it has now).
    pub(super) fn object_candidate<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        o: ObjRef,
    ) -> Result<(Candidate, Option<gx_state::store::d06_layers::ChEntry>), StepError> {
        cx.pull(ViewId::Chars)?;
        let prog = cx.env.derive.prog;
        let v = cx.d.view();
        let Some(e) = chars::get(&v, usize::from(o.slot)) else {
            return Ok((Candidate::default(), None));
        };
        let cand = Candidate {
            sig: u128::from_le_bytes(e.signature),
            power: e.power,
            toughness: e.toughness,
            mana_value: e.mana_value,
            subtypes: if self.subtypes {
                chars::subtypes(prog, &e)
            } else {
                [0; gx_prog::filter::OBJECT_SUBTYPE_CELLS]
            },
            obj: o.to_u32(),
            // CR 903.3: the spell's slot keeps the marker on the stack.
            commander: self.commanders
                && cx
                    .g
                    .regions()
                    .slots
                    .get(usize::from(o.slot))
                    .is_some_and(chars::is_commander),
            // A spell on the stack is not attacking (CR 508.1b).
            defender: pf::defender::NONE,
            // CR 122.1: a cost modifier's filter compiles no counters atom.
            counters: 0,
            printed: 0,
            turn_history: 0,
            attached_to: 0,
            worn: 0,
            family: 0,

            // These sites compile no name atom: a name is not read.
            name: 0,
        };
        Ok((cand, Some(e)))
    }
}

/// The candidate of a spell not yet cast: face `face` of card `card` as
/// `caster` would cast it (or face-down profile `face_down`, CR 708.2a), with
/// optional derived all-zone CDA power/toughness `chars_pt` (CR 604.3, 613.4a),
/// commander marker `commander` (CR 903.3), and printed subtypes when `subtypes`
/// is true.
pub(super) fn face_candidate(
    prog: &dyn Program,
    caster: u8,
    (card, face): (u16, u8),
    face_down: Option<u8>,
    chars_pt: Option<(i16, i16)>,
    commander: bool,
    subtypes: bool,
) -> Candidate {
    let f = match face_down {
        Some(profile) => prog.face_down(profile),
        None => prog.face(card, face),
    };
    let (power, toughness) = match (face_down, chars_pt) {
        (None, Some(pt)) => pt,
        _ => (f.power, f.toughness),
    };
    let at = |v: u64, lo: u32| u128::from(v) << lo;
    let seat = u64::from(seat_bit(usize::from(caster)));
    let signature = at(u64::from(f.types), sig::TYPES)
        | at(u64::from(f.supertypes), sig::SUPER)
        | at(chars::colour_byte(u64::from(f.colours)), sig::COLOURS)
        | at(seat, sig::CTL)
        | at(seat, sig::OWNER)
        | at(u64::from(gx_view::ce::part::zone_bit::STACK), sig::ZONE)
        | at(SPELL_CARD, sig::STATUS)
        | at(f.keywords, sig::KEYWORDS);
    Candidate {
        sig: signature,
        power,
        toughness,
        mana_value: f.mana_value,
        subtypes: if subtypes && face_down.is_none() {
            gx_prog::filter::object_subtypes(prog.subtypes(card, face))
        } else {
            [0; gx_prog::filter::OBJECT_SUBTYPE_CELLS]
        },
        obj: 0,
        commander,
        // A spell on the stack is not attacking (CR 508.1b).
        defender: pf::defender::NONE,
        // CR 122.1: a site that compiles no counters atom (`filter::compile`
        // refuses `engine:counter filter site`) reads no count.
        counters: 0,
        printed: 0,
        turn_history: 0,
        attached_to: 0,
        worn: 0,
        family: 0,

        // These sites compile no name atom: a name is not read.
        name: 0,
    }
}

/// Candidate for a static spell-filter check on face `(card, face)` before it
/// is on the stack, filling subtypes, CDA P/T, and changeling / all-creature
/// types when `filter` reads subtypes (CR 205.3m, 601.3, 601.3e, 702.73a).
pub(super) fn filter_candidate(
    prog: &dyn Program,
    caster: u8,
    (card, face): (u16, u8),
    entry: Option<gx_state::store::d06_layers::ChEntry>,
    filter: &pf::Filter,
) -> Candidate {
    let subs = filter.reads_subtypes();
    let pt = entry.map(|e| (e.power, e.toughness));
    let mut cand = face_candidate(prog, caster, (card, face), None, pt, false, subs);
    if subs {
        let base = match entry {
            Some(e) if e.flags & ch_flag::SUBTYPES != 0 => e.subtypes,
            _ => cand.subtypes,
        };
        let all_creature = match entry {
            Some(e) => e.flags & ch_flag::ALL_CREATURE_TYPES != 0,
            None => cand.sig & (u128::from(chars::kw::CHANGELING) << sig::KEYWORDS) != 0,
        };
        cand.subtypes = chars::filter_subtypes(prog, base, all_creature, filter);
    }
    cand
}

/// The (increase, reduction, coloured-only reduction) pips of the spell `o`
/// on the stack, read at stage `TOTAL` (CR 601.2f): its controller is the
/// caster. Zero, with one program read, when the program has no cost modifier.
pub(super) fn at_total<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Result<(Pips, Pips, Pips), StepError> {
    let from = cx.read(f.at as usize + super::FROM, 1) as u8;
    let (inc, mut red, only) = battlefield_at_total(cx, o, from)?;
    // 601.2f, 708.2a: the spell's own "costs {N} less" joins the battlefield's
    // (absent on a face-down spell, which has no abilities).
    if cx.env.has_casting
        && let Some((seat, card, face)) =
            cx.g.regions()
                .slots
                .get(usize::from(o.slot))
                .filter(|s| s.status & status::FACE_DOWN == 0)
                .map(|s| (s.controller(), s.card, s.face))
    {
        let own = super::origin::own_reduction(cx, seat, o.slot, (card, face))?;
        for (r, p) in red.iter_mut().zip(own) {
            *r = r.saturating_add(p);
        }
    }
    Ok((inc, red, only))
}

/// [`at_total`]'s modifiers of the battlefield's statics alone.
fn battlefield_at_total<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    from: u8,
) -> Result<(Pips, Pips, Pips), StepError> {
    let prog = cx.env.derive.prog;
    if !prog.has_cost_mods() {
        return Ok(([0; 8], [0; 8], [0; 8]));
    }
    let caster =
        cx.g.regions()
            .slots
            .get(usize::from(o.slot))
            .map_or(0, |s| s.controller());
    let mut active = Active::NONE;
    Active::collect(cx, caster, &mut active)?;
    if active.is_empty() {
        return Ok(([0; 8], [0; 8], [0; 8]));
    }
    let (mut c, e) = active.object_candidate(cx, o)?;
    if active.cast_from {
        // CR 601.2a: the zone the cast frame names.
        c.sig = with_origin(c.sig, from, None);
    }
    Ok(active.apply(prog, &c, e.as_ref()))
}

/// Options describing the candidate cast [`pays`] evaluates.
#[derive(Clone, Copy)]
pub(super) struct PayOpt {
    /// Commander cast from the command zone (adds commander tax, CR 903.8).
    pub command: bool,
    /// Face-down profile if casting face down (CR 708.2a, 708.4).
    pub face_down: Option<u8>,
    /// Whether the spell's cost is its printed mana cost (so printed `flex_pips` apply).
    pub printed_cost: bool,
}

/// Derived `(power, toughness)` from `chars` (already pulled by
/// [`Active::collect`]) for a face-up card evaluated on its current face
/// (`s.face == face`), so all-zone counted P/T CDAs agree with `stage::TOTAL`
/// (CR 604.3, 613.4a, 601.2f).
fn chars_pt<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    face: u8,
    face_down: Option<u8>,
) -> Option<(i16, i16)> {
    if face_down.is_some() {
        return None;
    }
    let same_face =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .is_some_and(|s| s.face == face);
    if !same_face {
        return None;
    }
    chars::get(&cx.d.view(), usize::from(slot)).map(|e| (e.power, e.toughness))
}

/// Whether `seat` can pay for the card in `slot` (card `card`, face
/// `face`) under the battlefield's cost modifiers (CR 601.2f, 601.2g,
/// 118.7), as the tail of `castable_card` answers it for a program with
/// none: the locked total with the modifiers (collected once per listing
/// into `memo`), and for a commander cast from the command zone the tax
/// after them (903.8).
#[inline(never)]
pub(super) fn pays<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    slot_card_face: (u16, u16, u8),
    spell: &Spell<'_>,
    opt: PayOpt,
) -> Result<bool, StepError> {
    pays_with(cx, memo, seat, slot_card_face, spell, (opt, &[0; 8]))
}

/// [`pays`] with `more` joined to the spell's own reduction: the reduction a
/// chosen target would add (CR 601.2c, 601.2f), for the target stage's test.
#[inline(always)]
pub(super) fn pays_with<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    spell: &Spell<'_>,
    (opt, more): (PayOpt, &Pips),
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    if !memo.has_pot() {
        memo.fill_pot(cx, seat)?;
        Active::collect(cx, seat, memo.active.insert(Active::NONE))?;
    }
    // 903.8, 601.2f: the commander tax is an additional cost, in the total
    // before reductions.
    let tax = if opt.command {
        super::super::commander::tax(cx.g, slot)
    } else {
        0
    };
    let base = super::total::with_generic(spell.cost, tax);
    // 601.2f, 708.2a: the spell's own "costs {N} less" joins the battlefield's
    // (absent on a face-down cast).
    let own = if opt.face_down.is_some() {
        [0; 8]
    } else {
        let mut own = super::origin::listed_reduction(cx, seat, slot, (card, face))?;
        for (r, p) in own.iter_mut().zip(more) {
            *r = r.saturating_add(*p);
        }
        own
    };
    let (inc, red, only) = match memo.active.as_ref().filter(|a| !a.is_empty()) {
        Some(active) => {
            let is_cmdr = active.commanders
                && cx
                    .g
                    .regions()
                    .slots
                    .get(usize::from(slot))
                    .is_some_and(chars::is_commander);
            let pt = chars_pt(cx, slot, face, opt.face_down);
            let mut c = active.face_candidate(prog, seat, (card, face), opt.face_down, pt, is_cmdr);
            c.sig = listing_origin(cx, active.cast_from, slot, c.sig);
            let (inc, mut red, only) = active.apply(prog, &c, None);
            for (r, p) in red.iter_mut().zip(own) {
                *r = r.saturating_add(p);
            }
            (inc, red, only)
        }
        None => ([0; 8], own, [0; 8]),
    };
    // CR 903.3, 702.66a: when any modifier filters on commanderness, or the
    // card is in the graveyard (a delve copy there has one fewer card to exile
    // than a copy in hand), never share `memo.paid`; nor does what another way
    // to cast the card costs (CR 118.9): a second copy reads the printed cost's.
    let in_yard = cx.env.has_casting
        && super::delve::has_delve(prog, card, face)
        && cx
            .g
            .regions()
            .slots
            .get(usize::from(slot))
            .is_some_and(|s| s.zone == gx_state::zone::graveyard(usize::from(seat)));
    let other_way = !opt.printed_cost && !gx_state::mutant::on("other-ways-answer-kept");
    // CR 601.2a: a modifier of the zone a spell is cast from makes two copies of a card
    // in different zones differ in cost.
    let skip_memo =
        opt.command || in_yard || other_way || memo.active.as_ref().is_some_and(Active::per_zone);
    if FLEX
        && opt.face_down.is_none()
        && opt.printed_cost
        && let Some(ok) = super::flex::listing_pays(
            cx,
            seat,
            (slot, card, face),
            spell,
            memo.supply(),
            (&inc, &red, &only),
            opt.command,
        )
    {
        if !skip_memo {
            memo.paid = Some((card, face, ok));
        }
        return Ok(ok);
    }
    let total = crate::cost::total_any(&base, &[spell.additional], &inc, (&only, &red));
    let admit = super::super::admit::listing_spell(cx, (card, face), opt.face_down);
    let ok = if opt.face_down.is_some() {
        memo.pays(&total, admit)
    } else {
        memo.pays(&total, admit)
            || (cx.env.has_casting
                && super::convoke::pays_slow_skip(
                    cx,
                    (seat, Some(slot)),
                    (card, face),
                    memo.supply(),
                    &total,
                    admit,
                )?)
    };
    if !skip_memo {
        memo.paid = Some((card, face, ok));
    }
    Ok(ok)
}
