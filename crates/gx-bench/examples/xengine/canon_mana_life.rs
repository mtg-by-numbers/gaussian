//! Life-cost mana ability budgeting for `canon_mana.rs` (CR 118.3, 119.4,
//! 119.8, 601.2g, 605.1a), and the choice of the abilities that cost the payer
//! the least life (`canon.rs` grain rule 2, #4228). Zero heap allocations.

use gx_core::control::cast::autopay::plan::{self, Cand as PlanCand, MAX_CANDS, Yield};
use gx_core::control::{Ctx, Env};
use gx_core::legal::operand::{Action, decode};
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::{Ability, leg};
use gx_prog::spell_legs;
use gx_state::event::{EmitStore, Event, EventKind, mana as unit};
use gx_state::journal::NoJournal;
use gx_view::ce::part::Program;
use gx_view::derive::{Buffer, ViewId};
use gx_view::repl_index;

use super::objects::object_cost;
use super::{CanonSession, gives_up_self};
use crate::canon_adapter::St;
use crate::canon_state::CountingRng;

/// Whether a cost part is a condition on beginning the activation and is never
/// paid (CR 602.5b, 106.7): a window offers only an ability that meets it.
pub(in crate::canon_adapter) fn never_paid(kind: u8) -> bool {
    matches!(kind, leg::REQUIRES_CONTROL | leg::REQUIRES_SAME_NAME)
        || [
            spell_legs::COULD_PRODUCE,
            spell_legs::REQUIRES_POWER_SUM,
            spell_legs::REQUIRES_POWERS,
            spell_legs::REQUIRES_YARD,
            spell_legs::REQUIRES_OPPONENT,
        ]
        .contains(&kind)
}

/// Whether a cost leg takes the ability's own source away: a sacrifice (CR 701.21a)
/// or an exile (CR 406.2, 605.1a). Both are tried in the second pass.
pub(super) fn leaves_self(kind: u8) -> bool {
    kind == leg::SACRIFICE_SELF || kind == spell_legs::MOVE_SELF_EXILE
}

/// Total life cost of `ab`'s fixed `leg::LIFE` legs (0 when none).
pub(super) fn life_cost(ab: &Ability<'_>) -> u32 {
    ab.costs
        .iter()
        .filter(|l| l.kind == leg::LIFE)
        .fold(0u32, |a, l| a.saturating_add(u32::from(l.n)))
}

/// What `ab` takes from its controller's life: its life cost, and the constant
/// damage it deals or life it makes them lose as it adds mana (CR 119.4, 120.3a;
/// a mana ability has no target, CR 605.1a, so the player is its controller).
fn pain(ab: &Ability<'_>) -> u32 {
    ab.effect.ops.iter().fold(life_cost(ab), |sum, &op| {
        let at = if op.is(Opcode::DealDamage) || op.is(Opcode::DealDamageUnpreventable) {
            2
        } else if op.is(Opcode::LoseLife) {
            1
        } else {
            return sum;
        };
        let n = match Instr::decode(op).ok().and_then(|i| i.args.get(at).copied()) {
            Some(Arg::Imm(v)) => u32::from(v),
            Some(Arg::Const(k)) => ab.effect.consts.get(usize::from(k)).copied().unwrap_or(0),
            _ => 0,
        };
        sum.saturating_add(n)
    })
}

/// Most chosen sources with a painful and a cheaper ability that
/// [`CanonSession::least_life`] weighs; any past them keep every ability.
const MAX_PAINFUL: usize = 6;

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

impl<'a, P: Program> CanonSession<'a, P> {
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

    /// Re-assigns the chosen sources' abilities (`assigned`, as
    /// `plan::assign_admit` left it) so that the payment costs its payer the
    /// least life, then by the first printed ability, source by source in
    /// ascending key order (`canon.rs` grain rule 2). The sources stay the same.
    pub(super) fn least_life(
        &mut self,
        codes: &[u32],
        (pool, pips, admit): (&[u32; unit::CELLS], &[u8; 8], u128),
        (cands, chosen): (&[PlanCand], &[bool]),
        assigned: &mut [u8],
    ) {
        let mut cost = [[0u32; unit::TYPES]; MAX_CANDS];
        let (mut order, mut n) = ([0usize; MAX_CANDS], 0);
        let (mut painful, mut k) = ([(0usize, 0u8); MAX_PAINFUL], 0);
        for (i, c) in cands.iter().enumerate().filter(|&(i, _)| chosen[i]) {
            let Yield::Flex { mask, abil, .. } = c.yield_ else {
                continue;
            };
            (order[n], n) = (i, n + 1);
            let types = || (0..unit::TYPES).filter(move |&t| mask & (1 << t) != 0);
            // An ability that takes an object is worth a choice too: the first
            // printed of the source's abilities may be one that does not.
            let (mut takes, mut plain) = (false, false);
            for t in types() {
                let of = self.ability_at(codes, c.key, abil[t]);
                cost[i][t] = of.as_ref().map_or(0, pain);
                let object = of.is_some_and(|ab| object_cost(&ab, true) || gives_up_self(&ab));
                (takes, plain) = (takes || object, plain || !object);
            }
            let least = types().map(|t| cost[i][t]).min().unwrap_or(0);
            let cheap = types()
                .filter(|&t| cost[i][t] == least)
                .fold(0u8, |m, t| m | 1 << t);
            if (cheap != mask || (takes && plain)) && k < MAX_PAINFUL {
                (painful[k], k) = ((i, cheap), k + 1);
            }
        }
        if k == 0 {
            return;
        }
        order[..n].sort_unstable_by_key(|&i| cands[i].key);
        let m = cands.len();
        let mut best: Option<(u32, [u8; MAX_CANDS], [u8; MAX_CANDS])> = None;
        for set in 0u32..1 << k {
            let mut work = [PlanCand::EMPTY; MAX_CANDS];
            work[..m].copy_from_slice(cands);
            for (_, &(i, cheap)) in painful[..k]
                .iter()
                .enumerate()
                .filter(|&(j, _)| set & (1 << j) == 0)
            {
                narrow(&mut work[i], cheap);
            }
            let mut out = [unit::NO_TYPE; MAX_CANDS];
            let mut pays = |w: &[PlanCand; MAX_CANDS]| {
                plan::assign_admit(pool, pips, &w[..m], chosen, admit, &mut out[..m]).then_some(out)
            };
            let Some(mut got) = pays(&work) else { continue };
            // The first printed ability that still pays, source by source.
            let mut used = [u8::MAX; MAX_CANDS];
            for (slot, &i) in used.iter_mut().zip(&order[..n]) {
                let Yield::Flex { mask, abil, .. } = work[i].yield_ else {
                    continue;
                };
                for a in 0..abil
                    .iter()
                    .filter(|&&a| a != u8::MAX)
                    .max()
                    .map_or(0, |&a| a + 1)
                {
                    let of = (0..unit::TYPES)
                        .filter(|&t| abil[t] == a)
                        .fold(0u8, |m, t| m | 1 << t)
                        & mask;
                    if of == 0 {
                        continue;
                    }
                    let kept = work[i];
                    narrow(&mut work[i], of);
                    if let Some(g) = pays(&work) {
                        (got, *slot) = (g, a);
                        break;
                    }
                    work[i] = kept;
                }
            }
            let life = order[..n]
                .iter()
                .map(|&i| cost[i].get(usize::from(got[i])).copied().unwrap_or(0))
                .sum();
            if best.as_ref().is_none_or(|b| (life, &used) < (b.0, &b.1)) {
                best = Some((life, used, got));
            }
        }
        if let Some((_, _, got)) = best {
            assigned.copy_from_slice(&got[..m]);
        }
    }

    /// Ability `ability` of the source with ref `key`, offered in `codes`.
    fn ability_at(&mut self, codes: &[u32], key: u32, ability: u8) -> Option<Ability<'a>> {
        codes.iter().find_map(|&c| match decode(c) {
            Action::Mana { slot, ability: a }
                if a == ability && self.refs.ref_of(self.g, slot).map(u32::from) == Some(key) =>
            {
                self.slot_ability(slot, a)
            }
            _ => None,
        })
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

/// Leaves `c` only the mana types of `keep`.
const fn narrow(c: &mut PlanCand, keep: u8) {
    if let Yield::Flex { mask, .. } = &mut c.yield_ {
        *mask &= keep;
    }
}
