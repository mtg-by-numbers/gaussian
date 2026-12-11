//! Life-cost mana ability budgeting for `canon_mana.rs` (CR 118.3, 119.4,
//! 119.8, 601.2g, 605.1a). Zero heap allocations.

use gx_core::control::{Ctx, Env};
use gx_core::legal::operand::{Action, decode};
use gx_prog::spell::{Ability, leg};
use gx_state::event::{EmitStore, Event, EventKind};
use gx_state::journal::NoJournal;
use gx_view::ce::part::Program;
use gx_view::derive::{Buffer, ViewId};
use gx_view::repl_index;

use super::CanonSession;
use crate::canon_adapter::St;
use crate::canon_state::CountingRng;

/// Total life cost of `ab`'s fixed `leg::LIFE` legs (0 when none).
pub(super) fn life_cost(ab: &Ability<'_>) -> u32 {
    ab.costs
        .iter()
        .filter(|l| l.kind == leg::LIFE)
        .fold(0u32, |a, l| a.saturating_add(u32::from(l.n)))
}

/// Remaining life a candidate scan may commit to `leg::LIFE` mana abilities.
#[derive(Clone, Copy, Default)]
pub(super) struct LifeBudget {
    pub(super) budgeted: bool,
    pub(super) rem: Option<u32>,
    pub(super) limit: u32,
    pub(super) saw_life: bool,
}

impl LifeBudget {
    pub(super) fn fits<P: Program>(
        &mut self,
        s: &mut CanonSession<'_, P>,
        seat: u8,
        n: u32,
    ) -> bool {
        if n == 0 {
            return true;
        }
        self.saw_life = true;
        let rem = *self.rem.get_or_insert_with(|| {
            self.limit = s.payable_life(seat);
            self.limit
        });
        n <= if self.budgeted { rem } else { self.limit }
    }

    pub(super) fn charge(&mut self, n: u32) {
        if self.budgeted
            && let Some(rem) = self.rem.as_mut()
        {
            *rem = rem.saturating_sub(n);
        }
    }
}

impl<P: Program> CanonSession<'_, P> {
    /// Life `seat` can pay toward `leg::LIFE` costs (CR 119.4, 119.8).
    pub(super) fn payable_life(&mut self, seat: u8) -> u32 {
        let have = EmitStore::regions(self.g)
            .seats
            .get(usize::from(seat))
            .map_or(0, |s| s.life);
        let rem = u32::try_from(have).unwrap_or(0);
        if rem == 0 {
            return 0;
        }
        let (mut env, mut log) = (Env::new(&mut self.rng, self.book, &mut *self.x), ());
        let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(self.g, self.d, &mut log, &mut env);
        if cx.pull(ViewId::ReplIndex).is_ok()
            && let Ok(idx) = repl_index::read(&*cx.d)
            && idx.kinds() & EventKind::LoseLife.mask() != 0
        {
            let (ch, ev) = (cx.d.view(), Event::lose_life(0, seat, 1, 0));
            let c = gx_core::replace::probe(
                cx.g,
                cx.env.derive.prog,
                &idx,
                &ch,
                &ev,
                &repl_index::EMPTY,
                &[],
            );
            if !repl_index::is_empty(&c) && gx_core::replace::narrow(&idx, &c).1 {
                return 0;
            }
        }
        rem
    }

    /// Combined `leg::LIFE` cost of the steps currently stored in `mana_plan`.
    pub(super) fn plan_life_cost(&mut self, codes: &[u32]) -> u32 {
        (0..usize::from(self.mana_plan.len)).fold(0u32, |acc, i| {
            let (r, ab_i) = (self.mana_plan.refs[i], self.mana_plan.abils[i]);
            let step = codes.iter().find_map(|&c| match decode(c) {
                Action::Mana { slot, ability }
                    if ability == ab_i && self.refs.ref_of(self.g, slot) == Some(r) =>
                {
                    self.slot_ability(slot, ab_i).map(|ab| life_cost(&ab))
                }
                _ => None,
            });
            acc.saturating_add(step.unwrap_or(0))
        })
    }
}
