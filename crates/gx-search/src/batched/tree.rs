//! N-seat max-n IS-MCTS tree with availability counts and virtual loss.
//! Design: [14-speed-alloc.md](../../../../docs/hld/14-speed-alloc.md);
//! module map in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use crate::tree::node::isqrt;

pub const SEATS: usize = crate::sim::SEATS;
pub const ONE_Q16: i64 = 65_536;
const ONE: i128 = ONE_Q16 as i128;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VlEdge {
    pub code: u32,
    pub prior_q16: u16,
    pub child: Option<u32>,
    pub visits: u32,
    pub vl_visits: u32,
    pub avail: u32,
    pub value_sum: [i64; SEATS],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RootEdgeStat {
    pub code: u32,
    pub visits: u32,
    pub avail: u32,
    pub prior_q16: u16,
    pub q_value: i64,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VlNode {
    pub seat: u8,
    pub expanded: bool,
    pub visits: u32,
    pub value_sum: [i64; SEATS],
    pub edges: Vec<VlEdge>,
}
/// Arena-backed N-seat max-n IS-MCTS tree with virtual loss.
#[derive(Clone, Debug)]
pub struct VlTree {
    pub nodes: Vec<VlNode>,
}

/// Parameters for root-level Gumbel completed-Q selection.
#[derive(Clone, Copy, Debug)]
pub struct GumbelRootOpts {
    pub m: u16,
    pub c_scale_q16: i64,
    pub max_n_cap: u32,
    pub vl_penalty_q16: i64,
}

impl VlTree {
    pub fn new(seat: u8) -> Self {
        Self {
            nodes: vec![node_for(seat)],
        }
    }
    pub fn total_vl_visits(&self) -> u32 {
        self.nodes
            .iter()
            .map(|n| n.edges.iter().map(|e| e.vl_visits).sum::<u32>())
            .sum()
    }
    pub fn note_avail(&mut self, node: u32, legal: &[u32]) {
        if let Some(n) = self.nodes.get_mut(node as usize) {
            for e in n.edges.iter_mut().filter(|e| legal.contains(&e.code)) {
                e.avail = e.avail.saturating_add(1);
            }
        }
    }
    /// Integer PUCT with availability and virtual loss; ties go to lowest `legal` index.
    pub fn select_puct(&self, node: u32, legal: &[u32], cp: u32, vp: i64) -> Option<(usize, u32)> {
        let n = self.nodes.get(node as usize)?;
        let (seat, mut ps, mut m) = (usize::from(n.seat) % SEATS, 0i128, 0usize);
        for e in n.edges.iter().filter(|e| legal.contains(&e.code)) {
            (ps, m) = (ps + i128::from(e.prior_q16), m + 1);
        }
        let mut best: Option<(i128, usize, u32)> = None;
        for &code in legal {
            if let Some(ei) = n.edges.iter().position(|e| e.code == code) {
                let s = puct(&n.edges[ei], seat, (ps, m), (cp, vp));
                if best.is_none_or(|(bs, _, _)| s > bs) {
                    best = Some((s, ei, code));
                }
            }
        }
        best.map(|(_, ei, code)| (ei, code))
    }
    pub fn apply_virtual_loss(&mut self, path: &[(u32, usize)]) {
        self.vl(path, 1);
    }
    pub fn revert_virtual_loss(&mut self, path: &[(u32, usize)]) {
        self.vl(path, -1);
    }
    /// Reverts VL, merges newly observed `legal` edges into the leaf, and backs up `values`.
    pub fn expand_and_backup(
        &mut self,
        path: &[(u32, usize)],
        seat: u8,
        legal: &[u32],
        priors: &[u16],
        vals: &[i64],
    ) {
        self.vl(path, -1);
        let id = match (path.last(), legal.is_empty()) {
            (None, _) => Some(0),
            (Some(_), true) => None,
            (Some(&(p, ei)), false) => self.ensure_child(p, ei, seat),
        };
        if let Some(id) = id {
            let n = &mut self.nodes[id as usize];
            for (i, &code) in legal.iter().enumerate() {
                if !n.edges.iter().any(|e| e.code == code) {
                    let prior_q16 = priors.get(i).copied().unwrap_or(0);
                    n.edges.push(VlEdge {
                        code,
                        prior_q16,
                        ..Default::default()
                    });
                }
            }
            (n.expanded, n.visits) = (true, n.visits.saturating_add(1));
            add_vals(&mut n.value_sum, vals);
        }
        self.backup_terminal(path, vals);
    }
    /// Backs up `values` along `path` without touching virtual-loss counts.
    pub fn backup_terminal(&mut self, path: &[(u32, usize)], vals: &[i64]) {
        for &(ni, ei) in path {
            let n = &mut self.nodes[ni as usize];
            n.visits = n.visits.saturating_add(1);
            add_vals(&mut n.value_sum, vals);
            let e = &mut n.edges[ei];
            (e.visits, e.avail) = (e.visits.saturating_add(1), e.avail.max(e.visits + 1));
            add_vals(&mut e.value_sum, vals);
        }
    }
    /// Highest-visit root action (ties by root Q, then lowest edge index).
    pub fn best_action(&self) -> Option<u32> {
        let (r, s) = (&self.nodes[0], usize::from(self.nodes[0].seat) % SEATS);
        let mut best: Option<((u32, i64), u32)> = None;
        for e in &r.edges {
            let k = (e.visits, mean_or(e, s, i64::from(e.prior_q16)));
            if best.is_none_or(|(bk, _)| k > bk) {
                best = Some((k, e.code));
            }
        }
        best.map(|(_, c)| c)
    }
    /// Selects the final root action under Gumbel min-max completed-Q scoring
    /// (`gumbel + log2_prior + (50 + max_n.min(max_n_cap)) * c_scale * q_norm`),
    /// falling back to [`Self::best_action`] when no root edge was visited.
    pub fn best_action_gumbel(
        &self,
        gumbels_q16: &[i64],
        c_scale_q16: i64,
        max_n_cap: u32,
    ) -> Option<u32> {
        let r = &self.nodes[0];
        if r.edges.is_empty() {
            return None;
        }
        let s = usize::from(r.seat) % SEATS;
        let max_n = r.edges.iter().map(|e| e.visits).max().unwrap_or(0);
        if max_n == 0 {
            return self.best_action();
        }
        let v_mix = root_v_mix(r, s);
        let (q_min, q_span) = root_q_minmax(r, s, v_mix);
        let sigma_mult = i128::from(50 + max_n.min(max_n_cap)) * i128::from(c_scale_q16);
        let mut best: Option<(i128, u32)> = None;
        for (i, e) in r.edges.iter().enumerate() {
            if e.visits == 0 {
                continue;
            }
            let q = mean_or(e, s, v_mix);
            let q_norm = i128::from(q - q_min) * ONE / i128::from(q_span);
            let g = i128::from(gumbels_q16.get(i).copied().unwrap_or(0));
            let lp = i128::from(log2_q16(u32::from(e.prior_q16.max(1))));
            let score = g + lp + (sigma_mult * q_norm) / ONE;
            if best.is_none_or(|(bs, _)| score > bs) {
                best = Some((score, e.code));
            }
        }
        best.map(|(_, c)| c).or_else(|| self.best_action())
    }

    /// Root-level Gumbel selection for single-tree batched IS-MCTS: scores legal
    /// root actions by `gumbel + log2_prior + sigma(q_norm)` (min-max normalised,
    /// capped at `max_n_cap`), restricting to the top-`m` scored legal actions and
    /// selecting the least-visited (incl. virtual loss) among them so `vl_batch`
    /// leaves explore in parallel without collapsing onto one branch.
    pub fn select_gumbel_root(
        &self,
        legal: &[u32],
        gumbels_q16: &[i64],
        opts: GumbelRootOpts,
    ) -> Option<(usize, u32)> {
        let GumbelRootOpts {
            m,
            c_scale_q16,
            max_n_cap,
            vl_penalty_q16: vp,
        } = opts;
        let r = self.nodes.first()?;
        let s = usize::from(r.seat) % SEATS;
        let max_n = r
            .edges
            .iter()
            .map(|e| e.visits.saturating_add(e.vl_visits))
            .max()
            .unwrap_or(0);
        let v_mix = root_v_mix(r, s);
        let (q_min, q_span) = root_q_minmax(r, s, v_mix);
        let sigma_mult = i128::from(50 + max_n.min(max_n_cap)) * i128::from(c_scale_q16);

        let mut scored: Vec<(i128, u32, usize, u32)> = Vec::with_capacity(legal.len());
        for &code in legal {
            if let Some(ei) = r.edges.iter().position(|e| e.code == code) {
                let e = &r.edges[ei];
                let ne = e.visits.saturating_add(e.vl_visits);
                let q = if ne > 0 {
                    (i128::from(e.value_sum[s]) - i128::from(e.vl_visits) * i128::from(vp))
                        / i128::from(ne)
                } else {
                    i128::from(v_mix)
                };
                let q_norm = (q - i128::from(q_min)) * ONE / i128::from(q_span);
                let g = i128::from(gumbels_q16.get(ei).copied().unwrap_or(0));
                let lp = i128::from(log2_q16(u32::from(e.prior_q16.max(1))));
                let score = g + lp + (sigma_mult * q_norm) / ONE;
                scored.push((score, ne, ei, code));
            }
        }
        if scored.is_empty() {
            return None;
        }
        // Keep top-`m` by Gumbel score, then pick the least-visited among them (ties by highest score).
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.2.cmp(&b.2)));
        let cap = usize::from(m.max(1)).min(scored.len());
        scored[..cap]
            .iter()
            .min_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
            .map(|&(_, _, ei, code)| (ei, code))
    }

    pub fn root_stats(&self) -> Vec<RootEdgeStat> {
        let (r, s) = (&self.nodes[0], usize::from(self.nodes[0].seat) % SEATS);
        let row = |e: &VlEdge| {
            let (code, visits, avail, prior_q16) = (e.code, e.visits, e.avail, e.prior_q16);
            RootEdgeStat {
                code,
                visits,
                avail,
                prior_q16,
                q_value: mean_or(e, s, 0),
            }
        };
        r.edges.iter().map(row).collect()
    }
    fn vl(&mut self, path: &[(u32, usize)], d: i32) {
        for &(ni, ei) in path {
            if let Some(n) = self.nodes.get_mut(ni as usize)
                && let Some(e) = n.edges.get_mut(ei)
            {
                e.vl_visits = e.vl_visits.saturating_add_signed(d);
            }
        }
    }
    fn ensure_child(&mut self, p: u32, ei: usize, seat: u8) -> Option<u32> {
        if let Some(cid) = self.nodes.get(p as usize)?.edges.get(ei)?.child {
            return (self.nodes[cid as usize].seat == seat).then_some(cid);
        }
        let cid = self.nodes.len() as u32;
        self.nodes.push(node_for(seat));
        self.nodes[p as usize].edges[ei].child = Some(cid);
        Some(cid)
    }
}

fn node_for(seat: u8) -> VlNode {
    VlNode {
        seat,
        ..Default::default()
    }
}
fn mean_or(e: &VlEdge, s: usize, def: i64) -> i64 {
    e.value_sum[s]
        .checked_div(i64::from(e.visits))
        .unwrap_or(def)
}
fn add_vals(dst: &mut [i64; SEATS], vals: &[i64]) {
    for (s, &v) in dst.iter_mut().zip(vals) {
        *s = s.saturating_add(v);
    }
}
fn root_v_mix(r: &VlNode, s: usize) -> i64 {
    let mut n_tot = 0i128;
    let mut q_sum = 0i128;
    for e in &r.edges {
        if e.visits > 0 {
            n_tot += i128::from(e.visits);
            q_sum += i128::from(e.value_sum[s]);
        }
    }
    let v_root = if r.visits > 0 {
        i128::from(r.value_sum[s]) / i128::from(r.visits)
    } else {
        ONE / 2
    };
    if n_tot > 0 {
        ((v_root + q_sum) / (1 + n_tot)) as i64
    } else {
        v_root as i64
    }
}

fn root_q_minmax(r: &VlNode, s: usize, v_mix: i64) -> (i64, i64) {
    let (mut lo, mut hi) = (i64::MAX, i64::MIN);
    for e in &r.edges {
        let q = mean_or(e, s, v_mix);
        lo = lo.min(q);
        hi = hi.max(q);
    }
    if lo > hi {
        (0, 1)
    } else {
        (lo, (hi - lo).max(1))
    }
}

/// Monotone integer `log2(x) * 65536` for `x >= 1` (piecewise-linear mantissa).
fn log2_q16(x: u32) -> i64 {
    let x = x.max(1);
    let msb = 31 - x.leading_zeros();
    let frac = ((u64::from(x) << (31 - msb)) >> 15) & 0xffff;
    i64::from(msb) * ONE_Q16 + frac as i64
}

fn puct(e: &VlEdge, s: usize, (ps, m): (i128, usize), (cp, vp): (u32, i64)) -> i128 {
    let ne_u32 = e.visits.saturating_add(e.vl_visits);
    let num = i128::from(e.value_sum[s]) - i128::from(e.vl_visits) * i128::from(vp);
    let q = if ne_u32 == 0 {
        0
    } else if let Ok(n64) = i64::try_from(num) {
        i128::from(n64 / i64::from(ne_u32))
    } else {
        num / i128::from(ne_u32)
    };
    let p: u64 = if ps > 0 {
        if let Ok(ps64) = u64::try_from(ps) {
            (u64::from(e.prior_q16) * (ONE_Q16 as u64)) / ps64
        } else {
            (i128::from(e.prior_q16) * ONE / ps) as u64
        }
    } else {
        (ONE_Q16 as u64) / m.max(1) as u64
    };
    let rt = isqrt(u64::from(e.avail.max(1)) << 16);
    // Non-negative `cp * p * rt / ((1 + ne) * 2^24) == ((cp * p * rt) >> 24) / (1 + ne)`.
    let shifted = (u128::from(cp) * u128::from(p) * u128::from(rt)) >> 24;
    let denom = u64::from(ne_u32) + 1;
    let u = if let Ok(s64) = u64::try_from(shifted) {
        i128::from(s64 / denom)
    } else {
        (shifted / u128::from(denom)) as i128
    };
    q + u
}

#[cfg(test)]
mod tests {
    use super::*;

    fn puct_ref(e: &VlEdge, s: usize, (ps, m): (i128, usize), (cp, vp): (u32, i64)) -> i128 {
        let ne = i128::from(e.visits.saturating_add(e.vl_visits));
        let num = i128::from(e.value_sum[s]) - i128::from(e.vl_visits) * i128::from(vp);
        let q = if ne > 0 { num / ne } else { 0 };
        let p = if ps > 0 {
            i128::from(e.prior_q16) * ONE / ps
        } else {
            ONE / m.max(1) as i128
        };
        let rt = i128::from(isqrt(u64::from(e.avail.max(1)) << 16));
        q + i128::from(cp) * p * rt / ((1 + ne) * ONE * 256)
    }

    #[test]
    fn puct_u64_fast_path_matches_i128_reference() {
        let cases = [
            (0u32, 0u32, 0u32, 0u16, 0i64, 0i128, 3usize, 81_920u32),
            (1, 0, 1, 32_768, 40_000, 65_536, 2, 81_920),
            (12, 3, 64, 10_000, 500_000, 65_536, 8, 81_920),
            (0, 4, 16, 65_535, 0, 65_535, 1, 131_072),
            (1_000, 7, 100_000, 1, -25_000_000, 1_000_000, 40, u32::MAX),
            (
                u32::MAX / 2,
                8,
                u32::MAX,
                65_535,
                i64::MAX / 2,
                65_535,
                1,
                u32::MAX,
            ),
        ];
        for (visits, vl_visits, avail, prior_q16, val, ps, m, cp) in cases {
            let e = VlEdge {
                code: 1,
                prior_q16,
                child: None,
                visits,
                vl_visits,
                avail,
                value_sum: [val, 0, 0, 0],
            };
            assert_eq!(
                puct(&e, 0, (ps, m), (cp, ONE_Q16)),
                puct_ref(&e, 0, (ps, m), (cp, ONE_Q16))
            );
        }
    }
}
