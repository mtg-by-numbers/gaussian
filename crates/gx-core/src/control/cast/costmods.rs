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
//! A change of what activated abilities cost ([`flag::ABILITIES`]) is found by the same walk ([`each_source`]) and
//! read by [`abilities`].
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::costmod::flag;
use gx_prog::filter::{self as pf, Candidate, FilterCx, sig};
use gx_prog::spell::{Pips, Spell};
use gx_state::event::emit::commander as cmdr;
use gx_state::event::{RegionsRef, counter};
use gx_state::journal::{Capacity, CapacityExceeded, FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone::{self, status};
use gx_view::ce::part::{layout, level_src};
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, Program, ViewId, seat_bit};

use super::super::{Ctx, FrameRef, GameStore, StepError, player_rules, stall};
use super::Listing;
pub(in crate::control) mod abilities;
pub(super) mod by_x;
pub(in crate::control) mod eased;
mod targeting;
pub(super) mod taxed;
pub(super) mod typed;
use super::origin_sig::{listing_origin, with_origin};
use crate::chosen::Marks;
use crate::exec::faces::SPELL_TYPES;
pub(in crate::control) use typed::as_spell;
use typed::{chars_pt, is_commander, slot_obj, source_ctl, source_face};

/// The most modifiers kept for one caster.
pub(super) const MAX_ACTIVE: usize = 16;

/// The face of a [`Row`] whose `card` is the routine of a static ability an effect gives a player
/// (`player_rules::seat_records`).
const SEAT_FACE: u8 = 15;

/// The signature `status` bits of a spell on the stack (`chars` layer 0):
/// a spell, and a card.
const SPELL_CARD: u64 = 1 << 11 | 1 << pf::status::CARD;

/// Where one active modifier is, and what its filter reads: its permanent's
/// card, its face and index (`meta`, face in the low nibble), the permanent's
/// controller, its per-counter multiplier (`scale`, 1 when constant) and, for
/// a filter that reads the permanent's choice, the marks it made as it entered
/// (`chosen`, CR 607.2, 601.2f). Only a [`flag::TARGETING`] row's filter reads its source object
/// ("that target this creature"; compile refuses any other), found by its slot.
#[derive(Clone, Copy, Default)]
struct Row {
    /// The slot of the source, for a modifier that spares its own source ([`flag::OTHER`]) or
    /// reads it as a target ([`flag::TARGETING`]).
    slot: u16,
    card: u16,
    meta: u8,
    ctl: u8,
    scale: u8,
    chosen: Marks,
}

/// The cost modifiers that apply to one caster's spells.
#[derive(Clone)]
pub(super) struct Active {
    n: usize,
    rows: [Row; MAX_ACTIVE],
    /// Some kept filter tests a subtype, so candidates fill them.
    subtypes: bool,
    /// Some kept filter tests the commander marker (CR 903.3), so candidates
    /// read it.
    commanders: bool,
    /// Some kept filter tests the zone the spell is cast from (CR 601.2a) or who
    /// owns it (CR 108.3), so candidates are given both.
    cast_from: bool,
    /// Some kept modifier spares its own source ([`flag::OTHER`]), so the
    /// candidate names the object a spell is (CR 601.2f).
    others: bool,
    /// Whether a target can make a spell cost more, and less ([`taxed::kind`]).
    by_target: u8,
    /// One bit for each row whose modifier holds under a condition that does not hold (CR 611.3a).
    off: u16,
    /// Some condition counts objects, or some row counts permanents by power or toughness, which can follow
    /// the cards in a hand or a graveyard (CR 604.3), so a card that is listed where it lies is judged with it on the
    /// stack (CR 601.2a, 601.2f).
    counts: bool,
    /// The player whose spells these change, for a modifier with a condition.
    caster: u8,
    /// Per row, how often a `flag::TARGETING` one applies for the spell's targets (CR 601.2f).
    pub(super) hits: targeting::Hits,
}

/// How many counters of kind `k` the modifier `m` of source `s` counts: those on the source, or
/// with `PER_SEAT_COUNTER` those `caster` has (CR 122.1).
fn counters_of(
    m: &gx_prog::costmod::CostMod,
    r: &RegionsRef<'_>,
    (s, caster): (&gx_state::store::d01_store_identity_zones::Slot, u8),
    k: u8,
) -> u32 {
    if m.flags & flag::PER_SEAT_COUNTER != 0 {
        return counter::of_seat(r.seats, r.seat_facts, usize::from(caster), k).into();
    }
    gx_view::sba_cand::counters_in(r.counter_spill, s, k)
}

/// How many times the pips of `m` apply (CR 601.2f), or `None` when they
/// apply never: 1 for a constant; the counters of its kind on its source or its controller
/// (`counters`, CR 122.1); the casts of a commander from the command zone
/// committed so far, the one being paid for not among them until 601.2i
/// (CR 903.8); 0 for a count of permanents (a card type or a filter), made
/// later in one walk (`typed`, CR 601.2f, 702.41a).
fn scale_of(
    m: &gx_prog::costmod::CostMod,
    casts: u32,
    typed: &mut bool,
    counters: impl FnOnce(u8) -> u32,
) -> Option<u8> {
    if typed::counted_later(m) {
        *typed = true;
        return Some(0);
    }
    let n = match (m.flags & flag::PER_CMDR_CAST != 0, m.per_counter) {
        (true, _) => casts,
        (false, 0) => return Some(1),
        (false, k) => counters(k),
    };
    (n != 0).then(|| u8::try_from(n).unwrap_or(u8::MAX))
}

/// Whose spells a modifier must name to change the caster's: its controller's own, or an opponent's.
const fn side(own: bool) -> u16 {
    if own { flag::YOU } else { flag::OPPONENTS }
}

/// CR 601.2f, 601.2i: whether the caster's next spell of the kind `m` counts is the one of the
/// turn that `m` changes: the spell being paid for is not yet among those cast. Always for a
/// modifier that counts none.
fn is_nth(m: &gx_prog::costmod::CostMod, tallies: Option<&[u16; 64]>) -> bool {
    if m.nth == 0 || gx_state::mutant::on("nth-spell-cost-changes-every-spell") {
        return true;
    }
    let cast = tallies.and_then(|t| t.get(usize::from(m.tally)));
    cast.is_some_and(|&n| u32::from(n) + 1 == u32::from(m.nth))
}

/// CR 607.2: "of the chosen type" reads what the source (slot, incarnation) chose as it entered.
fn chosen_of(
    from: &gx_view::chars::chosen::Choices<'_>,
    m: &gx_prog::costmod::CostMod,
    (slot, incarnation): (u16, u16),
) -> Marks {
    if m.filter.reads_chosen() && !gx_state::mutant::on("second-linked-reader-unread") {
        let obj = ObjRef { slot, incarnation };
        crate::chosen::marks_of(from, obj.to_u32())
    } else {
        Marks::EMPTY
    }
}

impl Row {
    /// Whether the power of its source counts `m`, its modifier: that of an effect kept its number.
    fn of_power(&self, m: &gx_prog::costmod::CostMod) -> bool {
        m.flags & flag::PER_NUMBER != 0 && self.meta & 15 != SEAT_FACE
    }

    /// The modifier the row names, whichever kind of source it has.
    #[inline]
    fn of<'p>(&self, prog: &'p dyn Program) -> Option<&'p gx_prog::costmod::CostMod> {
        let face = self.meta & 15;
        let mods = if face == SEAT_FACE {
            prog.granted_static(self.card)
                .map_or(&[][..], |g| g.cost_mods)
        } else {
            prog.cost_mods(self.card, face)
        };
        mods.get(usize::from(self.meta >> 4))
    }

    /// Whether the filter of `m`, the modifier the row names, passes the spell `c` with the entry `entry`.
    #[inline]
    fn covers(
        &self,
        prog: &dyn Program,
        m: &gx_prog::costmod::CostMod,
        c: &Candidate,
        entry: Option<&ChEntry>,
        family_face: Option<(u16, u8)>,
    ) -> bool {
        let mut fx = FilterCx {
            controller: self.ctl,
            source: 0,
            attached: 0,
            source_card: 0,
            ..FilterCx::default()
        };
        crate::chosen::set_cx(&mut fx, self.chosen);
        // CR 205.3m, 702.73a: every creature type (layer-4 flag on the stack,
        // changeling keyword in hand); skip the copy and lookup otherwise.
        let all_creature = match entry {
            Some(e) => e.flags & ch_flag::ALL_CREATURE_TYPES != 0,
            None => c.sig & (u128::from(chars::kw::CHANGELING) << sig::KEYWORDS) != 0,
        };
        let expanded;
        let family;
        let cand = if m.filter.reads_subtypes() && all_creature {
            expanded = Candidate {
                subtypes: chars::filter_subtypes(prog, c.subtypes, true, &m.filter),
                ..*c
            };
            &expanded
        } else if m.filter.reads_family()
            && let Some((card, face)) = family_face
            && !gx_state::mutant::on("cost-filter-family-unread")
        {
            family = Candidate {
                family: chars::face_family(prog, &m.filter, card, face),
                ..*c
            };
            &family
        } else {
            c
        };
        pf::test(&m.filter, cand, &fx)
    }

    /// CR 601.2f: "other" spells exclude the card that works the modifier,
    /// which is the same object wherever it is (a card in the command zone
    /// is the spell once cast, CR 903.8): whether `c` is that card's spell.
    fn spares(&self, flags: u16, c: &Candidate) -> bool {
        flags & flag::OTHER != 0
            && c.obj != 0
            && ObjRef::from_u32(c.obj).slot == self.slot
            && !gx_state::mutant::on("other-spell-includes-its-own-source")
    }
}

/// Calls `f` with every modifier of a source that works now and that `wants` takes with the source's controller,
/// in zone order, and its place and source: a permanent phased in with its abilities, at the Class level the
/// modifier needs (CR 717.2a), or a card in the command zone.
fn each_source(
    prog: &dyn Program,
    v: &gx_view::derive::View<'_>,
    r: &RegionsRef<'_>,
    wants: impl Fn(&gx_prog::costmod::CostMod, u8) -> bool,
    mut f: impl FnMut(
        Row,
        &gx_state::store::d01_store_identity_zones::Slot,
        &gx_prog::costmod::CostMod,
    ) -> Result<(), StepError>,
) -> Result<(), StepError> {
    let copies = chars::copies(v.ce_orders);
    let mask = (!copies)
        .then(|| prog.card_masks().map(|m| m.cost_mods))
        .flatten();
    let bf = zone::battlefield(r.n);
    // CR 113.6b, 903.6: a card in the command zone works the modifiers
    // that say so too, and a source there has no controller, so its owner
    // is who they count for (CR 113.8). The abilities of an instant or sorcery work while it is
    // on the stack and nowhere else (CR 113.6).
    let segs = [
        (SourceIn::Field, bf),
        (SourceIn::Command, zone::command(r.n)),
        (SourceIn::Stack, zone::stack(r.n)),
    ];
    for (place, at) in segs {
        for &si in zone::segment(r.order, r.zones, r.index, at) {
            let Some(s) = r.slots.get(usize::from(si)) else {
                continue;
            };
            // An ability on the stack has the card of its source, and is no spell (CR 113.3b, 113.3c).
            if s.status & status::PHASED_OUT != 0
                || place == SourceIn::Stack && s.stack_source != 0
                || mask.is_some_and(|b| !gx_view::ce::part::CardMasks::has(b, s.card))
            {
                continue;
            }
            let in_command = place == SourceIn::Command;
            let Some(cf) = source_face(prog, (copies, v), (s, si), in_command) else {
                continue;
            };
            // Engine point (CR 113.6, wrong): a spell on the stack works none.
            if place == SourceIn::Stack
                && (prog.face(cf.0, cf.1).types & SPELL_TYPES == 0
                    || gx_state::mutant::on("spells-on-the-stack-tax-nothing"))
            {
                continue;
            }
            each_of_face((prog, v), (s, si, place), cf, &wants, &mut f)?;
        }
    }
    if gx_state::event::emit::patch::any_part(r.patches_free) {
        // CR 702.140e: a merged permanent has the modifiers of every component.
        let field = zone::segment(r.order, r.zones, r.index, bf);
        let merged = |&si: &u16| {
            let s = r.slots.get(usize::from(si))?;
            (s.status & status::PHASED_OUT == 0).then_some((s, si))
        };
        for (s, si) in field.iter().filter_map(merged) {
            let faces = (copies, r.patches);
            for cf in chars::lower_ability_faces(prog, faces, s, v.chars, usize::from(si)) {
                each_of_face((prog, v), (s, si, SourceIn::Field), cf, &wants, &mut f)?;
            }
        }
    }
    Ok(())
}

/// Where the source of a modifier is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SourceIn {
    Field,
    Command,
    Stack,
}

/// [`each_source`] for face `card`, `face` of the source `s` in slot `si`.
#[inline(always)]
fn each_of_face(
    (prog, v): (&dyn Program, &gx_view::derive::View<'_>),
    (s, si, place): (
        &gx_state::store::d01_store_identity_zones::Slot,
        u16,
        SourceIn,
    ),
    (card, face): (u16, u8),
    wants: &impl Fn(&gx_prog::costmod::CostMod, u8) -> bool,
    f: &mut impl FnMut(
        Row,
        &gx_state::store::d01_store_identity_zones::Slot,
        &gx_prog::costmod::CostMod,
    ) -> Result<(), StepError>,
) -> Result<(), StepError> {
    let mods = prog.cost_mods(card, face);
    if mods.is_empty() {
        return Ok(());
    }
    // Only a source with modifiers reads its controller and LOST_ALL.
    let Some(ctl) = source_ctl(v, (s, si), place == SourceIn::Command) else {
        return Ok(());
    };
    let level = chars::level_of(prog, s.ctl_base);
    for (at, m) in mods.iter().enumerate() {
        // Only a modifier that names the command zone works from it.
        if place == SourceIn::Command && m.flags & flag::COMMAND == 0
            || !wants(m, ctl)
            || !chars::record_active(prog, level, (card, face), level_src::COST_MOD, at as u8)
        {
            continue;
        }
        let row = Row {
            slot: si,
            card,
            meta: face | (at as u8) << 4,
            ctl,
            ..Row::default()
        };
        f(row, s, m)?;
    }
    Ok(())
}

impl Active {
    /// No modifier.
    pub(super) const NONE: Active = Active {
        n: 0,
        rows: [Row {
            slot: 0,
            card: 0,
            meta: 0,
            ctl: 0,
            scale: 0,
            chosen: Marks::EMPTY,
        }; MAX_ACTIVE],
        subtypes: false,
        commanders: false,
        cast_from: false,
        others: false,
        by_target: 0,
        off: 0,
        counts: false,
        caster: 0,
        hits: [0; MAX_ACTIVE],
    };

    /// Collects into `dst` when `None`, leaving `dst` untouched on error so
    /// speculative prechecks never surface a new capacity stall.
    pub(super) fn collect_if_ok<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        caster: u8,
        dst: &mut Option<Active>,
    ) {
        if dst.is_none() {
            let mut a = Active::NONE;
            if Self::collect(cx, caster, &mut a).is_ok() {
                *dst = Some(a);
            }
        }
    }

    /// The modifiers that change what `caster` pays (CR 601.2f).
    pub(super) fn collect<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        caster: u8,
        a: &mut Active,
    ) -> Result<(), StepError> {
        let prog = cx.env.derive.prog;
        cx.pull(ViewId::Chars)?;
        let v = cx.d.view();
        let r = cx.g.regions_ref();
        let (first, mut typed, mut gated) = (a.n, false, false);
        let mut casts = r
            .seats
            .get(usize::from(caster))
            .map_or(0, cmdr::total_casts);
        if gx_state::mutant::on("commander-cost-reads-the-tax") {
            casts *= 2; // wrong (CR 903.8): the tax of the casts, not their number
        }
        let nth = r.history.get(usize::from(caster));
        let wants = |m: &gx_prog::costmod::CostMod, ctl: u8| {
            m.flags & flag::ABILITIES == 0
                && (m.flags & side(ctl == caster) != 0
                    || m.grant != 0 && super::convoke::grant_any_controller())
                && is_nth(m, nth)
        };
        each_source(prog, &v, &r, wants, |mut row, s, m| {
            let held = |k| counters_of(m, &r, (s, caster), k);
            let Some(scale) = scale_of(m, casts, &mut typed, held) else {
                return Ok(());
            };
            row.scale = scale;
            row.chosen = chosen_of(
                &crate::chosen::choices_ref(&r),
                m,
                (row.slot, s.incarnation),
            );
            a.keep(row, m)?;
            gated |= m.when != 0;
            Ok(())
        })?;
        a.given(prog, &r, caster, &mut typed)?;
        if gated {
            a.caster = caster;
            Self::judge_conditions(cx, a);
        }
        if typed {
            Self::count_typed(cx, first, a)?;
        }
        Ok(())
    }

    /// Notes the rows whose modifier holds under a condition that does not hold now (CR 611.3a, 601.2f).
    /// The condition's "you" is the controller of the source (CR 109.5).
    #[inline(never)]
    fn judge_conditions<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        a: &mut Active,
    ) {
        let prog = cx.env.derive.prog;
        let v = cx.d.view();
        a.off = 0;
        for (i, row) in a.rows.iter().take(a.n).enumerate() {
            let Some(when) = row.of(prog).map(|m| m.when).filter(|&w| w != 0) else {
                continue;
            };
            let (card, face) = (row.card, row.meta & 15);
            // Engine point (CR 109.5): wrong, "your turn" is that of the player who casts.
            let you = match gx_state::mutant::on("cost-condition-is-the-casters") {
                true => a.caster,
                false => row.ctl,
            };
            // Engine point (CR 611.3a): wrong, the cost is changed although the condition does not hold.
            if !player_rules::stands(prog, cx.g, &v, (you, row.slot), (card, face), when)
                && !gx_state::mutant::on("static-cost-unconditional")
            {
                a.off |= 1 << i;
            }
            let k = gx_prog::player_rule::gate::index(when);
            let c = k.and_then(|k| prog.repl_cond(card, face, k));
            a.counts |= c.is_some_and(|(c, _)| {
                use gx_prog::spell::cond::{ACTIVE, MAX_SPEED, SOURCE};
                !matches!(c.kind, ACTIVE | MAX_SPEED | SOURCE)
            });
        }
    }

    /// Keeps the modifiers of spells `caster` casts that effects give players for a time
    /// (CR 611.2a, 601.2f).
    fn given(
        &mut self,
        prog: &dyn Program,
        r: &RegionsRef<'_>,
        caster: u8,
        typed: &mut bool,
    ) -> Result<(), StepError> {
        if !player_rules::can_give(prog) || gx_state::mutant::on("seat-cost-unread") {
            return Ok(());
        }
        for ctl in 0..r.n as u8 {
            for (c, card, g) in player_rules::seat_records(prog, (r.ce, r.ce_free), ctl) {
                let slot = ObjRef::from_u32(c.src).slot;
                let mods = (0u8..).zip(g.cost_mods);
                for (at, m) in mods.filter(|(_, m)| m.flags & side(ctl == caster) != 0) {
                    let scale = Self::given_scale(m, c.regs[0], typed);
                    let row = Row {
                        slot,
                        card,
                        meta: SEAT_FACE | at << 4,
                        ctl,
                        // CR 608.2h: the number that was found as the effect was made.
                        scale,
                        chosen: Marks::EMPTY,
                    };
                    self.keep(row, m)?;
                }
            }
        }
        Ok(())
    }

    /// Initial scale of a seat-given cost modifier (`typed` marks modifiers counted in one walk).
    fn given_scale(m: &gx_prog::costmod::CostMod, reg0: i16, typed: &mut bool) -> u8 {
        if m.flags & flag::PER_NUMBER != 0 {
            typed::times(reg0.into())
        } else if typed::counted_later(m) {
            // Engine point (CR 702.41a, 611.2a): wrong, seat-granted affinity is not counted.
            if !gx_state::mutant::on("seat-affinity-uncounted") {
                *typed = true;
            }
            0
        } else {
            1
        }
    }

    /// Keeps `row`, a place of the modifier `m`, and notes what its filter reads.
    fn keep(&mut self, row: Row, m: &gx_prog::costmod::CostMod) -> Result<(), StepError> {
        let Some(slot) = self.rows.get_mut(self.n) else {
            return Err(stall(CapacityExceeded {
                what: Capacity::Pool,
                need: self.n as u32 + 1,
                free: MAX_ACTIVE as u32,
            }));
        };
        *slot = row;
        self.n += 1;
        self.subtypes |= m.filter.reads_subtypes();
        self.commanders |= m.filter.reads_commander();
        // Engine point (CR 601.2f): wrong, a listed card is priced as if the player who casts it owned it.
        self.cast_from |= m.filter.reads_cast_from()
            || m.filter.reads_owner() && !gx_state::mutant::on("listed-owner-unread");
        self.others |= m.flags & flag::OTHER != 0;
        self.counts |= m.flags & flag::PER_FILTER != 0
            && m.counted.chars_reads & gx_state::event::chars_field::CHARS_PT != 0
            || row.of_power(m);
        self.by_target |= taxed::kind(m);
        Ok(())
    }

    /// Whether a kept filter reads the commander marker, the zone a spell is cast from or its owner, or a condition or
    /// a row counts what the card may be among, so two copies of a card are not priced alike (CR 903.3, 601.2a).
    fn per_zone(&self) -> bool {
        self.commanders || self.cast_from || self.counts
    }

    /// Whether no modifier applies.
    pub(super) fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// Whether some modifier lets permanents help to pay for spells (CR 702.51a).
    pub(super) fn grants(&self, prog: &dyn Program) -> bool {
        self.rows
            .iter()
            .take(self.n)
            .any(|r| r.of(prog).is_some_and(|m| m.grant != 0))
    }

    /// The first effect at index `from` or later that lowers the cost of `caster`'s next spell of a kind
    /// that `o`, their spell on the stack, is ([`flag::NEXT_SPELL`]), by the question [`Self::apply`] asks.
    pub(super) fn next_used<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (caster, o): (u8, ObjRef),
        mut from: usize,
    ) -> Result<Option<usize>, StepError> {
        let prog = cx.env.derive.prog;
        loop {
            let r = cx.g.regions();
            let next = player_rules::seat_records_at(prog, (r.ce, r.ce_free), caster)
                .filter(|&(k, _)| k >= from)
                .find_map(|(k, (_, card, g))| {
                    let of = |(_, m): &(u8, &gx_prog::costmod::CostMod)| {
                        m.flags & flag::NEXT_SPELL != 0 && m.flags & side(true) != 0
                    };
                    let (at, m) = (0u8..).zip(g.cost_mods).find(of)?;
                    Some((k, card, at, m))
                });
            let Some((k, card, at, m)) = next else {
                return Ok(None);
            };
            let mut a = Active::NONE;
            let row = Row {
                card,
                meta: SEAT_FACE | at << 4,
                ctl: caster,
                ..a.rows[0]
            };
            a.keep(row, m)?;
            let (c, e) = a.object_candidate(cx, o)?;
            if row.covers(prog, m, &c, e.as_ref(), None) {
                return Ok(Some(k));
            }
            from = k + 1;
        }
    }

    /// The (increase, reduction, coloured-only reduction) pips of the
    /// modifiers whose filter the spell `c` passes (CR 601.2f, 118.7).
    pub(super) fn apply(
        &self,
        prog: &dyn Program,
        c: &Candidate,
        entry: Option<&gx_state::store::d06_layers::ChEntry>,
        grants: Option<&mut u8>,
        family_face: Option<(u16, u8)>,
    ) -> (Pips, Pips, Pips) {
        let mut grants = grants;
        let (mut inc, mut red, mut only): (Pips, Pips, Pips) = ([0; 8], [0; 8], [0; 8]);
        for (i, r) in self.rows.iter().take(self.n).enumerate() {
            let Some(m) = r.of(prog) else {
                continue;
            };
            if self.off & 1 << i != 0 || r.spares(m.flags, c) {
                continue;
            }
            let any_spell = m.grant != 0 && super::convoke::grant_any_spell();
            let times = if m.flags & flag::TARGETING != 0 {
                self.hits.get(i).copied().unwrap_or(0)
            } else {
                u8::from(any_spell || r.covers(prog, m, c, entry, family_face))
            };
            if times == 0 {
                continue;
            }
            if m.grant != 0 {
                if let Some(g) = grants.as_deref_mut()
                    && !super::convoke::grant_ignored()
                {
                    let mask = u8::from(gx_state::mutant::on("granted-delve-ignored"))
                        * gx_prog::costmod::grant::DELVE;
                    *g |= m.grant & !mask;
                }
                continue;
            }
            let scale = r.scale.saturating_mul(times);
            typed::add_mod_pips(m, scale, (&mut inc, &mut red, &mut only));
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
    ) -> Result<(Candidate, Option<ChEntry>), StepError> {
        cx.pull(ViewId::Chars)?;
        let prog = cx.env.derive.prog;
        let v = cx.d.view();
        let Some(e) = chars::get(&v, usize::from(o.slot)) else {
            return Ok((Candidate::default(), None));
        };
        let cand = Candidate {
            obj: o.to_u32(),
            // CR 903.3: the spell's slot keeps the marker on the stack.
            commander: self.commanders
                && cx
                    .g
                    .regions()
                    .slots
                    .get(usize::from(o.slot))
                    .is_some_and(chars::is_commander),
            ..entry_candidate(prog, &e, self.subtypes)
        };
        Ok((cand, Some(e)))
    }
}

/// The candidate of a spell with the entry `e`: one on the stack, or what a card would be there
/// ([`as_spell`]). No mark of its object is read.
pub(super) fn entry_candidate(prog: &dyn Program, e: &ChEntry, subtypes: bool) -> Candidate {
    Candidate {
        sig: u128::from_le_bytes(e.signature),
        power: e.power,
        toughness: e.toughness,
        mana_value: e.mana_value,
        subtypes: if subtypes {
            chars::subtypes(prog, e)
        } else {
            [0; gx_prog::filter::OBJECT_SUBTYPE_CELLS]
        },
        ..Candidate::default()
    }
}

/// The candidate of a spell not yet cast: face `face` of card `card` as
/// `caster` would cast it (or face-down profile `face_down`, CR 708.2a), with
/// optional derived all-zone CDA power/toughness `chars_pt` (CR 604.3, 613.4a),
/// commander marker `commander` (CR 903.3), and printed subtypes when `subtypes`
/// is true.
pub(in crate::control) fn face_candidate(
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
        | at(
            if face_down.is_some() && !gx_state::mutant::on("face-down-cost-filter-unread") {
                SPELL_CARD | u64::from(status::FACE_DOWN)
            } else {
                SPELL_CARD
            },
            sig::STATUS,
        )
        | at(f.keywords, sig::KEYWORDS);
    // CR 202.3b: the back face of a transforming double-faced card uses its front face's mana value.
    let mana_value = if face_down.is_none()
        && face != 0
        && prog.layout(card) == layout::TRANSFORMING
        // Engine point (CR 202.3b): wrong, a transforming back face reads its own mana value (0).
        && !gx_state::mutant::on("back-face-mv-reads-back")
    {
        prog.face(card, 0).mana_value
    } else {
        f.mana_value
    };
    Candidate {
        sig: signature,
        power,
        toughness,
        mana_value,
        subtypes: if subtypes && face_down.is_none() {
            gx_prog::filter::object_subtypes(prog.subtypes(card, face))
        } else {
            [0; gx_prog::filter::OBJECT_SUBTYPE_CELLS]
        },
        obj: 0,
        commander,
        // CR 601.2a: no cost is set on a spell that asks how it was cast.
        was_cast: 0,
        // A spell on the stack is not attacking (CR 508.1b).
        defender: 0,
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
        blocked_by: 0,
        // CR 120.3a: a spell has dealt no damage.
        seat_history: 0,
        desig: 0,
        host: 0,
    }
}

/// Candidate for a static spell-filter check on face `(card, face)` before it
/// is on the stack, filling subtypes, CDA P/T, and changeling / all-creature
/// types when `filter` reads subtypes (CR 205.3m, 601.3, 601.3e, 702.73a). An entry of the spell
/// itself ([`as_spell`]) says all of it; one of the card where it lies, its size and subtypes.
pub(super) fn filter_candidate(
    prog: &dyn Program,
    caster: u8,
    (card, face): (u16, u8),
    entry: Option<ChEntry>,
    filter: &pf::Filter,
) -> Candidate {
    let subs = filter.reads_subtypes();
    let pt = entry.map(|e| (e.power, e.toughness));
    let mut cand = match entry.filter(chars::was_spell) {
        Some(e) => entry_candidate(prog, &e, subs),
        None => face_candidate(prog, caster, (card, face), None, pt, false, subs),
    };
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
    at_total_with(cx, (f, o), None)
}

/// [`at_total`] before the targets of `spell` are chosen, for what is announced first (CR 601.2b):
/// with the most that its targets can take off at the X announced ([`eased::ahead`]). `kicked`: as
/// if a kicker were paid, which may add targets (CR 702.33g).
pub(super) fn before_targets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, o): (FrameRef, ObjRef),
    spell: &Spell<'_>,
    kicked: bool,
) -> Result<by_x::Mods, StepError> {
    let ahead = eased::ahead(cx, (f, o), spell, kicked)?;
    let x = cx.read(f.at as usize + super::X_AT, 2) as u16;
    at_total_with(cx, (f, o), ahead.map(|a| a.at(x)).as_ref())
}

#[inline]
fn at_total_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, o): (FrameRef, ObjRef),
    ahead: Option<&eased::Taken>,
) -> Result<by_x::Mods, StepError> {
    let (inc, mut red, only) = battlefield_at_total(cx, (f, o), ahead.map(|a| a.hits))?;
    if let Some(a) = ahead {
        for (r, p) in red.iter_mut().zip(a.own) {
            *r = r.saturating_add(p);
        }
    }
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

/// [`at_total`]'s modifiers of the battlefield's statics alone; `ahead`: how often each applies
/// for targets still to be chosen.
fn battlefield_at_total<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, o): (FrameRef, ObjRef),
    ahead: Option<targeting::Hits>,
) -> Result<by_x::Mods, StepError> {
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
    active.hits = match ahead {
        Some(hits) => hits,
        None => active.target_hits(cx, o)?,
    };
    let family_face = {
        let r = cx.g.regions();
        r.slots.get(usize::from(o.slot)).map(|s| (s.card, s.face))
    };
    let (mut c, e) = active.object_candidate(cx, o)?;
    // CR 202.3e: with the X asked about, not announced yet.
    c.mana_value = c.mana_value.saturating_add(cx.x_value);
    if active.cast_from {
        // CR 601.2a: the zone the cast frame names.
        let from = cx.read(f.at as usize + super::FROM, 1) as u8;
        c.sig = with_origin(c.sig, from, None);
    }
    Ok(active.apply(prog, &c, e.as_ref(), None, family_face))
}

/// Options describing the candidate cast [`pays`] evaluates.
#[derive(Clone, Copy)]
pub(super) struct PayOpt {
    /// Commander cast from the command zone (adds commander tax, CR 903.8).
    pub command: bool,
    /// Face-down profile if casting face down (CR 708.2a, 708.4).
    pub face_down: Option<u8>,
    /// Whether the spell's cost is its printed mana cost, with its hybrid and Phyrexian symbols.
    pub printed_cost: bool,
    /// The way it is cast, and the one mode whose own cost is in the cost given: which targets it
    /// may have (CR 601.2c, 700.2h).
    pub branch: eased::Branch,
    pub mode: Option<u32>,
    /// Only the payment judge is asked, for a cost the count over the sources does not hold.
    pub judge: bool,
}

impl PayOpt {
    /// The printed cast from a hand.
    pub(super) const PRINTED: Self = Self {
        command: false,
        face_down: None,
        printed_cost: true,
        branch: eased::Branch::Printed,
        mode: None,
        judge: false,
    };
}

/// The (increase, reduction, coloured-only reduction, granted) pips for the card in `slot` cast with
/// face `face`, `own` its own reduction, judged as a spell on the stack (CR 601.2a, 601.2f).
#[inline(always)]
pub(super) fn apply_active<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: Option<&Active>,
    seat: u8,
    at: (u16, u16, u8),
    face_down: Option<u8>,
    own: Pips,
) -> (Pips, Pips, Pips, u8) {
    // Engine point (CR 601.2a): wrong, the card is counted where it lies.
    if let Some(a) = active.filter(|a| a.counts)
        && !gx_state::mutant::on("cost-condition-counts-the-card")
        && let Some(there) = conditions_there(cx, a, (at.0, seat, at.2))
    {
        return apply_now(cx, Some(&there), seat, at, face_down, own);
    }
    apply_now(cx, active, seat, at, face_down, own)
}

/// `a` with its conditions asked, and what its rows count counted, while the card in `slot` is on the stack:
/// a card that is cast from a graveyard is not among those counted there (CR 601.2a, 601.2f). `None` when it can't be put there.
#[cold]
#[inline(never)]
fn conditions_there<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Active,
    spell: (u16, u8, u8),
) -> Option<Active> {
    let any = gx_state::event::chars_field::FieldMask::MAX;
    super::affinity::on_the_stack(cx, spell, any, |cx| {
        let mut there = a.clone();
        cx.pull(ViewId::Chars)?;
        Active::judge_conditions(cx, &mut there);
        // Engine point (CR 601.2a): wrong, the permanents are counted with the card where it lay.
        if !gx_state::mutant::on("cost-count-leaves-the-card") {
            Active::count_again(cx, &mut there)?;
        }
        Ok(there)
    })
    .ok()
}

#[inline(always)]
fn apply_now<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: Option<&Active>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    face_down: Option<u8>,
    own: Pips,
) -> (Pips, Pips, Pips, u8) {
    let Some(active) = active.filter(|a| !a.is_empty()) else {
        return ([0; 8], own, [0; 8], 0);
    };
    let prog = cx.env.derive.prog;
    let is_cmdr = is_commander(cx, active.commanders, slot);
    let would = as_spell(cx, seat, (slot, face), face_down);
    let mut c = match &would {
        Some(e) => Candidate {
            commander: is_cmdr,
            ..entry_candidate(prog, e, active.subtypes)
        },
        None => {
            let pt = chars_pt(cx, slot, face, face_down);
            active.face_candidate(prog, seat, (card, face), face_down, pt, is_cmdr)
        }
    };
    c.sig = listing_origin(cx, active.cast_from, slot, c.sig);
    c.obj = slot_obj(cx, active.others, slot);
    // CR 202.3e: with the X asked about.
    c.mana_value = c.mana_value.saturating_add(cx.x_value);
    let mut grants = 0u8;
    let (inc, mut red, only) = active.apply(
        prog,
        &c,
        would.as_ref(),
        Some(&mut grants),
        Some((card, face)),
    );
    for (r, p) in red.iter_mut().zip(own) {
        *r = r.saturating_add(p);
    }
    (inc, red, only, grants)
}

/// Whether `seat` can pay for `(slot, card, face)` under cost modifiers (CR 601.2f, 601.2g).
#[inline]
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
    pays_listed(cx, memo, seat, slot_card_face, spell, (opt, true))
}

/// [`pays`] with `card_casting` (`false` when the face is already known to have no casting
/// records), for the best choice of the spell's targets when one could make it cost less (CR
/// 601.2c, 601.2f).
#[inline]
pub(super) fn pays_listed<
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
    at: (u16, u16, u8),
    spell: &Spell<'_>,
    (opt, card_casting): (PayOpt, bool),
) -> Result<bool, StepError> {
    let ok = pays_at_x(cx, memo, seat, at, spell, (opt, None, card_casting))?;
    if ok || !MODS || !memo.active.as_ref().is_some_and(|a| a.by_targets().1) {
        return Ok(ok);
    }
    eased::pays(cx, memo, seat, at, spell, (opt, card_casting))
}

/// [`pays_as`], for a spell with `{X}` at each X that may be paid while a modifier reads its mana
/// value (CR 202.3e).
#[inline]
fn pays_at_x<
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
    at: (u16, u16, u8),
    spell: &Spell<'_>,
    how: (PayOpt, Option<Pips>, bool),
) -> Result<bool, StepError> {
    if spell.x != 0
        && let Some(ok) = by_x::listed(cx, memo, seat, at, spell, how)?
    {
        return Ok(ok);
    }
    pays_as(cx, memo, seat, at, spell, how)
}

/// [`pays`] for the targets the cost modifiers hold, none in a listing. `own`: the spell's own
/// reduction, when it is not the one a listing reads.
#[inline(never)]
pub(super) fn pays_as<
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
    (opt, own, card_casting): (PayOpt, Option<Pips>, bool),
) -> Result<bool, StepError> {
    let has_casting = card_casting && cx.env.has_casting;
    if !memo.has_pot() {
        memo.fill_pot(cx, seat)?;
    }
    if memo.active.is_none() {
        Active::collect(cx, seat, memo.active.insert(Active::NONE))?;
    }
    let tax = if opt.command {
        super::super::commander::tax(cx.g, slot)
    } else {
        0
    };
    let base = super::total::with_generic(spell.cost, tax);
    // The price is not the one a cast without its targets has: the judge is told of it.
    let told = own.is_some()
        || memo
            .active
            .as_ref()
            .is_some_and(|a| a.hits != [0; MAX_ACTIVE]);
    let own = match own {
        Some(own) => own,
        None if opt.face_down.is_some() || !has_casting => [0; 8],
        None => super::origin::listed_reduction(cx, seat, slot, (card, face))?,
    };
    let (inc, red, only, grants) = apply_active(
        cx,
        memo.active.as_ref(),
        seat,
        (slot, card, face),
        opt.face_down,
        own,
    );
    let skip_memo = opt.command
        || opt.judge
        || super::delve::delves_from_yard(cx, seat, (slot, card, face), grants)
        || (!opt.printed_cost && !gx_state::mutant::on("other-ways-answer-kept"))
        || memo.held.any()
        || memo.active.as_ref().is_some_and(Active::per_zone);
    // CR 708.2a: a face-down spell has no colour, no name and costs {3}.
    let any = super::origin::top_permit::listed(cx, memo, seat, (slot, card, face))?;
    let symbols = memo.symbols(cx.env.derive.prog, (card, face), opt.printed_cost);
    if !opt.judge
        && opt.face_down.is_none()
        && let Some((ok, first)) = super::flex::listing_pays_granted(
            cx,
            seat,
            (slot, card, face),
            (spell, symbols),
            memo.supply(),
            (&inc, &red, &only, any),
            (opt.command, grants),
        )
    {
        let ok = ok || super::flex::asked(cx, memo, (seat, slot, face), (spell, &red, any), first);
        memo.helped |= ok;
        if !skip_memo {
            memo.note_paid(card, face, ok);
        }
        return Ok(ok);
    }
    let base = super::origin::top_permit::unreduced(base, any);
    let total = crate::cost::total_any(&base, &[spell.additional], &inc, (&only, &red));
    let admit =
        super::super::admit::spell_to_be(cx, seat, (slot, card, face), opt.face_down) | any.admit();
    let at = (slot, card, face, grants);
    let ok = pays_total(
        cx,
        memo,
        seat,
        at,
        (opt, has_casting),
        (&total, admit, told),
    )?;
    memo.helped |= grants != 0;
    if !skip_memo {
        memo.note_paid(card, face, ok);
    }
    Ok(ok)
}

/// Whether `total` can be paid: the mana the listing counted holds it, alone or with what helps to
/// cast, or the payment judge says so.
#[inline]
fn pays_total<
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
    at: (u16, u16, u8, u8),
    (opt, has_casting): (PayOpt, bool),
    (total, admit, told): (&Pips, u128, bool),
) -> Result<bool, StepError> {
    let (slot, card, face, grants) = at;
    let printed = opt.face_down.is_none() && has_casting;
    Ok((!opt.judge && memo.pays_at(cx, seat, total, admit)?)
        || (!opt.judge
            && (printed || grants != 0)
            && super::convoke::pays_slow_granted(
                cx,
                (seat, Some(slot)),
                super::convoke::TapPay::of(cx.env.derive.prog, (card, face), printed, grants),
                memo.supply(),
                total,
                admit,
            )?)
        || ((opt.printed_cost || memo.way.is_some() || memo.placed.is_some())
            && opt.face_down.is_none()
            && super::list_help::judged(cx, memo, seat, at, (total, admit, told))))
}
