//! Per-seat value targets (including truncated `TD(lambda, K)`) and
//! completed-Q policy targets shared by `mlp/1`, `mlp/2` and `attn/1` (`#4176`).

use core::borrow::Borrow;

use crate::corpus::Record;

/// Default eligibility decay `lambda` for [`Value::Td`].
pub const TD_LAMBDA: f32 = 0.7;
/// Default lookahead horizon `K` (game decisions) for [`Value::Td`].
pub const TD_HORIZON: u32 = 8;

/// What the value head is trained toward.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    /// The game's final shares.
    Outcome,
    /// The search's root value per seat.
    Root,
    /// `w` of the final shares and `1 - w` of the root value; one alone
    /// where the other has nothing to normalise.
    Mix(f32),
    /// Truncated `TD(lambda, horizon)` over future decisions' root values
    /// within the same game, anchored to the game's terminal outcome shares
    /// beyond the end of the game.
    Td {
        /// Eligibility decay `lambda` in `0..=1` (default `0.7`).
        lambda: f32,
        /// Lookahead horizon `K >= 1` in game decisions (default `8`).
        horizon: u32,
    },
}

impl Value {
    /// [`Value::Td`] with defaults (`lambda = 0.7`, `horizon = 8`).
    pub const fn td() -> Value {
        Value::Td {
            lambda: TD_LAMBDA,
            horizon: TD_HORIZON,
        }
    }

    /// `outcome`, `root`, `mix:W` (`W` in `0..=1`), or `td[:LAMBDA[:K]]`
    /// (`LAMBDA` in `0..=1`, `K >= 1`).
    pub fn parse(s: &str) -> Option<Value> {
        match s {
            "outcome" => Some(Value::Outcome),
            "root" => Some(Value::Root),
            "td" => Some(Value::td()),
            _ => {
                if let Some(rest) = s.strip_prefix("mix:") {
                    let w: f32 = rest.parse().ok()?;
                    return (w.is_finite() && (0.0..=1.0).contains(&w)).then_some(Value::Mix(w));
                }
                let mut it = s.strip_prefix("td:")?.split(':');
                let lambda: f32 = it.next()?.parse().ok()?;
                if !lambda.is_finite() || !(0.0..=1.0).contains(&lambda) {
                    return None;
                }
                let horizon = match (it.next(), it.next()) {
                    (None, _) => TD_HORIZON,
                    (Some(k), None) => k.parse::<u32>().ok().filter(|&h| h >= 1)?,
                    _ => return None,
                };
                Some(Value::Td { lambda, horizon })
            }
        }
    }

    /// Converts an `attn` root-value blend weight (`0` = outcome, `1` = root) into [`Value`].
    pub fn from_root_mix(val_mix: f32) -> Value {
        let r = val_mix.clamp(0.0, 1.0);
        if r <= 0.0 {
            Value::Outcome
        } else if r >= 1.0 {
            Value::Root
        } else {
            Value::Mix(1.0 - r)
        }
    }
}

impl core::fmt::Display for Value {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match *self {
            Value::Outcome => write!(f, "outcome"),
            Value::Root => write!(f, "root"),
            Value::Mix(w) => write!(f, "mix:{w}"),
            Value::Td { lambda, horizon } => write!(f, "td:{lambda}:{horizon}"),
        }
    }
}

/// Default visit offset `c_visit` for [`Policy::CompletedQ`].
pub const COMPLETED_Q_VISIT: f32 = 50.0;
/// Default linear Q scale `c_scale` for [`Policy::CompletedQ`].
pub const COMPLETED_Q_SCALE: f32 = 0.1;

/// What the policy head is trained toward.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Policy {
    /// Each option's share of the root visits.
    #[default]
    Visits,
    /// Completed-Q policy improvement target:
    /// `softmax(ln(prior[a]) + sigma(completed_q[a]))`, completing unvisited
    /// candidates with `v_mix` and `sigma(q) = (c_visit + max_visits) * c_scale * q`.
    CompletedQ {
        /// Visit count offset (`c_visit >= 0`, default `50.0`).
        c_visit: f32,
        /// Linear Q-value scale (`c_scale >= 0`, default `0.1`).
        c_scale: f32,
    },
    /// No policy target (value-target-only training).
    None,
}

impl Policy {
    /// [`Policy::CompletedQ`] with defaults (`c_visit = 50.0`, `c_scale = 0.1`).
    pub const fn completed_q() -> Policy {
        Policy::CompletedQ {
            c_visit: COMPLETED_Q_VISIT,
            c_scale: COMPLETED_Q_SCALE,
        }
    }

    /// `visits`, `completed-q`, `completed-q:SCALE`, `completed-q:VISIT:SCALE`, or `none`.
    pub fn parse(s: &str) -> Option<Policy> {
        let ok = |t: &str| t.parse::<f32>().ok().filter(|v| v.is_finite() && *v >= 0.0);
        match s {
            "visits" => Some(Policy::Visits),
            "none" => Some(Policy::None),
            "completed-q" => Some(Policy::completed_q()),
            _ => {
                let mut it = s.strip_prefix("completed-q:")?.split(':');
                let a = ok(it.next()?)?;
                let (c_visit, c_scale) = match (it.next(), it.next()) {
                    (None, _) => (COMPLETED_Q_VISIT, a),
                    (Some(b), None) => (a, ok(b)?),
                    _ => return None,
                };
                Some(Policy::CompletedQ { c_visit, c_scale })
            }
        }
    }
}

impl core::fmt::Display for Policy {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match *self {
            Policy::Visits => write!(f, "visits"),
            Policy::None => write!(f, "none"),
            Policy::CompletedQ { c_visit, c_scale }
                if c_visit == COMPLETED_Q_VISIT && c_scale == COMPLETED_Q_SCALE =>
            {
                write!(f, "completed-q")
            }
            Policy::CompletedQ { c_visit, c_scale } => write!(f, "completed-q:{c_visit}:{c_scale}"),
        }
    }
}

/// `v` over its sum, rounded once to `f32`; none when the sum is not positive.
pub(crate) fn norm(v: &[f64]) -> Option<Vec<f32>> {
    let sum: f64 = v.iter().sum();
    (sum > 0.0).then(|| v.iter().map(|x| (x / sum) as f32).collect())
}

/// Pure per-seat game outcome shares over `m` seat rows, rotated via `abs_at`.
/// Returns `Some(vec![0.0; m])` for a capped game recorded with an explicit
/// no-winner outcome (`End::Capped` with all-zero shares), and `None` when
/// no seat row has a positive share otherwise (a stalled game).
pub fn outcome_target(r: &Record, m: usize, abs_at: impl Fn(usize) -> usize) -> Option<Vec<f32>> {
    if r.is_no_winner() {
        return (m > 0).then(|| vec![0.0; m]);
    }
    let raw: Vec<f64> = (0..m)
        .map(|row| r.shares.get(abs_at(row)).map_or(0.0, |&v| v as f64))
        .collect();
    norm(&raw)
}

/// Per-seat value target over `m` seat rows under `value`, rotated via `abs_at`.
///
/// For [`Value::Td`], multi-decision trajectories use [`td_game_targets`] and
/// [`project_seats`]; on a single isolated record (`T = 1`), `TD(lambda, K)`
/// reduces to the terminal outcome shares (falling back to root value when
/// terminal shares are absent).
pub fn value_target(
    r: &Record,
    m: usize,
    value: Value,
    abs_at: impl Fn(usize) -> usize,
) -> Option<Vec<f32>> {
    let outcome = || outcome_target(r, m, &abs_at);
    let root = || {
        let raw: Vec<f64> = (0..m)
            .map(|row| r.root.get(abs_at(row)).map_or(0.0, |&v| v.max(0) as f64))
            .collect();
        norm(&raw)
    };
    match value {
        Value::Outcome => outcome(),
        Value::Root => root(),
        Value::Mix(w) => match (outcome(), root()) {
            (Some(o), Some(q)) => {
                let w = f64::from(w.clamp(0.0, 1.0));
                let mix: Vec<f64> = o
                    .iter()
                    .zip(&q)
                    .map(|(a, b)| f64::from(*a) * w + f64::from(*b) * (1.0 - w))
                    .collect();
                if r.is_no_winner() {
                    Some(mix.into_iter().map(|v| v as f32).collect())
                } else {
                    norm(&mix)
                }
            }
            (o, q) => o.or(q),
        },
        Value::Td { .. } => {
            if r.is_no_winner() {
                root()
            } else {
                outcome().or_else(root)
            }
        }
    }
}

/// Normalised non-negative `root` distribution over absolute seats `0..seats`.
fn abs_root(r: &Record, seats: usize, one: u64, root_leaf_weight: f32) -> Option<Vec<f64>> {
    let unleafed;
    let src = if root_leaf_weight > 0.0 {
        unleafed = unleaf(r, one, root_leaf_weight);
        &unleafed.root
    } else {
        &r.root
    };
    let raw: Vec<f64> = (0..seats)
        .map(|s| src.get(s).map_or(0.0, |&v| v.max(0) as f64))
        .collect();
    let sum: f64 = raw.iter().sum();
    (sum > 0.0).then(|| raw.into_iter().map(|x| x / sum).collect())
}

/// Normalised terminal outcome distribution over absolute seats `0..seats`.
fn abs_outcome(r: &Record, seats: usize) -> Option<Vec<f64>> {
    if r.is_no_winner() {
        return None;
    }
    let raw: Vec<f64> = (0..seats)
        .map(|s| r.shares.get(s).map_or(0.0, |&v| v as f64))
        .collect();
    let sum: f64 = raw.iter().sum();
    (sum > 0.0).then(|| raw.into_iter().map(|x| x / sum).collect())
}

fn add_weighted(acc: &mut [f64], w_sum: &mut f64, w: f64, src: Option<&[f64]>) {
    if w <= 0.0 {
        return;
    }
    let Some(v) = src else {
        return;
    };
    for (a, &x) in acc.iter_mut().zip(v) {
        *a += w * x;
    }
    *w_sum += w;
}

/// Truncated `TD(lambda, horizon)` targets in absolute seat order for a single
/// game (`G_t = (1-lam) * sum_{n=1..=K} lam^{n-1} r_{t+n} + lam^K r_{t+K+1}`,
/// with `r_u` the normalised non-negative root distribution for `u < T` and
/// terminal shares `z` — or last valid root distribution — for `u >= T`).
/// Missing/zero intermediate `root` steps are skipped and renormalised.
pub fn td_game_targets<R: Borrow<Record>>(
    game: &[R],
    seats: usize,
    one: u64,
    root_leaf_weight: f32,
    (lambda, horizon): (f32, u32),
) -> Vec<Option<Vec<f64>>> {
    let t_len = game.len();
    if t_len == 0 || seats == 0 {
        return vec![None; t_len];
    }
    let lam = if lambda.is_finite() {
        f64::from(lambda).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let k = horizon.max(1) as usize;
    let rv: Vec<Option<Vec<f64>>> = game
        .iter()
        .map(|r| abs_root(r.borrow(), seats, one, root_leaf_weight))
        .collect();
    let oc = abs_outcome(game[0].borrow(), seats);
    let tail = oc
        .as_deref()
        .or_else(|| rv.iter().rev().find_map(|x| x.as_deref()));

    (0..t_len)
        .map(|t| {
            let m_in = t_len - 1 - t;
            let mut acc = vec![0.0f64; seats];
            let (mut w_sum, mut pow) = (0.0f64, 1.0f64);
            for n in 1..=m_in.min(k) {
                let w = (1.0 - lam) * pow;
                pow *= lam;
                add_weighted(&mut acc, &mut w_sum, w, rv[t + n].as_deref());
            }
            let tail_src = if m_in > k {
                rv[t + k + 1].as_deref()
            } else {
                tail
            };
            add_weighted(&mut acc, &mut w_sum, pow, tail_src);
            let sum: f64 = acc.iter().sum();
            if w_sum > 0.0 && sum > 0.0 {
                acc.iter_mut().for_each(|x| *x /= sum);
                Some(acc)
            } else {
                oc.clone().or_else(|| rv[t].clone())
            }
        })
        .collect()
}

/// Projects an absolute-seat probability vector `abs` onto `m` viewer-relative
/// seat rows via `abs_at`, renormalising over the present rows.
pub fn project_seats(abs: &[f64], m: usize, abs_at: impl Fn(usize) -> usize) -> Option<Vec<f32>> {
    let raw: Vec<f64> = (0..m)
        .map(|row| abs.get(abs_at(row)).copied().unwrap_or(0.0).max(0.0))
        .collect();
    norm(&raw)
}

/// `r` with its root value taken back through a net leaf's softmax.
///
/// A leaf that reads one net value at weight `w` writes shares in proportion
/// to `2^(w p / 16)` (`gx_search::sim::leaf::TEMP`), not the net's own shares
/// `p`: at weight 64 a two-seat net's 0.60 reads 0.635 and its 1.00 reads 0.94. A net
/// trained toward such values learns the stretched scale, and the next
/// generation stretches it again. Over the seats with a share, `p` is
/// `1 / n + 16 / w (log2 s - mean log2 s)`, cut to `0..=1`. It is exact for
/// one leaf and near it for a mean of leaves.
pub fn unleaf(r: &Record, one: u64, w: f32) -> Record {
    const TEMP: f64 = 16.0;
    let mut out = r.clone();
    let live: Vec<usize> = (0..r.root.len()).filter(|&i| r.root[i] > 0).collect();
    if live.len() < 2 || w <= 0.0 {
        return out;
    }
    let n = live.len() as f64;
    let log = |i: usize| (r.root[i] as f64).log2();
    let mean = live.iter().map(|&i| log(i)).sum::<f64>() / n;
    for &i in &live {
        let p = 1.0 / n + TEMP / f64::from(w) * (log(i) - mean);
        out.root[i] = (p.clamp(0.0, 1.0) * one as f64).round() as i64;
    }
    out
}

/// Policy target over `r`'s options under `policy` (`one`: pot units).
/// Returns `None` for `Policy::None` or when `r` has no visits.
pub fn policy_target(r: &Record, one: u64, policy: Policy) -> Option<Vec<f32>> {
    match policy {
        Policy::None => None,
        Policy::Visits => norm(&r.visits.iter().map(|&v| f64::from(v)).collect::<Vec<_>>()),
        Policy::CompletedQ { c_visit, c_scale } => completed_q(r, one, c_visit, c_scale),
    }
}

/// Normalised search prior over `r`'s root candidate support (0 outside support).
fn option_priors(r: &Record) -> Option<Vec<f64>> {
    let n = r.visits.len();
    let p_sum: u64 = if r.opt_prior.len() == n {
        r.opt_prior.iter().map(|&p| u64::from(p)).sum()
    } else {
        0
    };
    let floor = (p_sum as f64 * 1e-6).max(1e-6);
    let mut pi: Vec<f64> = (0..n)
        .map(|i| {
            let pr = r.opt_prior.get(i).copied().unwrap_or(0);
            if p_sum > 0 && pr > 0 {
                f64::from(pr)
            } else if r.visits[i] > 0 {
                if p_sum > 0 { floor } else { 1.0 }
            } else {
                0.0
            }
        })
        .collect();
    let tot: f64 = pi.iter().sum();
    (tot > 0.0).then(|| {
        pi.iter_mut().for_each(|p| *p /= tot);
        pi
    })
}

/// Completed-Q policy improvement target over `r`'s root candidates.
fn completed_q(r: &Record, one: u64, c_visit: f32, c_scale: f32) -> Option<Vec<f32>> {
    let total_visits: u64 = r.visits.iter().map(|&v| u64::from(v)).sum();
    if r.visits.is_empty() || total_visits == 0 {
        return None;
    }
    let pi = option_priors(r)?;
    let max_v = r.visits.iter().copied().max().unwrap_or(0);
    let one_f = one.max(1) as f64;
    let q_of = |i| {
        r.opt_q
            .get(i)
            .map_or(0.0, |&v| (v as f64 / one_f).clamp(-1.0, 1.0))
    };
    let (mut p_vis, mut q_pi, mut q_vis) = (0.0, 0.0, 0.0);
    for (i, &vis) in r.visits.iter().enumerate().filter(|&(_, &v)| v > 0) {
        let qi = q_of(i);
        p_vis += pi[i];
        q_pi += pi[i] * qi;
        q_vis += f64::from(vis) * qi;
    }
    let n_tot = total_visits as f64;
    let q_vis = q_vis / n_tot;
    let q_bar = if p_vis > 0.0 { q_pi / p_vis } else { q_vis };
    let has_root = r.root.iter().any(|&v| v != 0);
    let v_root = has_root
        .then(|| r.root.get(usize::from(r.seat)).copied())
        .flatten()
        .map_or(q_vis, |v| (v as f64 / one_f).clamp(-1.0, 1.0));
    let v_mix = (v_root + n_tot * q_bar) / (1.0 + n_tot);
    let mult = (f64::from(c_visit) + f64::from(max_v)) * f64::from(c_scale);

    let mut max_l = f64::NEG_INFINITY;
    let mut buf = vec![f64::NEG_INFINITY; pi.len()];
    for (i, b) in buf.iter_mut().enumerate().filter(|&(i, _)| pi[i] > 0.0) {
        let delta = if r.visits[i] > 0 {
            q_of(i) - v_mix
        } else {
            0.0
        };
        *b = pi[i].ln() + mult * delta;
        max_l = max_l.max(*b);
    }
    for (w, &p) in buf.iter_mut().zip(&pi) {
        *w = if p > 0.0 { (*w - max_l).exp() } else { 0.0 };
    }
    norm(&buf)
}

/// Candidate mask for `r`'s policy softmax: `r.cand` when `cand_mask` is
/// enabled and `r.cand` marks `r`'s `n` option rows (with at least one
/// candidate); empty otherwise (all option rows participate).
pub fn policy_mask(r: &Record, n: usize, cand_mask: bool) -> Vec<bool> {
    if cand_mask && n > 0 && r.cand.len() == n && r.cand.iter().any(|&c| c) {
        r.cand.clone()
    } else {
        Vec::new()
    }
}

/// Active option count: `mask`'s `true` count when non-empty, else `n`.
pub(crate) fn active_count(mask: &[bool], n: usize) -> usize {
    if mask.is_empty() {
        n
    } else {
        mask.iter().filter(|&&m| m).count()
    }
}

/// Index of the first largest value in `x`, restricted to `mask` when non-empty.
pub(crate) fn first_max_masked<T: PartialOrd + Copy>(x: &[T], mask: &[bool]) -> usize {
    if mask.is_empty() {
        return (0..x.len()).fold(0, |b, i| if x[i] > x[b] { i } else { b });
    }
    let mut best = None;
    for (i, (&v, &m)) in x.iter().zip(mask).enumerate() {
        if m && best.is_none_or(|b| v > x[b]) {
            best = Some(i);
        }
    }
    best.unwrap_or(0)
}
