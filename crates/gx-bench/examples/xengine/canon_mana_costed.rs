//! The canonical plan's sources whose mana ability costs mana (D-XPAR1;
//! CR 605.1a, 601.2g, 605.3a; `canon.rs` grain rule 2).
//!
//! Such a source (`{U}, {T}: Add {C}{C}{C}`) counts as one source together with
//! the sources that pay its cost: its candidate is keyed by its own ref and adds
//! its own yield, and the payers, chosen by the plan's rule over the other
//! sources, leave the window's candidates and join the stored plan beside it.
//! The window lists such an ability only once the pool pays its cost (CR 605.3b
//! has no window inside a window), so it is not among the offered codes at the
//! first pose: the pass reads the seat's permanents, and a planned source not
//! offered when its turn comes is skipped until the payer's mana is in the pool.
//!
//! The pass runs only when no set without such a source pays, so a window that
//! plans today is unchanged, and for one such source every set of the pass holds
//! it and its payers, which add the same to each set's sums. With more than one,
//! each source's payers are chosen in ascending ref order from what is left.

use gx_compile::layout::types;
use gx_core::control::activate::MAX_ABILITIES;
use gx_core::control::cast::autopay::plan::{self, Cand as PlanCand, MAX_CANDS};
use gx_core::control::cast::autopay::pure_ops_admit;
use gx_prog::spell::{Ability, leg};
use gx_state::event::{EmitStore, mana as unit};
use gx_state::zone::{self, status};
use gx_view::act_sets;
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::Buffer;

use super::CanonSession;
use super::multi::fixed_cand_of;

/// Whether `ab` is a `{T}` mana ability with a mana cost and no other cost part
/// (CR 605.1a): the shape this pass reads.
fn costed_shape(ab: &Ability<'_>) -> bool {
    ab.mana
        && ab.tap
        && ab.cost != [0; 8]
        && ab.costs.iter().all(|l| l.kind == leg::REQUIRES_CONTROL)
}

/// The sources that pay the costed candidates' costs: `(ref, ability)`, up to
/// [`MAX_CANDS`].
pub(super) struct Payers {
    pub(super) len: usize,
    pub(super) steps: [(u16, u8); MAX_CANDS],
}

impl Payers {
    pub(super) const fn new() -> Self {
        Self {
            len: 0,
            steps: [(0, u8::MAX); MAX_CANDS],
        }
    }
}

impl<P: Program> CanonSession<'_, P> {
    /// Appends a candidate to `cands[n..]` for each untapped permanent `seat`
    /// controls with a costed mana ability that adds constant mana, noting its
    /// cost in `costs`. Returns the new count; `None` when they do not fit.
    pub(super) fn add_costed(
        &mut self,
        seat: u8,
        cands: &mut [PlanCand; MAX_CANDS],
        costs: &mut [[u8; 8]; MAX_CANDS],
        mut n: usize,
        admit: u128,
    ) -> Option<usize> {
        let mut found = [(0u16, 0u8); MAX_CANDS];
        let mut nf = 0usize;
        {
            let v = self.d.view();
            let copies = chars::copies(v.ce_orders);
            let r = EmitStore::regions(self.g);
            for &si in zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)) {
                let Some(s) = r.slots.get(usize::from(si)) else {
                    continue;
                };
                if s.status & (status::PHASED_OUT | status::TAPPED) != 0 {
                    continue;
                }
                let Some(e) = chars::get(&v, usize::from(si)) else {
                    continue;
                };
                if e.controller() != seat {
                    continue;
                }
                // CR 302.6, 702.10c: a creature taps for `{T}` unless it is
                // summoning sick and has no haste.
                if s.status & status::SICK != 0
                    && chars::types(&e) & types::CREATURE != 0
                    && !chars::has(&e, chars::kw::HASTE)
                {
                    continue;
                }
                if e.flags & chars::ch_flag::LOST_ALL != 0 && e.granted == 0 {
                    continue;
                }
                let face = chars::ability_face(self.book, copies, s, v.chars, usize::from(si));
                if face.is_none() && e.granted == 0 {
                    continue;
                }
                for i in 0..MAX_ABILITIES {
                    let Some(ab) = act_sets::ability_at(self.book, &v, face, usize::from(si), i)
                    else {
                        continue;
                    };
                    if costed_shape(&ab) && pure_ops_admit(&ab, admit) != 0 {
                        *found.get_mut(nf)? = (si, i);
                        nf += 1;
                        break;
                    }
                }
            }
        }
        for &(slot, i) in &found[..nf] {
            let obj_ref = self.refs.ref_of(self.g, slot)?;
            let creature = self.slot_is_creature(slot);
            let ab = self.slot_ability(slot, i)?;
            *cands.get_mut(n)? = fixed_cand_of(u32::from(obj_ref), creature, &ab, i)?;
            *costs.get_mut(n)? = ab.cost;
            n += 1;
        }
        Some(n)
    }
}

/// Takes from `cands[..n]` the sources that pay each costed candidate's cost
/// (`costs[i]` is nonzero for a costed one), in ascending ref order, and drops a
/// costed candidate no other source pays. Returns the count left, compacted in
/// place; the payers go in `out`.
pub(super) fn take_payers(
    cands: &mut [PlanCand; MAX_CANDS],
    costs: &[[u8; 8]; MAX_CANDS],
    n: usize,
    admit: u128,
    out: &mut Payers,
) -> usize {
    let mut gone = [false; MAX_CANDS];
    let mut order = [0usize; MAX_CANDS];
    let mut k = 0;
    for (i, c) in costs.iter().enumerate().take(n) {
        if *c != [0; 8] {
            order[k] = i;
            k += 1;
        }
    }
    order[..k].sort_unstable_by_key(|&i| cands[i].key);
    for &c in &order[..k] {
        let mut idx = [0usize; MAX_CANDS];
        let mut plain = [PlanCand::EMPTY; MAX_CANDS];
        let mut m = 0;
        for i in 0..n {
            if !gone[i] && costs[i] == [0; 8] {
                idx[m] = i;
                plain[m] = cands[i];
                m += 1;
            }
        }
        let pool = [0; unit::CELLS];
        let mut chosen = [false; MAX_CANDS];
        let mut assigned = [unit::NO_TYPE; MAX_CANDS];
        let paid = plan::best_admit(&pool, &costs[c], &plain[..m], admit, &mut chosen[..m])
            .is_some()
            && plan::assign_admit(
                &pool,
                &costs[c],
                &plain[..m],
                &chosen[..m],
                admit,
                &mut assigned[..m],
            );
        if !paid {
            gone[c] = true;
            continue;
        }
        for j in (0..m).filter(|&j| chosen[j]) {
            gone[idx[j]] = true;
            let step = u16::try_from(plain[j].key)
                .ok()
                .zip(plain[j].ability_for(assigned[j]));
            match (step, out.steps.get_mut(out.len)) {
                (Some(s), Some(dst)) => {
                    *dst = s;
                    out.len += 1;
                }
                // Not storable: this costed source is not planned.
                _ => gone[c] = true,
            }
        }
    }
    let mut left = 0;
    for i in 0..n {
        if !gone[i] {
            cands[left] = cands[i];
            left += 1;
        }
    }
    left
}
