//! `gx-core::control::activate::potential::slot::scan`: one source's ready
//! cost-free mana abilities, read as the alternatives of its one tap, and its
//! abilities that sacrifice it without `{T}` counted on top of a `{T}` one
//! (CR 605.3a, 602.2, 701.21a).
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! A permanent tapped for one mana ability may still be sacrificed for
//! another whose cost does not tap it (a tapped permanent can be sacrificed).
//! So a "sacrifice this" ability without `{T}` is read after the others: when
//! one of them taps the source and none sacrifices it, it is counted as a
//! source of its own beside them; otherwise it is one more alternative.

use gx_prog::spell::Ability;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::alts::Alts;
use super::super::cells::MultiTrack;
use super::super::energy::spend;
use super::super::legs::{self, Budget};
use super::super::{Ctx, GameStore, StepError, chosen_ty};
use super::lost_ab;
use crate::control::activate::bar::Lost;
use crate::control::activate::question::{Ends, after, ends};
use crate::control::activate::{costs, try_ready};
use crate::mana;

/// What a scan of one source's mana abilities read so far.
pub(super) struct Scan<'e> {
    pub(super) first: Option<Ability<'e>>,
    pub(super) first_idx: u8,
    pub(super) n: u8,
    pub(super) max_spend: (u32, u32),
    pub(super) has_self_sac: bool,
    /// Repeatable `!tap` pool-legged or counter abilities, read apart.
    pub(super) pool_mask: u64,
    pub(super) tap_pool: u64,
    pub(super) chosen: Option<u16>,
    pub(super) alt: Alts,
    /// Coupled-shaped abilities met (`coupled::free_or_mark`).
    pub(super) saw: u8,
    ok: [Option<bool>; 2],
    /// Some ability read taps the source.
    pub(super) any_tap: bool,
    /// The abilities without `{T}` that sacrifice the source, not yet read.
    pub(super) defer: u64,
}

impl<'e> Scan<'e> {
    pub(super) const fn new() -> Self {
        Self {
            first: None,
            first_idx: 0,
            n: 0,
            max_spend: (0, 0),
            has_self_sac: false,
            pool_mask: 0,
            tap_pool: 0,
            chosen: None,
            alt: Alts::new(),
            saw: 0,
            ok: [None; 2],
            any_tap: false,
            defer: 0,
        }
    }

    /// Whether the deferred abilities count on top of what was read: some
    /// ability read taps the source, none sacrifices it, and it has no
    /// coupled ability whose entry would not give their mana up (CR 605.3a,
    /// 701.21a: tap it first, then sacrifice it).
    pub(super) fn stacks(&self) -> bool {
        self.any_tap
            && !self.has_self_sac
            && self.saw & super::super::coupled::COUPLED == 0
            && !gx_state::mutant::on("tap-then-sac-counted-once")
    }

    /// Reads ability `i` of `slot`, `ab`; `later` reads a deferred one as an
    /// alternative like the rest.
    #[inline]
    pub(super) fn take<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, 'e, J, L, G, C>,
        (seat, slot, i): (u8, u16, u8),
        (ab, own, later): (Ability<'e>, bool, bool),
        lost: Option<&Lost>,
        (budget, track): (&mut Budget<'_>, &mut MultiTrack),
    ) -> Result<(), StepError> {
        if !ab.mana
            || lost_ab(lost, slot, &ab)
            || !super::super::coupled::free_or_mark(&ab, &mut self.saw)
        {
            track.drop_out();
            return Ok(());
        }
        if !ab.tap && legs::has_pool_or_ctr(&ab) {
            track.drop_out();
            self.pool_mask |= 1u64 << i;
            return Ok(());
        }
        let pooled = legs::has_pool_leg(&ab);
        let (self_sac, sp) = (costs::removes_self(&ab), spend(&ab));
        if self_sac && !ab.tap && !later {
            track.drop_out();
            self.defer |= 1u64 << i;
            return Ok(());
        }
        // The cache holds the answer for an instant-speed, targetless
        // ability only; any other ability neither reads nor writes it.
        // An identity ability's answer is its own (CR 903.4), a life cost
        // reads life/replacements (CR 119.4, 119.8), and a restriction reads
        // the board, so each is asked on its own too (CR 602.5).
        let plain = sp == (0, 0)
            && !pooled
            && ab.effect.targets.is_empty()
            && ab.effect.timing == gx_prog::spell::Timing::Instant
            && ab.identity == 0
            && !legs::uncacheable_leg(&ab);
        let r = cached_ready(cx, (seat, slot), &ab, plain, &mut self.ok)?;
        if !r || !budget.tap_fits(cx, (seat, slot), (&ab, sp, pooled, self_sac), lost)? {
            track.drop_out();
            return Ok(());
        }
        // CR 605.3b, 701.21a: what it adds is there, its source may not be. The walk counts the mana alone.
        // Engine point (wrong): nobody is told, and the source is sacrificed for the play once more.
        if ends(cx, slot, &ab, false) != Ends::Stays
            && !gx_state::mutant::on("source-gone-with-its-mana-unsaid")
        {
            budget.note_buried(slot);
        }
        track.step(cx.env.derive.prog, &ab, own && plain);
        self.tap_pool |= u64::from(pooled) << i;
        self.has_self_sac |= after::uses_up(cx, slot, &ab);
        self.any_tap |= ab.tap;
        self.max_spend = (self.max_spend.0.max(sp.0), self.max_spend.1.max(sp.1));
        self.n += 1;
        // A source's units are read only once it has a second ability, so
        // a one-ability source costs what it did before (no decode).
        if self.n == 1 {
            (self.first, self.first_idx) = (Some(ab), i);
        } else {
            let src = (
                *self.chosen.get_or_insert_with(|| chosen_ty(cx, slot)),
                mana::slot_is_snow(&*cx.d, slot),
            );
            if let (2, Some(f)) = (self.n, self.first) {
                self.alt.note(cx, seat, Some(slot), &f, src);
            }
            self.alt.note(cx, seat, Some(slot), &ab, src);
        }
        Ok(())
    }
}

/// Whether `ab` is ready, from `ok` when `plain` and a like ability was asked
/// already (one answer per `{T}` shape).
#[inline]
fn cached_ready<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    plain: bool,
    ok: &mut [Option<bool>; 2],
) -> Result<bool, StepError> {
    let k = usize::from(ab.tap);
    if plain && let Some(r) = ok.get(k).copied().flatten() {
        return Ok(r);
    }
    let r = try_ready(cx, seat, slot, ab, true)?;
    if let (true, Some(o)) = (plain, ok.get_mut(k)) {
        *o = Some(r);
    }
    Ok(r)
}
