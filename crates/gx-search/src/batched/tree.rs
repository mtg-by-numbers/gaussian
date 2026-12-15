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
fn puct(e: &VlEdge, s: usize, (ps, m): (i128, usize), (cp, vp): (u32, i64)) -> i128 {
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
