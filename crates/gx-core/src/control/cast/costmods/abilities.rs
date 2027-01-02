//! `gx-core::control::cast::costmods::abilities`: what the modifiers marked [`flag::ABILITIES`] change in the cost
//! of an activated ability (CR 601.2f, 602.2b).
//!
//! The filter of a modifier reads the source of the ability, or with [`flag::TARGETING`] its target; the sort it is
//! about is the word a trigger hears by ([`ability_sort::hears`]). `activate::costs::reduce` asks
//! [`change`] and counts the answer in the ability's cost.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::costmod::{CostMod, flag};
use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::spell::{GENERIC, ability_sort};
use gx_state::event::{EmitStore, RegionsRef};
use gx_state::mutant;
use gx_state::store::ObjRef;
use gx_view::chars;
use gx_view::derive::{Program, Source, View};

use super::{Row, SEAT_FACE, each_source, side};
use crate::control::player_rules;

/// The modifiers under a condition that one walk notes: another walk takes the next ones.
const PAGE: usize = 8;

/// What other objects change in the generic mana an ability costs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::control) struct Change {
    /// The mana that is added.
    pub(in crate::control) more: usize,
    /// The mana that comes off, after what is added (CR 601.2f).
    pub(in crate::control) less: usize,
    /// The mana that a reduction with a floor takes off (CR 601.2f).
    pub(in crate::control) floored: usize,
    /// The floor of that reduction: 0 for none.
    pub(in crate::control) floor: u8,
    /// A modifier asks about the target, and none was named.
    pub(in crate::control) by_target: bool,
}

impl Change {
    /// The number of times the pips of `m` apply for the modifier at `row` (CR 601.2f, 208.1, 702.179f):
    /// 1 for a constant, or the number its tally names, read as a spell reads it; at least 0.
    fn times(
        m: &CostMod,
        row: &Row,
        v: &View<'_>,
        slots: &[gx_state::store::d01_store_identity_zones::Slot],
        seats: &[gx_state::store::d01_store_identity_zones::Seat],
    ) -> usize {
        if m.flags & flag::PER_NUMBER == 0 {
            return 1;
        }
        // Engine point (CR 601.2f): wrong, a number is taken once.
        if mutant::on("ability-cost-number-once") {
            return 1;
        }
        let e = chars::get(v, usize::from(row.slot));
        let s = slots.get(usize::from(row.slot));
        let n = crate::control::cast::costmods::typed::number_of(
            m,
            v,
            slots,
            seats,
            row.ctl,
            s,
            e.as_ref(),
        )
        .unwrap_or(0);
        crate::control::cast::costmods::typed::times(n).into()
    }

    fn count(
        &mut self,
        m: &CostMod,
        row: &Row,
        v: &View<'_>,
        slots: &[gx_state::store::d01_store_identity_zones::Slot],
        seats: &[gx_state::store::d01_store_identity_zones::Seat],
    ) {
        let n = usize::from(m.pips[GENERIC]).saturating_mul(Self::times(m, row, v, slots, seats));
        match m.flags & flag::INCREASE != 0 {
            true => self.more = self.more.saturating_add(n),
            false if m.floor != 0 && !mutant::on("ability-cost-floor-unread") => {
                self.floored = self.floored.saturating_add(n);
                self.floor = self.floor.max(m.floor);
            }
            false => self.less = self.less.saturating_add(n),
        }
    }

    /// Counts the modifiers of `page` whose condition holds (CR 611.3a).
    fn under_conditions<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        v: &View<'_>,
        prog: &dyn Program,
        page: &[(Row, u8)],
    ) {
        for (row, when) in page {
            let at = (row.card, row.meta & 15);
            let holds = player_rules::stands(prog, g, v, (row.ctl, row.slot), at, *when);
            // Engine point (CR 611.3a): wrong, it holds always.
            if (holds || mutant::on("ability-cost-unconditional"))
                && let Some(m) = row.of(prog)
            {
                let r = g.regions_ref();
                self.count(m, row, v, r.slots, r.seats);
            }
        }
    }
}

/// An activated ability whose cost is asked about: who activates it, its source and its sort
/// ([`ability_sort`]).
#[derive(Clone, Copy)]
pub(in crate::control) struct Asked {
    pub(in crate::control) seat: u8,
    pub(in crate::control) source: ObjRef,
    pub(in crate::control) sort: u8,
}

/// The changes in the cost of the ability `ab`: with no `target` those that read its source, else those that read
/// that target. The caller has pulled `chars`. Asked only in a program with such a modifier.
#[cold]
#[inline(never)]
pub(in crate::control) fn change<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    v: &View<'_>,
    prog: &dyn Program,
    ab: Asked,
    target: Option<ObjRef>,
) -> Change {
    let mut out = Change::default();
    if mutant::on("ability-cost-change-unread") {
        return out;
    }
    let of = target.unwrap_or(ab.source);
    let mut from = 0;
    loop {
        // The walk holds the store: a modifier under a condition is asked after it.
        let mut page = [(Row::default(), 0u8); PAGE];
        let (mut n, mut seen) = (0, 0usize);
        let r = g.regions_ref();
        let wants = |m: &CostMod, ctl: u8| {
            let sort = ability_sort::hears(m.which, ab.sort)
                || m.which != 0 && mutant::on("ability-cost-of-any-sort")
                // Engine point (CR 116.2k): wrong, to plot a card is to activate an ability.
                || m.which == 0 && mutant::on("plotting-costs-as-an-ability");
            // Engine point (CR 109.5): wrong, "you" is whoever activates.
            let who = m.flags & side(ctl == ab.seat) != 0 || mutant::on("ability-cost-is-anyones");
            m.flags & flag::ABILITIES != 0 && who && sort
        };
        if from == 0 && target.is_none() {
            of_source((prog, v, &r), ab, wants, &mut out);
        }
        // Nothing here fails: the rows are counted, not kept.
        let _ = each_source(prog, v, &r, wants, |row, _, m| {
            if (m.flags & flag::TARGETING != 0) != target.is_some() {
                out.by_target |= target.is_none();
                return Ok(());
            }
            if !passes(prog, v, &r, (&row, m), of) {
                return Ok(());
            }
            if m.when == 0 {
                if from == 0 {
                    out.count(m, &row, v, r.slots, r.seats);
                }
                return Ok(());
            }
            if let Some(at) = seen.checked_sub(from).and_then(|k| page.get_mut(k)) {
                *at = (row, m.when);
                n += 1;
            }
            seen += 1;
            Ok(())
        });
        out.under_conditions(g, v, prog, page.get(..n).unwrap_or_default());
        if n < PAGE {
            return out;
        }
        from += n;
    }
}

/// Counts in `out` the modifiers that the source of `ab` was given about its own abilities (CR 113.10, 707.9a): an
/// object is given no other (`gx-compile::costred::of_grantee`). `wants` is that of [`change`].
fn of_source(
    (prog, v, r): (&dyn Program, &View<'_>, &RegionsRef<'_>),
    ab: Asked,
    wants: impl Fn(&CostMod, u8) -> bool,
    out: &mut Change,
) {
    let si = usize::from(ab.source.slot);
    let (Some(e), (head, n)) = (chars::get(v, si), chars::grants_at(v.chars, si)) else {
        return;
    };
    // Engine point (CR 113.10): wrong, what it was given changes nothing.
    if n == 0 || mutant::on("given-ability-cost-change-unread") {
        return;
    }
    for card in chars::granted_routines(v.chars_spill, head, n) {
        let mods = prog.granted_static(card).map_or(&[][..], |g| g.cost_mods);
        for (at, m) in (0u8..).zip(mods) {
            let row = Row {
                slot: ab.source.slot,
                card,
                meta: SEAT_FACE | at << 4,
                ctl: e.controller(),
                ..Row::default()
            };
            if wants(m, row.ctl) && passes(prog, v, r, (&row, m), ab.source) {
                out.count(m, &row, v, r.slots, r.seats);
            }
        }
    }
}

/// Whether the object `of`, the source or the target of the ability, passes the filter of the modifier `m` at `row`.
fn passes(
    prog: &dyn Program,
    v: &View<'_>,
    r: &RegionsRef<'_>,
    (row, m): (&Row, &CostMod),
    of: ObjRef,
) -> bool {
    // Engine point (CR 601.2f): wrong, whatever the source or the target is.
    if m.filter == pf::Filter::ANY || mutant::on("ability-cost-filter-ignored") {
        return true;
    }
    let si = usize::from(of.slot);
    let (Some(e), Some(slot)) = (chars::get(v, si), r.slots.get(si)) else {
        return false;
    };
    let source = r.slots.get(usize::from(row.slot)).map_or(0, |s| {
        let o = ObjRef {
            slot: row.slot,
            incarnation: s.incarnation,
        };
        o.to_u32()
    });
    let mut cx = FilterCx {
        controller: row.ctl,
        source,
        attached: crate::trigger::attached_of_slot(r.slots, usize::from(row.slot)),
        ..FilterCx::default()
    };
    // CR 607.2d: what was chosen for the permanent with the modifier.
    if m.filter.reads_chosen() {
        let from = crate::chosen::choices_ref(r);
        crate::chosen::set_cx(&mut cx, crate::chosen::marks_of(&from, source));
    }
    let c = chars::candidate(prog, &e, of.to_u32(), &m.filter, Some(slot));
    pf::test(&m.filter, &c, &cx)
}
