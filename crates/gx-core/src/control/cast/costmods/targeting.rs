//! `gx-core::control::cast::costmods::targeting`: a cost modifier of "spells that
//! target <objects>" (`flag::TARGETING`; CR 115.1, 601.2c, 601.2f).
//!
//! Its filter tests the spell's targets, not the spell. Targets are chosen before
//! the total cost is set (CR 601.2c, 601.2f), so the count is read where the spell
//! is on the stack: one application of the modifier for each distinct object target
//! that passes its filter (each granted ability of each such object applies once,
//! CR 113.10, 118.7). A player is not an object target, and a target that has left
//! or is phased out passes nothing.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md).

use super::super::on_stack::Reads;
use super::super::origin::target_match::records;
use super::{Active, MAX_ACTIVE};
use crate::control::{Ctx, GameStore, StepError};
use gx_prog::costmod::{CostMod, flag};
use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::spell::Pips;
use gx_state::event::stack_word::UNCHOSEN;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::{self, ObjRef};
use gx_state::zone::status;
use gx_view::derive::Program;

/// The seats are the values below this: a target past it is an object (`exec::SEAT_LIMIT`).
const SEAT_LIMIT: u32 = 0x1_0000;

/// Whether a row with these `flags` applies once however many targets pass its filter: one
/// effect about the spell, not an ability of each object (CR 601.2f, 113.10).
fn once(flags: u16) -> bool {
    // Wrong (scenario mutants): an effect about the spell applies for each target that passes;
    // an ability each target has applies once in all.
    (flags & flag::ONCE_PER_SPELL != 0 && !gx_state::mutant::on("cost-targets-counted-each"))
        || gx_state::mutant::on("cost-targets-counted-once")
}

/// How much mana `pips` is, of any kind.
pub(super) fn mana(pips: &Pips) -> i32 {
    pips.iter().map(|p| i32::from(*p)).sum()
}

/// How often each kept row applies for the spell's targets, at its row's place.
pub(in crate::control) type Hits = [u8; MAX_ACTIVE];

/// What the targets of a spell change in its cost (CR 601.2f, 118.7).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Delta {
    /// The increases, the reductions, and those of coloured mana alone.
    pub more: Pips,
    pub less: Pips,
    pub only: Pips,
}

impl Delta {
    pub(super) const NONE: Self = Self {
        more: [0; 8],
        less: [0; 8],
        only: [0; 8],
    };

    /// Whether a total with this change is surely no more than with `d`.
    pub(super) fn within(&self, d: &Self) -> bool {
        let more = self.more.iter().zip(&d.more).all(|(a, b)| a <= b);
        more && self.less == d.less && self.only == d.only
    }

    /// Both changes.
    pub(super) fn and(mut self, d: &Self) -> Self {
        let of = |a: &mut Pips, b: &Pips| {
            let pips = a.iter_mut().zip(b);
            pips.for_each(|(a, b)| *a = a.saturating_add(*b));
        };
        of(&mut self.more, &d.more);
        of(&mut self.less, &d.less);
        of(&mut self.only, &d.only);
        self
    }
}

/// What a target that passes the filter of a row does: nothing for a row that does not read
/// targets, adds to the cost, or takes off it once in all or for each target.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Gain {
    None,
    Adds,
    Once,
    Each,
}

/// The [`flag::TARGETING`] modifiers among the kept rows, each at its row's place.
pub(super) type Mods<'p> = [Option<&'p CostMod>; MAX_ACTIVE];

impl Active {
    /// For each kept row, how often it applies for the distinct object targets of the
    /// spell `o` that pass its filter when the row is a [`flag::TARGETING`] one, else 0:
    /// once for each, or once in all ([`flag::ONCE_PER_SPELL`]).
    pub(super) fn target_hits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        o: ObjRef,
    ) -> Result<Hits, StepError> {
        let mut hits = [0u8; MAX_ACTIVE];
        let mods = self.targeting(cx.env.derive.prog);
        if mods.iter().all(Option::is_none) {
            return Ok(hits);
        }
        // Every entry of the run: an "X target" run word's picks pass eight (CR 601.2c).
        let (ts, n) = super::super::targets_run(cx.g, o);
        let ts = ts.get(..n).unwrap_or(&[]);
        for (k, &t) in ts.iter().enumerate() {
            if t == UNCHOSEN || t < SEAT_LIMIT || ts.iter().take(k).any(|&x| x == t) {
                continue;
            }
            self.hit(cx, ObjRef::from_u32(t), &mods, &mut hits)?;
        }
        Ok(hits)
    }

    /// The kept rows whose filter tests the spell's targets, each at its place.
    pub(super) fn targeting<'p>(&self, prog: &'p dyn Program) -> Mods<'p> {
        let mut mods: Mods<'p> = [None; MAX_ACTIVE];
        for (slot, r) in mods.iter_mut().zip(self.rows.iter().take(self.n)) {
            *slot = r.of(prog).filter(|m| m.flags & flag::TARGETING != 0);
        }
        mods
    }

    /// What the kept rows and the words of face `at` read of a target to say what it does to the cost.
    pub(super) fn reads(&self, prog: &dyn Program, at: (u16, u8)) -> Reads {
        let own = records(prog, at.0, at.1);
        let words = own.recs.iter().take(own.n).map(|r| &r.alt.filter);
        let rows = self.targeting(prog);
        Reads::of((rows.iter().flatten()).map(|m| &m.filter).chain(words))
    }

    /// How much mana a target takes off the cost by each kept row: less than 0 for one that adds,
    /// and at least 1 for one that gives the spell another way to pay.
    pub(super) fn takes_off(&self, prog: &dyn Program) -> [i32; MAX_ACTIVE] {
        let mut out = [0; MAX_ACTIVE];
        for ((out, m), row) in out.iter_mut().zip(self.targeting(prog)).zip(&self.rows) {
            if let Some(m) = m {
                let off = mana(&m.pips) * i32::from(row.scale);
                *out = if m.flags & flag::INCREASE == 0 {
                    off + i32::from(m.grant != 0)
                } else {
                    -off
                };
            }
        }
        out
    }

    /// What a target does by each kept row.
    pub(super) fn gains(&self, prog: &dyn Program) -> [Gain; MAX_ACTIVE] {
        let mut out = [Gain::None; MAX_ACTIVE];
        for (out, m) in out.iter_mut().zip(self.targeting(prog)) {
            *out = match m {
                None => Gain::None,
                Some(m) if m.flags & flag::INCREASE != 0 => Gain::Adds,
                Some(m) if once(m.flags) => Gain::Once,
                Some(_) => Gain::Each,
            };
        }
        out
    }

    /// Counts the target `r` in `hits` for each row of `mods` whose filter it passes.
    fn hit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        r: ObjRef,
        mods: &Mods<'_>,
        hits: &mut Hits,
    ) -> Result<(), StepError> {
        let live = {
            let slots = cx.g.regions().slots;
            store::resolve(slots, r)
                .and_then(|si| slots.get(usize::from(si)))
                .is_some_and(|s| s.status & status::PHASED_OUT == 0)
        };
        if !live {
            return Ok(());
        }
        let (cand, _) = self.object_candidate(cx, r)?;
        for ((h, m), row) in hits.iter_mut().zip(mods).zip(&self.rows) {
            let Some(m) = m else { continue };
            // CR 115.1, 201.5: "spells that target this creature": the row's own source.
            let this = r.slot == row.slot && !gx_state::mutant::on("cost-target-is-never-this");
            let mut fx = FilterCx {
                controller: row.ctl,
                source: if this { r.to_u32() } else { 0 },
                attached: 0,
                source_card: 0,
                ..FilterCx::default()
            };
            crate::chosen::set_cx(&mut fx, row.chosen);
            // Wrong (scenario mutant): each target counts, passing or not.
            let pass = gx_state::mutant::on("cost-targets-filter-ignored")
                || pf::test(&m.filter, &cand, &fx);
            if pass {
                *h = if once(m.flags) {
                    1
                } else {
                    h.saturating_add(1)
                };
            }
        }
        Ok(())
    }

    /// The rows, a bit each, that make the spell cost more once however many targets pass, and
    /// have not for the hits `had` (CR 601.2f).
    pub(super) fn adds_once(&self, prog: &dyn Program, had: &Hits) -> u32 {
        let rows = self.targeting(prog).into_iter().zip(had).zip(0..);
        rows.filter(|((m, h), _)| {
            **h == 0 && m.is_some_and(|m| m.flags & flag::INCREASE != 0 && once(m.flags))
        })
        .fold(0, |out, (_, r)| out | 1u32 << r)
    }

    /// What the rows in `rows`, a bit each, change in the cost, each once.
    pub(super) fn rows_add(&self, prog: &dyn Program, rows: u32) -> Delta {
        let mut d = Delta::NONE;
        for ((m, row), r) in self.targeting(prog).into_iter().zip(&self.rows).zip(0..) {
            // As [`Self::added_by`] counts a row.
            let both = flag::OTHER | flag::INCREASE;
            if let Some(m) = m.filter(|m| rows >> r & 1 != 0 && m.flags & both != both) {
                super::typed::add_mod_pips(m, row.scale, (&mut d.more, &mut d.less, &mut d.only));
            }
        }
        d
    }

    /// How often each kept row applies for the target `r` alone.
    pub(super) fn own_hits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        r: ObjRef,
    ) -> Result<Hits, StepError> {
        let mut hits = [0; MAX_ACTIVE];
        self.hit(cx, r, &self.targeting(cx.env.derive.prog), &mut hits)?;
        Ok(hits)
    }

    /// What the target `r` would change in the cost of a spell whose other targets give `before`,
    /// and the hits with it ([`Self::beside`]).
    pub(super) fn added_by<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        r: ObjRef,
        before: &Hits,
    ) -> Result<(Delta, Hits), StepError> {
        let own = self.own_hits(cx, r)?;
        Ok(self.beside(cx.env.derive.prog, &own, before))
    }

    /// What a target with the hits `own` would change in the cost of a spell whose other targets
    /// give `before` (CR 601.2f): what [`Active::apply`] adds for the hits that are new, so nothing
    /// for a row that applies once and has; and the hits with it. An increase that spares its own
    /// source ("other" spells) is left out and such a reduction is not, so the cost may be too
    /// little, never too much.
    pub(super) fn beside(&self, prog: &dyn Program, own: &Hits, before: &Hits) -> (Delta, Hits) {
        let (mut d, mut hits) = (Delta::NONE, *before);
        let rows = hits.iter_mut().zip(own).zip(self.targeting(prog));
        for (((h, n), m), row) in rows.zip(&self.rows) {
            let Some(m) = m.filter(|_| *n != 0) else {
                continue;
            };
            let had = *h;
            *h = if once(m.flags) {
                1
            } else {
                had.saturating_add(*n)
            };
            let both = flag::OTHER | flag::INCREASE;
            if m.grant == 0 && m.flags & both != both {
                let scale = row.scale.saturating_mul(h.saturating_sub(had));
                super::typed::add_mod_pips(m, scale, (&mut d.more, &mut d.less, &mut d.only));
            }
        }
        (d, hits)
    }
}
