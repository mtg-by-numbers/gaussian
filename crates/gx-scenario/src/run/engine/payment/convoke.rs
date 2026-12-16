//! `gx-scenario::run::engine::payment::convoke`: CR 702.51a uniqueness check
//! for unscripted convoke payments in the compliance adapter
//! ([docs/compliance.md](../../../../../docs/compliance.md#driving)).

use super::ordered::ManaSources;
use super::{Pips, not_impl};
use crate::run::Refusal;
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{class, code};
use gx_core::mana;
use gx_prog::spell::GENERIC;

/// Sentinel carried by [`Refusal::NotImpl`] when a convoke cost has two or
/// more minimal legal sets of creatures and the player did not name them
/// (CR 702.51a).
pub const AMBIGUOUS_CONVOKE: &str = "convoke:ambiguous";

/// Plans a convoke tap list only when one minimal legal set of creatures pays
/// `plan` with `supply` (CR 702.51a); returns `Ok(vec![])` when none pays and
/// `Err(NotImpl(AMBIGUOUS_CONVOKE))` when two or more minimal sets pay.
pub(super) fn plan_unique(
    cands: &[(u16, u8, bool)],
    (plan, admit, supply): (&Pips, u128, &mana::Supply),
    sources: Option<&ManaSources>,
    avoid: &[u16],
) -> Result<Vec<u32>, Refusal> {
    if !avoid.is_empty() {
        let kept: Vec<_> = cands
            .iter()
            .copied()
            .filter(|c| !avoid.contains(&c.0))
            .collect();
        if let Some(res) = resolve(&kept, (plan, admit, supply), sources, (avoid, true)) {
            return res;
        }
        return resolve(cands, (plan, admit, supply), sources, (&[], false))
            .unwrap_or(Ok(Vec::new()));
    }
    Ok(resolve(cands, (plan, admit, supply), sources, (&[], true))
        .transpose()?
        .unwrap_or_default())
}

fn resolve(
    active: &[(u16, u8, bool)],
    cost: (&Pips, u128, &mana::Supply),
    sources: Option<&ManaSources>,
    base: (&[u16], bool),
) -> Option<Result<Vec<u32>, Refusal>> {
    let can_pay = |subset: &[(u16, u8, bool)]| can_pay_subset(subset, cost, sources, base);
    if !can_pay(active) {
        return None;
    }
    let mut min_set = active.to_vec();
    let mut order: Vec<_> = active.iter().map(|&(s, _, m)| (s, m)).collect();
    order.sort_by_key(|&(slot, is_mana)| (!is_mana, core::cmp::Reverse(slot)));
    for (slot, _) in order {
        let trial: Vec<_> = min_set.iter().copied().filter(|c| c.0 != slot).collect();
        if can_pay(&trial) {
            min_set = trial;
        }
    }
    if min_set.iter().any(|&(s, _, _)| {
        let without: Vec<_> = active.iter().copied().filter(|c| c.0 != s).collect();
        can_pay(&without)
    }) {
        return Some(Err(not_impl(AMBIGUOUS_CONVOKE)));
    }
    min_set.sort_by_key(|c| c.0);
    Some(Ok(min_set
        .into_iter()
        .map(|(s, _, _)| code(class::CHOOSE, OBJECT_BASE + u32::from(s)))
        .collect()))
}

fn can_pay_subset(
    cands: &[(u16, u8, bool)],
    (plan, admit, supply): (&Pips, u128, &mana::Supply),
    sources: Option<&ManaSources>,
    (base_avoid, supply_matches_base): (&[u16], bool),
) -> bool {
    let supply_for = |extra: &[u16]| {
        if extra.is_empty() && supply_matches_base {
            return *supply;
        }
        sources
            .and_then(|src| src.supply_excluding(base_avoid, extra))
            .unwrap_or(*supply)
    };
    let dorks: Vec<_> = cands.iter().copied().filter(|c| c.2).collect();
    if dorks.is_empty() || sources.is_none() {
        return can_pay_fixed(cands, plan, admit, &supply_for(&[]));
    }
    let non_mana: Vec<_> = cands.iter().copied().filter(|c| !c.2).collect();
    let check_dorks = |chosen: &[(u16, u8, bool)]| {
        let ex: Vec<u16> = chosen.iter().map(|c| c.0).collect();
        let mut active = non_mana.clone();
        active.extend_from_slice(chosen);
        can_pay_fixed(&active, plan, admit, &supply_for(&ex))
    };
    if dorks.len() <= 6 {
        (0..(1usize << dorks.len())).any(|mask| {
            let chosen: Vec<_> = dorks
                .iter()
                .enumerate()
                .filter(|&(i, _)| mask & (1 << i) != 0)
                .map(|(_, &c)| c)
                .collect();
            check_dorks(&chosen)
        })
    } else {
        check_dorks(&[]) || dorks.iter().any(|&d| check_dorks(&[d])) || check_dorks(&dorks)
    }
}

fn can_pay_fixed(
    cands: &[(u16, u8, bool)],
    plan: &Pips,
    admit: u128,
    supply: &mana::Supply,
) -> bool {
    if mana::pays(supply, plan, admit) {
        return true;
    }
    if cands.is_empty() {
        return false;
    }
    let mut cap = [0u8; GENERIC];
    for &(_, allow, _) in cands {
        for (k, c) in cap.iter_mut().enumerate() {
            if plan[k] > 0 && allow & (1 << k) != 0 {
                *c = c.saturating_add(1).min(plan[k]);
            }
        }
    }
    let mut ord: Vec<usize> = (0..cands.len()).collect();
    ord.sort_by_key(|&i| (cands[i].1 & (1 << GENERIC) != 0, i));
    let mut col = [0u8; GENERIC];
    dfs_col(0, 0, &mut col, (cands, &ord, plan, admit, supply, &cap))
}

type FixedArgs<'a> = (
    &'a [(u16, u8, bool)],
    &'a [usize],
    &'a Pips,
    u128,
    &'a mana::Supply,
    &'a [u8; GENERIC],
);

fn dfs_col(k: usize, used: usize, col: &mut [u8; GENERIC], a: FixedArgs<'_>) -> bool {
    let (cands, ord, plan, admit, supply, cap) = a;
    if k == GENERIC {
        let leftover_gen = if used == 0 {
            cands.iter().filter(|c| c.1 & (1 << GENERIC) != 0).count()
        } else {
            let mut req = Vec::with_capacity(used);
            for (p, &cnt) in col.iter().enumerate() {
                req.resize(req.len() + usize::from(cnt), p as u8);
            }
            let mut matched = vec![usize::MAX; cands.len()];
            for u in 0..req.len() {
                if !augment(
                    u,
                    &req,
                    cands,
                    ord,
                    &mut matched,
                    &mut vec![false; cands.len()],
                ) {
                    return false;
                }
            }
            (0..cands.len())
                .filter(|&j| matched[j] == usize::MAX && cands[j].1 & (1 << GENERIC) != 0)
                .count()
        };
        let mut rem = *plan;
        for (p, &cnt) in col.iter().enumerate() {
            rem[p] -= cnt;
        }
        rem[GENERIC] = rem[GENERIC].saturating_sub(leftover_gen.min(usize::from(u8::MAX)) as u8);
        return mana::pays(supply, &rem, admit);
    }
    let max_d = cap[k].min((cands.len() - used).min(usize::from(u8::MAX)) as u8);
    for d in 0..=max_d {
        col[k] = d;
        if dfs_col(k + 1, used + usize::from(d), col, a) {
            return true;
        }
    }
    col[k] = 0;
    false
}

fn augment(
    u: usize,
    req: &[u8],
    cands: &[(u16, u8, bool)],
    ord: &[usize],
    matched: &mut [usize],
    seen: &mut [bool],
) -> bool {
    let bit = 1u8 << req[u];
    for &j in ord {
        if !seen[j] && cands[j].1 & bit != 0 {
            seen[j] = true;
            if matched[j] == usize::MAX || augment(matched[j], req, cands, ord, matched, seen) {
                matched[j] = u;
                return true;
            }
        }
    }
    false
}

pub(super) fn assign_pips(plan: &Pips, a: &[u8]) -> Option<Pips> {
    fn dfs(u: usize, a: &[u8], pl: &Pips, us: &mut [u8; 8], m: &mut [u8], v: &mut u8) -> bool {
        let mut b = a.get(u).copied().unwrap_or(0) & 0x7f & !*v;
        while b != 0 {
            let k = b.trailing_zeros() as usize;
            b &= b - 1;
            *v |= 1 << k;
            let open = us.get(k).copied().unwrap_or(0) < pl.get(k).copied().unwrap_or(0);
            if open || (0..a.len()).any(|j| m.get(j) == Some(&(k as u8)) && dfs(j, a, pl, us, m, v))
            {
                if open && let Some(d) = us.get_mut(k) {
                    *d += 1;
                }
                if let Some(d) = m.get_mut(u) {
                    *d = k as u8;
                }
                return true;
            }
        }
        false
    }
    let (mut us, mut m) = ([0u8; 8], vec![u8::MAX; a.len()]);
    for col in [true, false] {
        for (u, &al) in a.iter().enumerate() {
            let can = al & (1 << GENERIC) != 0;
            if can != col && !dfs(u, a, plan, &mut us, &mut m, &mut 0) && col {
                return None;
            }
        }
    }
    let rem = m.iter().filter(|&&x| x == u8::MAX).count();
    let g = usize::from(plan[GENERIC]);
    (rem <= g).then(|| {
        us[GENERIC] = rem as u8;
        us
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_core::control::cast::autopay::plan as aplan;
    use gx_state::event::mana as unit;

    const W: u8 = 1 << 0;
    const U: u8 = 1 << 1;
    const G: u8 = 1 << 4;
    const GEN: u8 = 1 << GENERIC;

    fn pick(slot: u16) -> u32 {
        code(class::CHOOSE, OBJECT_BASE + u32::from(slot))
    }

    fn dorks(slots: &[(u16, u8)]) -> (ManaSources, mana::Supply) {
        let mut cands = [aplan::Cand::EMPTY; aplan::MAX_CANDS];
        for (i, &(slot, ty)) in slots.iter().enumerate() {
            let mut words = [0u32; aplan::MAX_WORDS];
            words[0] = unit::word(unit::key(0, ty, unit::GENERIC), 1);
            cands[i] = aplan::Cand {
                key: u32::from(slot),
                creature: true,
                yield_: aplan::Yield::Fixed {
                    words,
                    len: 1,
                    abil: 0,
                },
            };
        }
        let src = ManaSources {
            pool: [0; unit::CELLS],
            cands,
            len: slots.len(),
        };
        let sup = src.supply_excluding(&[], &[]).unwrap();
        (src, sup)
    }

    #[test]
    fn unique_handles_multicolour_and_dual_use_mana_dorks() {
        let mut cells = [0u32; unit::CELLS];
        mana::merge(&mut cells, unit::word(unit::key(0, 0, unit::GENERIC), 1));
        let sup0 = mana::Supply::of(cells);
        let run = |c, p, s, src| plan_unique(c, (p, 0, s), src, &[]);
        assert_eq!(
            run(
                &[(10, W | U | GEN, false)],
                &[1, 1, 0, 0, 0, 0, 0, 0],
                &sup0,
                None
            ),
            Ok(vec![pick(10)])
        );
        let plan = [0, 0, 0, 0, 1, 0, 0, 1];
        let (src, sup) = dorks(&[(2, 1), (3, 1)]);
        assert_eq!(
            run(
                &[(2, G | GEN, true), (3, G | GEN, true)],
                &plan,
                &sup,
                Some(&src)
            ),
            Err(not_impl(AMBIGUOUS_CONVOKE))
        );
        let (src1, sup1) = dorks(&[(3, 1)]);
        assert_eq!(
            run(
                &[(2, G | GEN, false), (3, G | GEN, true)],
                &plan,
                &sup1,
                Some(&src1)
            ),
            Ok(vec![pick(2)])
        );
    }
}
