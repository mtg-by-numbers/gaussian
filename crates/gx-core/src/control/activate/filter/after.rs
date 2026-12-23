//! `gx-core::control::activate::filter::after`: what is left to pay with once a
//! filter is activated during a payment, and whether that pays (CR 601.2g, 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md),
//! "A source that costs mana, last".

use core::cmp::Ordering;

use super::*;
use crate::control::cast::convoke;

/// What is left to pay the locked total with once a filter is activated, before
/// its cost is taken from the pool: the same whichever units pay it, so one
/// walk of the board answers every way to pay the cost.
pub(super) struct After {
    /// The pool with the floated sources' mana, and every source left.
    s: Supply,
    /// What the filter adds.
    added: [u32; unit::CELLS],
    /// Whether the filter can be activated any number of times, and has to bring
    /// the payment nearer.
    again: bool,
    /// Generic pips the spell's own convoke, improvise or delve still pays.
    help: u8,
}

impl After {
    /// With the plain sources in `floated` floated and the filter `ab` of `slot`
    /// activated.
    pub(super) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        p: &Probe<'_>,
        (slot, ab, cap): (u16, &Ability<'_>, u8),
        floated: &[At],
    ) -> Result<Self, StepError> {
        let mut to = Self {
            s: Supply::of([0; unit::CELLS]),
            added: [0; unit::CELLS],
            again: p.nearer && cap == mana::coupled::REPEAT,
            help: 0,
        };
        let without = (
            skipped(p, (slot, cap), floated),
            p.bar.lost.as_ref(),
            p.bar.outer_reserved(),
        );
        try_potential_into_without_life(
            cx,
            p.seat,
            without,
            p.bar.spends(life_cost(ab)),
            (&mut to.s, None, None),
        )?;
        let prog = cx.env.derive.prog;
        for &(fs, fi) in floated {
            if let Some(xab) = ability_of(cx.g, &*cx.d, prog, fs, fi) {
                let src = (chosen_ty(cx, fs), mana::slot_is_snow(&*cx.d, fs));
                merge_all(cx, &mut to.s.cells, &xab, p.seat, Some(fs), src);
            }
        }
        let src = (chosen_ty(cx, slot), mana::slot_is_snow(&*cx.d, slot));
        merge_all(cx, &mut to.added, ab, p.seat, Some(slot), src);
        // What helps to pay beside mana (CR 702.51a, 702.66a, 702.126a): not the filter
        // itself once it is tapped or gone.
        if let Some(f) = p.help {
            let gone = costs::removes_self(ab).then_some(slot);
            let out = (ab.tap.then_some(slot).or(gone), gone);
            to.help = convoke::frame_units_without(cx, f, (p.seat, p.admit), out, &mut to.s)?;
        }
        Ok(to)
    }

    /// Whether the total is paid when the cost took `take` units from each cell
    /// of `pool`, and where it is asked, a filter without a limit brings it
    /// nearer ([`After::nearer`]).
    pub(super) fn pays(
        &self,
        p: &Probe<'_>,
        pool: &[u32; unit::CELLS],
        take: &[u16; unit::CELLS],
    ) -> bool {
        let mut s = self.s;
        for (c, &t) in pool.iter().zip(take) {
            let key = unit::key_of(*c);
            if let Some(cell) = s
                .cells
                .iter_mut()
                .find(|e| unit::count(**e) > 0 && unit::key_of(**e) == key)
            {
                let left = unit::count(*cell).saturating_sub(t);
                *cell = u32::from(key) | u32::from(left) << 16;
            }
        }
        let added = self.added.iter().filter(|&&w| unit::count(w) > 0);
        added.for_each(|&w| mana::merge(&mut s.cells, w));
        let mut total = *p.total;
        total.generic = total.generic.saturating_sub(u16::from(self.help));
        mana::pays(&s, &total, p.admit) && self.nearer((&total, p.admit), (pool, take), &s)
    }

    /// Whether the activation, which leaves the supply `then`, brings the payment
    /// nearer: the pool covers more of the locked total's typed pips, else as many
    /// of those and more of all, else as many of both and the rest needs fewer uses
    /// of a filter without a limit ([`Self::uses`]). Asked of a filter that no `{T}`
    /// or limit stops, which would otherwise turn one unit into its like, or two
    /// filters a unit back and forth, until the undo mark is full (CR 601.2g,
    /// 605.3a: a payment ends).
    /// No float lowers what the pool covers, so the steps of one payment are few.
    fn nearer(
        &self,
        (total, admit): (&WidePips, u128),
        (pool, take): (&[u32; unit::CELLS], &[u16; unit::CELLS]),
        then: &Supply,
    ) -> bool {
        if !self.again {
            return true;
        }
        let mut kept = *pool;
        for (c, &t) in kept.iter_mut().zip(take) {
            let left = unit::count(*c).saturating_sub(t);
            *c = if left == 0 {
                0
            } else {
                u32::from(unit::key_of(*c)) | u32::from(left) << 16
            };
        }
        let added = self.added.iter().filter(|&&w| unit::count(w) > 0);
        added.for_each(|&w| mana::merge(&mut kept, w));
        let all = total.saturating_pips();
        let mut typed = all;
        typed[GENERIC] = 0;
        let owed = |cells: &[u32; unit::CELLS]| {
            let of = |pips: &Pips| {
                let left = mana::owed(cells, pips, admit);
                left.iter().map(|&n| u32::from(n)).sum::<u32>()
            };
            (of(&typed), of(&all))
        };
        match owed(&kept).cmp(&owed(pool)) {
            Ordering::Less => true,
            // Engine point (wrong): only what the pool covers counts, so a unit is not
            // turned while the pool still holds one as good.
            Ordering::Equal if gx_state::mutant::on("filter-uses-left-not-compared") => false,
            Ordering::Equal => Self::uses(then, total, admit) < Self::uses(&self.s, total, admit),
            Ordering::Greater => false,
        }
    }

    /// The fewest uses of each filter without a limit with which `s` pays the
    /// locked total; one more than [`Self::USES`] when that many do not.
    fn uses(s: &Supply, total: &WidePips, admit: u128) -> u8 {
        let mut s = *s;
        let repeat = s.coupled.count.map(|c| c == mana::coupled::REPEAT);
        (0..=Self::USES)
            .find(|&n| {
                for (c, _) in s.coupled.count.iter_mut().zip(repeat).filter(|x| x.1) {
                    *c = n;
                }
                mana::pays(&s, total, admit)
            })
            .unwrap_or(Self::USES + 1)
    }

    /// Most uses [`Self::uses`] tells apart.
    const USES: u8 = 8;
}
