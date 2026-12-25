//! A payment is planned again when a step made more mana than planned
//! (D-XPAR1; CR 601.2g, 605.4a; `canon.rs` grain rule 2): a permanent that adds
//! mana "whenever you tap a land for mana" does so at once, and the sources the
//! first plan still holds may no longer be the fewest.

use gx_core::control::{Decision, Outcome, StepError};
use gx_core::legal::operand::{Action, decode};
use gx_state::event::mana as unit;
use gx_view::ce::part::Program;

use super::{CanonSession, altpay};

impl<P: Program> CanonSession<'_, P> {
    /// How many units `seat`'s pool holds.
    fn pool_units(&mut self, seat: u8) -> u32 {
        let pool = gx_core::mana::pool(self.g, seat);
        pool.iter().map(|&c| u32::from(unit::count(c))).sum()
    }

    /// Takes the planned step `idx` of `codes` and remembers what the pool
    /// should hold after it.
    pub(super) fn planned_step(
        &mut self,
        d: &Decision,
        idx: u16,
        codes: &[u32],
    ) -> Result<Outcome, StepError> {
        let before = self.pool_units(d.seat);
        let code = codes.get(usize::from(idx)).copied().unwrap_or(0);
        let expect = match decode(code) {
            Action::Mana { slot, ability } => {
                let admit = self.cast_admit(d);
                let admit = self.widest(d.seat, admit, true);
                self.slot_ability(slot, ability).map(|ab| {
                    let cost: u32 = ab.cost.iter().map(|&n| u32::from(n)).sum();
                    // A branched ability: the one unit the plan counts on.
                    let y = self.linear_yield(d.seat, slot, &ab, admit);
                    let made = y.map_or(1, |y| u32::from(y.total));
                    (before + made).saturating_sub(cost)
                })
            }
            _ => Some(before),
        };
        self.mana_plan.expect = expect.unwrap_or(u32::MAX);
        self.pay_step(d, idx, codes)
    }

    /// The next step of the plan for payment `d`, planned again where it must be.
    pub(super) fn next_step(&mut self, d: &Decision, codes: &[u32]) -> Option<u16> {
        self.plan_again(d, codes);
        if let Some(idx) = self.next_planned_mana(codes) {
            return Some(idx);
        }
        // An object a planned ability's cost took may itself have been
        // planned: what is left to pay is planned again.
        self.compute_mana_plan(d, codes).ok()?;
        self.next_planned_mana(codes)
    }

    /// The entry of `codes` that takes the next step of the stored plan.
    fn next_planned_mana(&mut self, codes: &[u32]) -> Option<u16> {
        let len = usize::from(self.mana_plan.len);
        for pi in 0..len {
            if self.mana_plan.used & (1u32 << pi) != 0 {
                continue;
            }
            let want_ref = self.mana_plan.refs[pi];
            let want_ab = self.mana_plan.abils[pi];
            if let Some(ci) = altpay::open_code(want_ab, codes) {
                return Some(ci);
            }
            for (ci, &c) in codes.iter().enumerate() {
                let Action::Mana { slot, ability } = decode(c) else {
                    continue;
                };
                if ability == want_ab && self.refs.ref_of(self.g, slot) == Some(want_ref) {
                    self.mana_plan.used |= 1u32 << pi;
                    return Some(ci as u16);
                }
            }
        }
        None
    }

    /// Plans the rest of payment `d` from the pool as it stands when the last
    /// step made more mana than planned. The old plan stays where no new one is
    /// found.
    fn plan_again(&mut self, d: &Decision, codes: &[u32]) {
        if self.pool_units(d.seat) <= self.mana_plan.expect {
            return;
        }
        let old = self.mana_plan;
        if self.compute_mana_plan(d, codes).is_err() {
            self.mana_plan = old;
        }
        self.mana_plan.expect = u32::MAX;
    }
}
