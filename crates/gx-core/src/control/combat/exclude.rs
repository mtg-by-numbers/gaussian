//! `gx-core::control::combat::exclude`: zero-alloc sequential exclusion queries
//! (`can_skip`, `options_excluding`) over `DeclareAttackers` and `DeclareBlockers`
//! (CR 508.1, 509.1, 702.111b; docs/hld/28-rl-interface-spec.md §1, §4, §5).

use core::mem::offset_of;

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d10_combat::FrameBlockers;

use super::afford::{Blocks, Offers};
use super::attack::{self, Scan};
use super::block::pairs::{self, Blockers};
use super::checks::{self, Active};
use super::company::Whole;
use super::{SlotSet, operand};
use crate::control::{Ctx, DecisionKind, FrameRef, GameStore, StepError};
use crate::legal::{Sink, class, code};

const BLK_SEAT: usize = offset_of!(FrameBlockers, seat);
type Res = Result<bool, StepError>;

/// Marks `slot` as excluded in `set`.
#[inline]
pub fn set_slot(set: &mut SlotSet, slot: u16) {
    if let Some(w) = set.get_mut(usize::from(slot) / 32) {
        *w |= 1u32 << (slot % 32);
    }
}

/// Whether `slot` is marked in `set`.
#[inline]
pub fn has_slot(set: &SlotSet, slot: u16) -> bool {
    set.get(usize::from(slot) / 32)
        .is_some_and(|w| w & (1u32 << (slot % 32)) != 0)
}

/// Whether excluding `slot` (with `excluded`) still allows completing a legal,
/// requirement-maximal declaration for `kind` (CR 508.1d, 509.1b-d, 702.111b).
pub fn can_skip<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: DecisionKind,
    slot: u16,
    excluded: &SlotSet,
) -> Res {
    match kind {
        DecisionKind::DeclareAttackers => Excl(cx).can_skip_attack(f, slot, excluded),
        DecisionKind::DeclareBlockers => Excl(cx).can_skip_block(f, slot, excluded),
        _ => Ok(false),
    }
}

/// Emits every legal `ATTACK` or `BLOCK` code for non-excluded slots extendable
/// using only remaining non-excluded slots; returns `Ok(true)` iff `DONE` is legal.
pub fn options_excluding<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: DecisionKind,
    excluded: &SlotSet,
    sink: &mut Sink,
) -> Res {
    match kind {
        DecisionKind::DeclareAttackers => Excl(cx).attack_options(f, excluded, sink),
        DecisionKind::DeclareBlockers => Excl(cx).block_options(f, excluded, sink),
        _ => Ok(false),
    }
}

struct Excl<'c, 'a, 'b, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    &'c mut Ctx<'a, 'b, J, L, G, C>,
);

impl<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource> Excl<'_, '_, '_, J, L, G, C> {
    fn attack_setup(
        &mut self,
        f: FrameRef,
    ) -> Result<Option<(u8, usize, SlotSet, Scan)>, StepError> {
        if f.pc != attack::pc::DECLARE {
            return Ok(None);
        }
        super::pull(self.0)?;
        let seat = self.0.read(f.at as usize + attack::SEAT, 1) as u8;
        let from = self.0.read(f.at as usize + attack::CURSOR, 2) as usize;
        let field = super::field(self.0);
        let scan = Scan::build(self.0, seat, &field);
        Ok(Some((seat, from, field, scan)))
    }

    fn can_skip_attack(&mut self, f: FrameRef, slot: u16, excl: &SlotSet) -> Res {
        let Some((seat, from, field, scan)) = self.attack_setup(f)? else {
            return Ok(false);
        };
        if usize::from(slot) < from || has_slot(excl, slot) {
            return Ok(true);
        }
        let mut next = *excl;
        set_slot(&mut next, slot);
        let mut uc = super::rule::UnlessCache::EMPTY;
        if let Some(w) = Whole::of(self.0, &field, &scan, &mut uc) {
            return Ok(w.goes_on(from, &next));
        }
        if !attack::possible(self.0, seat, &scan.active) {
            return Ok(true);
        }
        Ok(!super::members(&next, from).any(|s| {
            super::unit(self.0, s).is_some_and(|u| attack::owed_at(self.0, &u, &scan, &mut uc))
        }))
    }

    fn attack_options(&mut self, f: FrameRef, excl: &SlotSet, sink: &mut Sink) -> Res {
        let Some((seat, from, field, scan)) = self.attack_setup(f)? else {
            return Ok(false);
        };
        let mut uc = super::rule::UnlessCache::EMPTY;
        let whole = Whole::of(self.0, &field, &scan, &mut uc);
        let owed = (whole.is_none() && attack::possible(self.0, seat, &scan.active))
            .then(|| {
                super::members(&field, from).find(|&s| {
                    !has_slot(excl, s as u16)
                        && super::unit(self.0, s)
                            .is_some_and(|u| attack::owed_at(self.0, &u, &scan, &mut uc))
                })
            })
            .flatten();
        let mut offers = Offers::of(&scan);
        for slot in super::members(&field, from) {
            if owed.is_some_and(|o| slot > o) {
                break;
            }
            if !has_slot(excl, slot as u16)
                && let Some(u) = super::unit(self.0, slot)
                && attack::candidate(self.0, &scan.active, &u, seat, &mut uc)
            {
                let fit = match &whole {
                    Some(w) => Some(w.fit(self.0, &scan, &u, (slot + 1, excl))?),
                    None => None,
                };
                if !attack::targets(self.0, (&scan, &mut offers, fit.as_ref()), &u, sink)? {
                    return Ok(false);
                }
            }
        }
        let ended = whole.as_ref().is_none_or(Whole::done);
        Ok(super::afford::finish(self.0, &mut offers, sink)? && owed.is_none() && ended)
    }

    fn can_skip_block(&mut self, f: FrameRef, slot: u16, excl: &SlotSet) -> Res {
        if f.pc != super::block::pc::DECLARE {
            return Ok(false);
        }
        super::pull(self.0)?;
        let seat = self.0.read(f.at as usize + BLK_SEAT, 1) as u8;
        let active = Active::collect_blocks(self.0);
        let mut mine = pairs::blockers(self.0, seat).with_extra(self.0, &active);
        if !mine.offers(usize::from(slot)) || has_slot(excl, slot) {
            return Ok(true);
        }
        let owed = pairs::owed_min_blockers(self.0, seat, &active);
        mine.slots.iter_mut().zip(excl).for_each(|(w, &e)| *w &= !e);
        mine.more.iter_mut().zip(excl).for_each(|(w, &e)| *w &= !e);
        if let Some(r) = owed
            && !self.has_owed_partner(r, &mine, &active, slot)?
        {
            return Ok(false);
        }
        if !active.judges_blocks() {
            return Ok(true);
        }
        let (prob, m) = pairs::build_solver(self.0, seat, &mine, &active);
        let Some(bi) = prob.blocker_index(slot) else {
            return Ok(true);
        };
        let env = &mut self.0.env;
        if m > 0 || prob.has_company() {
            return Ok(prob.can_skip_blocker(env.nodes, env.arcs, m, 0, bi));
        }
        let Some(r) = owed else { return Ok(true) };
        if prob.max_reward(env.nodes, env.arcs, 0, None).is_some() {
            return Ok(prob.can_skip_blocker(env.nodes, env.arcs, 0, 0, bi));
        }
        Ok(prob.attacker_index(r).is_none_or(|ai| {
            prob.max_reward(env.nodes, env.arcs, 0, Some(ai))
                .is_none_or(|base| {
                    prob.max_reward(env.nodes, env.arcs, 1u64 << bi, Some(ai))
                        .is_some_and(|v| v >= base)
                })
        }))
    }

    fn has_owed_partner(&mut self, row: usize, mine: &Blockers, active: &Active, skip: u16) -> Res {
        let Some(a) = pairs::attacker_unit(self.0, row, mine.seat) else {
            return Ok(false);
        };
        if active.has_max_blockers() && !pairs::has_room(self.0, &a, row, active) {
            return Ok(false);
        }
        let need = usize::from(active.min_blockers_of(self.0, &a))
            .saturating_sub(pairs::blocker_counts(self.0, row).0);
        if need == 0 {
            return Ok(true);
        }
        let mut blocks = Blocks::new(checks::declared_block_cost(self.0, active, mine.seat));
        pairs::partners_affordable(
            self.0,
            &a,
            (row, skip, need),
            mine,
            active,
            (&mut blocks, &[0; 8]),
        )
    }

    fn block_options(&mut self, f: FrameRef, excl: &SlotSet, sink: &mut Sink) -> Res {
        if f.pc != super::block::pc::DECLARE {
            return Ok(false);
        }
        super::pull(self.0)?;
        let seat = self.0.read(f.at as usize + BLK_SEAT, 1) as u8;
        let active = Active::collect_blocks(self.0);
        let (owed, mut mine) = (
            pairs::owed_min_blockers(self.0, seat, &active),
            pairs::blockers(self.0, seat).with_extra(self.0, &active),
        );
        mine.slots.iter_mut().zip(excl).for_each(|(w, &e)| *w &= !e);
        mine.more.iter_mut().zip(excl).for_each(|(w, &e)| *w &= !e);
        let mut blocks = Blocks::new(checks::declared_block_cost(self.0, &active, seat));
        let solved = active
            .judges_blocks()
            .then(|| pairs::build_solver(self.0, seat, &mine, &active));
        let req = solved.as_ref().map(|(p, m)| (p, *m));
        let n_rows = super::n_rows(self.0.g);
        for slot in super::members(&mine.offered(), 0) {
            let Some(u) = super::unit(self.0, slot) else {
                continue;
            };
            for r in (0..n_rows).filter(|&r| owed.is_none_or(|o| o == r)) {
                if let Some(a) = pairs::attacker_unit(self.0, r, seat)
                    && pairs::can_block_unit(self.0, &u, &a, r, &mine, &active)
                    && pairs::pair_allowed(self.0, &u, r, &mine, &active, &mut blocks, req)?
                    && super::solver::block_extendable(slot as u16, r as u32)
                    && !sink.push(code(class::BLOCK, operand(slot as u16, r as u32)))
                {
                    return Ok(false);
                }
            }
        }
        Ok(owed.is_none() && !solved.as_ref().is_some_and(|(p, m)| *m > 0 || !p.stands()))
    }
}
