//! `[seat.search]`: one search seat's settings, read into
//! [`gx_search::sim::Config`] (see "Search settings" in `runs/README.md`).
//!
//! A key whose feature is built takes any value in its range. A key whose
//! feature is not built yet is reserved: it is read, and any value but its
//! default is refused, so a run file never asks for something it does not
//! get. A feature that lands flips its key to built here and in the table.

use gx_search::sim::leaf::Weights;
use gx_search::sim::{Config, Leaf, MAX_CANDIDATES, Settle};
use gx_search::tree::node::ONE;
use serde::Deserialize;

/// Which searcher a search seat runs.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Strategy {
    /// `gx_search::tree`: PUCT with max-n opponent nodes.
    #[default]
    Tree,
    /// `gx_search::sim::flat`: candidates scored by their mean, no tree.
    Flat,
}

/// `walk`, as written: the policy the tree's simulations walk with.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Walk {
    /// `gx_policy::Heuristic`: the walk before SRCH-FLIP2 (`walk = "heuristic"`).
    Heuristic,
    /// `hbot` with the run's card facts attached: the measured default (D26).
    #[default]
    Hbot,
}

/// `leaf_settle`, as written: where a leaf's stack has to be before the leaf
/// is scored.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SettleMode {
    /// Score the leaf where the walk stopped (today).
    #[default]
    None,
    /// Answer until a decision is posed with an empty stack.
    Stack,
    /// Answer until the turn number changes.
    Turn,
}

impl SettleMode {
    fn into_settle(self) -> Settle {
        match self {
            SettleMode::None => Settle::None,
            SettleMode::Stack => Settle::Stack,
            SettleMode::Turn => Settle::Turn,
        }
    }
}

/// `[seat.search]`, as written.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RawSearch {
    strategy: Option<Strategy>,
    walk: Option<Walk>,
    sims: Option<u32>,
    worlds: Option<u32>,
    max_steps: Option<u32>,
    limit: Option<u8>,
    cpuct: Option<f64>,
    stop_early: Option<bool>,
    diverge_siblings: Option<bool>,
    leaf_settle: Option<SettleMode>,
    prior_top_k: Option<u8>,
    widen_visits: Option<u32>,
    tt: Option<bool>,
    edge_state: Option<bool>,
    opponent_nodes: Option<bool>,
    opponent_limit: Option<u8>,
    skip_pass: Option<bool>,
    leaf_weights: Option<Vec<i64>>,
    // Reserved: read, refused unless at the default.
    fpu: Option<f64>,
    payment_plans: Option<u32>,
    rollout_random: Option<bool>,
    dedupe_rollouts: Option<bool>,
    node_cache: Option<u32>,
    tt_entries: Option<u32>,
    name_keys: Option<bool>,
    noise: Option<bool>,
    temp: Option<f64>,
    discount: Option<f64>,
    max_n: Option<bool>,
}

/// A checked `[seat.search]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Search {
    pub strategy: Strategy,
    /// The tree's walk policy; the flat strategy always walks `heuristic`.
    pub walk: Walk,
    pub config: Config,
}

impl Default for Search {
    fn default() -> Self {
        Search {
            strategy: Strategy::Tree,
            walk: Walk::default(),
            config: Config::DEFAULT,
        }
    }
}

/// A refused key: the key (to find its line) and the message.
pub type Refusal = (&'static str, String);

/// A reserved key at a value other than its default.
fn reserved<T: PartialEq + std::fmt::Display>(
    key: &'static str,
    got: Option<T>,
    default: T,
) -> Result<(), Refusal> {
    match got {
        Some(v) if v != default => Err((
            key,
            format!(
                "`{key}` = {v} is not built yet; only {default} is accepted (runs/README.md, \"Search settings\")"
            ),
        )),
        _ => Ok(()),
    }
}

impl RawSearch {
    /// The checked settings, or the first refused key.
    pub fn check(&self) -> Result<Search, Refusal> {
        let d = Config::DEFAULT;
        let sims = self.sims.unwrap_or(d.sims);
        if sims == 0 {
            return Err(("sims", "`sims` is at least 1".into()));
        }
        let walk_cap = self.max_steps.unwrap_or(d.walk_cap);
        if walk_cap == 0 {
            return Err(("max_steps", "`max_steps` is at least 1".into()));
        }
        let candidates = self.limit.unwrap_or(d.candidates);
        if !(1..=MAX_CANDIDATES as u8).contains(&candidates) {
            let m = format!("`limit` is 1..={MAX_CANDIDATES}");
            return Err(("limit", m));
        }
        let prior_top_k = self.prior_top_k.unwrap_or(d.prior_top_k);
        if prior_top_k > MAX_CANDIDATES as u8 {
            let m = format!("`prior_top_k` is 0..={MAX_CANDIDATES}");
            return Err(("prior_top_k", m));
        }
        let widen_visits = self.widen_visits.unwrap_or(d.widen_visits);
        if !(1..=1024).contains(&widen_visits) {
            return Err(("widen_visits", "`widen_visits` is 1..=1024".into()));
        }
        let cpuct = match self.cpuct {
            None => d.cpuct,
            Some(c) if c.is_finite() && c > 0.0 && c <= 1000.0 => {
                (c * ONE as f64).round().max(1.0) as u32
            }
            Some(_) => return Err(("cpuct", "`cpuct` is above 0 and at most 1000".into())),
        };
        let payment_plans = match self.payment_plans.unwrap_or(u32::from(d.payment_plans)) {
            0 | 1 => 1,
            n @ (2 | 3) => n as u8,
            _ => return Err(("payment_plans", "`payment_plans` is 1..=3".into())),
        };
        reserved("fpu", self.fpu, 0.0)?;
        reserved("rollout_random", self.rollout_random, false)?;
        reserved("dedupe_rollouts", self.dedupe_rollouts, false)?;
        reserved("node_cache", self.node_cache, 0)?;
        reserved("tt_entries", self.tt_entries, 4096)?;
        reserved("name_keys", self.name_keys, false)?;
        reserved("noise", self.noise, false)?;
        reserved("temp", self.temp, 0.0)?;
        reserved("discount", self.discount.filter(|&g| g != 1.0), 0.0)?;
        reserved("max_n", self.max_n, true)?;
        let opponent_limit = self.opponent_limit.unwrap_or(d.opponent_limit);
        if !(1..=MAX_CANDIDATES as u8).contains(&opponent_limit) {
            let m = format!("`opponent_limit` is 1..={MAX_CANDIDATES}");
            return Err(("opponent_limit", m));
        }
        let leaf = match self.leaf_weights.as_deref() {
            None => d.leaf,
            Some(row @ (&[_, _, _, _, _] | &[_, _, _, _, _, _])) => {
                let w = |i: usize| {
                    let v = row.get(i).copied().unwrap_or(0);
                    i16::try_from(v).ok().filter(|v| (-99..=99).contains(v))
                };
                match (w(0), w(1), w(2), w(3), w(4), w(5)) {
                    (
                        Some(life),
                        Some(hand),
                        Some(permanents),
                        Some(stats),
                        Some(commander),
                        Some(stack),
                    ) => Leaf::Weighted(Weights {
                        life,
                        hand,
                        permanents,
                        stats,
                        commander,
                        stack,
                    }),
                    _ => {
                        return Err((
                            "leaf_weights",
                            "each `leaf_weights` entry is -99..=99".into(),
                        ));
                    }
                }
            }
            Some(_) => {
                let m = "`leaf_weights` is five or six integers: life, hand, permanents, stats, commander, stack";
                return Err(("leaf_weights", m.into()));
            }
        };
        Ok(Search {
            strategy: self.strategy.unwrap_or_default(),
            walk: self.walk.unwrap_or_default(),
            config: Config {
                sims,
                worlds: self.worlds.unwrap_or(d.worlds),
                walk_cap,
                candidates,
                cpuct,
                stop_early: self.stop_early.unwrap_or(d.stop_early),
                diverge_siblings: self.diverge_siblings.unwrap_or(d.diverge_siblings),
                leaf_settle: self
                    .leaf_settle
                    .map_or(d.leaf_settle, SettleMode::into_settle),
                prior_top_k,
                widen_visits,
                payment_plans,
                tt: self.tt.unwrap_or(d.tt),
                edge_state: self.edge_state.unwrap_or(d.edge_state),
                opponent_nodes: self.opponent_nodes.unwrap_or(d.opponent_nodes),
                opponent_limit,
                skip_pass: self.skip_pass.unwrap_or(d.skip_pass),
                leaf,
                world_seeds: d.world_seeds,
            },
        })
    }
}

/// A short label of the settings that differ from the defaults, e.g.
/// `search[sims=16,limit=4]`: what a row's `seats` names, so `--resume`
/// never mixes rows of different settings.
pub fn label(policy: &str, s: &Search) -> String {
    let d = Search::default();
    let mut parts: Vec<String> = Vec::new();
    if s.strategy != d.strategy {
        parts.push("strategy=flat".into());
    }
    if s.walk != d.walk {
        parts.push(format!(
            "walk={}",
            if s.walk == Walk::Hbot {
                "hbot"
            } else {
                "heuristic"
            }
        ));
    }
    let (c, dc) = (s.config, d.config);
    for (k, v, dv) in [
        ("sims", c.sims, dc.sims),
        ("worlds", c.worlds, dc.worlds),
        ("max_steps", c.walk_cap, dc.walk_cap),
        ("limit", u32::from(c.candidates), u32::from(dc.candidates)),
        ("cpuct_q16", c.cpuct, dc.cpuct),
        (
            "prior_top_k",
            u32::from(c.prior_top_k),
            u32::from(dc.prior_top_k),
        ),
        ("widen_visits", c.widen_visits, dc.widen_visits),
        (
            "payment_plans",
            u32::from(c.payment_plans),
            u32::from(dc.payment_plans),
        ),
        (
            "opponent_limit",
            u32::from(c.opponent_limit),
            u32::from(dc.opponent_limit),
        ),
    ] {
        if v != dv {
            parts.push(format!("{k}={v}"));
        }
    }
    if !c.stop_early {
        parts.push("stop_early=false".into());
    }
    if !c.diverge_siblings {
        parts.push("diverge_siblings=false".into());
    }
    if c.tt != dc.tt {
        parts.push(format!("tt={}", c.tt));
    }
    if c.edge_state != dc.edge_state {
        parts.push(format!("edge_state={}", c.edge_state));
    }
    if c.skip_pass {
        parts.push("skip_pass=true".into());
    }
    if !c.opponent_nodes {
        parts.push("opponent_nodes=false".into());
    }
    if c.leaf_settle != dc.leaf_settle {
        let mode = match c.leaf_settle {
            Settle::None => "none",
            Settle::Stack => "stack",
            Settle::Turn => "turn",
        };
        parts.push(format!("leaf_settle={mode}"));
    }
    if c.leaf.weights() != dc.leaf.weights() {
        let w = c.leaf.weights();
        let mut label = format!(
            "leaf_weights={}.{}.{}.{}.{}",
            w.life, w.hand, w.permanents, w.stats, w.commander
        );
        if w.stack != 0 {
            label.push_str(&format!(".{}", w.stack));
        }
        parts.push(label);
    }
    if parts.is_empty() {
        policy.to_owned()
    } else {
        format!("{policy}[{}]", parts.join(";"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(table: &str) -> Result<Search, Refusal> {
        toml::from_str::<RawSearch>(table).expect("parses").check()
    }

    /// D26 (SRCH-FLIP-runfile-seat-walk, #2426): a seat that leaves `walk` out
    /// walks with hbot like the pair arm; "heuristic" opts out and is labelled.
    #[test]
    fn search_seat_walks_with_hbot_by_default() {
        let d = read("").unwrap();
        assert_eq!(d.walk, Walk::Hbot);
        assert_eq!(label("search", &d), "search");
        assert_eq!(read("walk = \"hbot\"").unwrap(), d);
        let h = read("walk = \"heuristic\"").unwrap();
        assert_eq!(h.walk, Walk::Heuristic);
        assert_eq!(label("search", &h), "search[walk=heuristic]");
        assert!(toml::from_str::<RawSearch>("walk = \"random\"").is_err());
    }

    /// C03: runs/README.md lists every key of the one key table.
    #[test]
    fn readme_lists_every_search_key() {
        let readme = include_str!("../../../../runs/README.md");
        for k in gx_search::seat::keys::KEYS {
            let row = format!("| `{}` |", k.name);
            assert!(readme.contains(&row), "README lacks `{}`", k.name);
        }
    }

    /// C03: the one key table (`gx_search::seat::keys`) reads every table this
    /// parser reads to the same settings and label, and refuses what it refuses.
    #[test]
    fn the_key_table_reads_as_this_parser() {
        use gx_search::seat::keys::{self, Section, Settings, Value};
        let table = |t: &str| -> Result<Settings, String> {
            let mut s = Settings::DEFAULT;
            for (k, v) in toml::from_str::<toml::Table>(t).unwrap() {
                let v = match v {
                    toml::Value::Boolean(b) => Value::Bool(b),
                    toml::Value::Integer(n) => Value::Int(n),
                    toml::Value::Float(x) => Value::Decimal(x),
                    toml::Value::String(w) => Value::Word(w),
                    toml::Value::Array(a) => {
                        Value::Row(a.iter().filter_map(|v| v.as_integer()).collect())
                    }
                    _ => unreachable!(),
                };
                keys::set(&mut s, Section::Search, &k, &v)?;
            }
            Ok(s)
        };
        for t in [
            "",
            "strategy = \"flat\"",
            "walk = \"heuristic\"",
            "sims = 16",
            "sims = 0",
            "sims = -1",
            "worlds = 4",
            "max_steps = 0",
            "limit = 6",
            "limit = 7",
            "limit = 300",
            "cpuct = 2.5",
            "cpuct = 2",
            "cpuct = 1001",
            "stop_early = false",
            "stop_early = 1",
            "diverge_siblings = false",
            "leaf_settle = \"none\"",
            "leaf_settle = \"turn\"",
            "leaf_settle = \"later\"",
            "prior_top_k = 7",
            "widen_visits = 1024",
            "widen_visits = 0",
            "tt = true",
            "edge_state = false",
            "opponent_nodes = false",
            "opponent_limit = 0",
            "skip_pass = true",
            "leaf_weights = [1, 0, 3, 1, -2]",
            "leaf_weights = [1, 2, 3, 1, -2, 0]",
            "leaf_weights = [1, 2, 3, 1, -2, 2]",
            "leaf_weights = [1, 2, 3, 1]",
            "leaf_weights = [1, 2, 100, 1, -2]",
            "fpu = 0",
            "fpu = 0.1",
            "payment_plans = 0",
            "payment_plans = 3",
            "payment_plans = 4",
            "rollout_random = true",
            "node_cache = 8",
            "tt_entries = 4096",
            "temp = 1.0",
            "discount = 1",
            "discount = 0.5",
            "max_n = true",
            "max_n = false",
            "simz = 8",
            "walk = \"heuristic\"\nleaf_settle = \"turn\"\nleaf_weights = [2, 2, 2, 2, -2, 1]\nskip_pass = true\nopponent_nodes = false\nstop_early = false\ndiverge_siblings = false\ntt = true\nedge_state = false\nsims = 7\nworlds = 3\nmax_steps = 9\nlimit = 3\ncpuct = 0.5\nprior_top_k = 3\nwiden_visits = 2\npayment_plans = 2\nopponent_limit = 3",
        ] {
            let old = toml::from_str::<RawSearch>(t)
                .map_err(|e| e.to_string())
                .and_then(|r| r.check().map_err(|e| e.1));
            match (old, table(t)) {
                (Ok(o), Ok(n)) => {
                    assert_eq!(o.config, n.config, "{t}");
                    assert_eq!(
                        format!("{:?}{:?}", o.strategy, o.walk),
                        format!("{:?}{:?}", n.strategy, n.walk),
                        "{t}"
                    );
                    assert_eq!(label("search", &o), keys::label("search", &n), "{t}");
                }
                (Err(_), Err(_)) => {}
                (o, n) => panic!("{t}: {o:?} against {n:?}"),
            }
        }
    }
}
