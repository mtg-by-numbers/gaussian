//! `gx-search::seat::keys`: every key of a search seat, one row each, and the
//! settings they resolve to.
//!
//! A row names its key, the table it is written in ([`Section`]), whether it
//! is built or reserved ([`State`]), its default as `runs/README.md` writes
//! it, its setter (type and range included) and its part of a row's label.
//! A **built** key takes any value in its range. A **reserved** key is read,
//! its default is accepted, and any other value is refused with "not built
//! yet", never ignored. A driver's parser reads through [`set`] and [`label`],
//! so a key means the same in every driver (`runs/README.md`, "Search settings").
//!
//! Design: [runs/README.md](../../../../runs/README.md#search-seat-roles-and-layers).

use core::fmt;

use crate::eval::{Net, Normalise, Prior, Spec};
use crate::sim::leaf::Weights;
use crate::sim::{Config, Leaf, MAX_CANDIDATES, Settle};
use crate::tree::node::ONE;

/// Which searcher a search seat runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Strategy {
    /// [`crate::tree`]: PUCT with max-n opponent nodes.
    #[default]
    Tree,
    /// [`crate::sim::flat`]: candidates scored by their mean, no tree.
    Flat,
}

/// The policy the tree's simulations walk with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Walk {
    /// `gx_policy::Heuristic`: the walk before SRCH-FLIP2.
    Heuristic,
    /// `hbot` with the run's card facts attached: the measured default (D26).
    #[default]
    Hbot,
}

/// A search seat's resolved settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub strategy: Strategy,
    /// The tree's walk policy; the flat strategy always walks `heuristic`.
    pub walk: Walk,
    pub config: Config,
    /// The evaluator `leaf = "mix"` scores with (`[seat.eval]`).
    pub eval: Spec,
}

impl Settings {
    /// Every key at its default: the tree, the `hbot` walk, [`Config::DEFAULT`].
    pub const DEFAULT: Settings = Settings {
        strategy: Strategy::Tree,
        walk: Walk::Hbot,
        config: Config::DEFAULT,
        eval: Spec::DEFAULT,
    };
}

impl Default for Settings {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// The table a key is written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    /// Beside the seat's policy: its roles, the preset, its list knowledge.
    Seat,
    /// The search's own settings (`[seat.search]`).
    Search,
    /// The leaf evaluator (`[seat.eval]`).
    Eval,
}

impl Section {
    /// The run file's table of the section.
    pub const fn table(self) -> &'static str {
        match self {
            Section::Seat => "[[seat]]",
            Section::Search => "[seat.search]",
            Section::Eval => "[seat.eval]",
        }
    }
}

/// Whether a key's feature is built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Built,
    Reserved,
}

/// A value as written, from TOML or from `key=value` text.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Decimal(f64),
    Word(String),
    Row(Vec<i64>),
    Words(Vec<String>),
}

impl Value {
    /// A value written as text, as in `search[k=v;...]`: `true` or `false`,
    /// an integer, a decimal, a row of integers joined by dots
    /// (`1.2.3.1.-2`, as a label writes it), else a word.
    pub fn of_text(t: &str) -> Value {
        match t {
            "true" => return Value::Bool(true),
            "false" => return Value::Bool(false),
            _ => {}
        }
        if let Ok(n) = t.parse() {
            return Value::Int(n);
        }
        if let Ok(x) = t.parse() {
            return Value::Decimal(x);
        }
        match t
            .split('.')
            .map(str::parse)
            .collect::<Result<Vec<i64>, _>>()
        {
            Ok(row) if row.len() > 2 => Value::Row(row),
            _ => Value::Word(t.to_owned()),
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Bool(b) => write!(f, "{b}"),
            Value::Int(n) => write!(f, "{n}"),
            Value::Decimal(x) => write!(f, "{x}"),
            Value::Word(w) => write!(f, "{w:?}"),
            Value::Row(r) => write!(f, "{r:?}"),
            Value::Words(w) => write!(f, "{w:?}"),
        }
    }
}

type Setter = fn(&mut Settings, &'static str, &Value) -> Result<(), String>;
type Labeller = fn(&Settings) -> Option<String>;

/// One key.
pub struct Key {
    pub name: &'static str,
    pub section: Section,
    pub state: State,
    /// The run file's default, as `runs/README.md` writes it.
    pub default: &'static str,
    set: Setter,
    label: Labeller,
}

use Section::{Eval, Search, Seat};
use State::{Built, Reserved};

const D: Config = Config::DEFAULT;
const MAX: i64 = u32::MAX as i64;
const CAND: i64 = MAX_CANDIDATES as i64;

/// Every key, in label order (a row's label lists the parts in this order).
#[rustfmt::skip]
pub const KEYS: &[Key] = &[
    Key { name: "strategy", section: Search, state: Built, default: "\"tree\"", set: |s, k, v| { s.strategy = if word(k, v, &["tree", "flat"])? == "flat" { Strategy::Flat } else { Strategy::Tree }; Ok(()) }, label: |s| (s.strategy == Strategy::Flat).then(|| "strategy=flat".into()) },
    Key { name: "walk", section: Search, state: Built, default: "\"hbot\"", set: |s, k, v| { s.walk = if word(k, v, &["hbot", "heuristic"])? == "hbot" { Walk::Hbot } else { Walk::Heuristic }; Ok(()) }, label: |s| (s.walk == Walk::Heuristic).then(|| "walk=heuristic".into()) },
    Key { name: "sims", section: Search, state: Built, default: "100", set: |s, k, v| { s.config.sims = int(k, v, 1, MAX)? as u32; Ok(()) }, label: |s| num("sims", s.config.sims, D.sims) },
    Key { name: "sims_pool", section: Search, state: Built, default: "\"\"", set: set_sims_pool, label: sims_pool_label },
    Key { name: "worlds", section: Search, state: Built, default: "0", set: |s, k, v| { s.config.worlds = int(k, v, 0, MAX)? as u32; if s.config.worlds > 0 { s.config.world_seeds = true; } /* held worlds need seeds to resume */ Ok(()) }, label: |s| num("worlds", s.config.worlds, D.worlds) },
    Key { name: "max_steps", section: Search, state: Built, default: "256", set: |s, k, v| { s.config.walk_cap = int(k, v, 1, MAX)? as u32; Ok(()) }, label: |s| num("max_steps", s.config.walk_cap, D.walk_cap) },
    Key { name: "limit", section: Search, state: Built, default: "6", set: |s, k, v| { s.config.candidates = int(k, v, 1, CAND)? as u8; Ok(()) }, label: |s| num("limit", s.config.candidates.into(), D.candidates.into()) },
    Key { name: "cpuct", section: Search, state: Built, default: "1.25", set: |s, k, v| { s.config.cpuct = cpuct(k, v)?; Ok(()) }, label: |s| num("cpuct_q16", s.config.cpuct, D.cpuct) },
    Key { name: "prior_top_k", section: Search, state: Built, default: "0", set: |s, k, v| { s.config.prior_top_k = int(k, v, 0, CAND)? as u8; Ok(()) }, label: |s| num("prior_top_k", s.config.prior_top_k.into(), D.prior_top_k.into()) },
    Key { name: "prior_quiet", section: Search, state: Built, default: "0", set: |s, k, v| { s.config.prior_quiet = int(k, v, 0, 65_536)? as u32; Ok(()) }, label: |s| num("prior_quiet", s.config.prior_quiet, D.prior_quiet) },
    Key { name: "widen_visits", section: Search, state: Built, default: "8", set: |s, k, v| { s.config.widen_visits = int(k, v, 1, 1024)? as u32; Ok(()) }, label: |s| num("widen_visits", s.config.widen_visits, D.widen_visits) },
    Key { name: "payment_plans", section: Search, state: Built, default: "1", set: |s, k, v| { s.config.payment_plans = plans(k, v)?; Ok(()) }, label: |s| num("payment_plans", s.config.payment_plans.into(), D.payment_plans.into()) },
    Key { name: "opponent_limit", section: Search, state: Built, default: "6", set: |s, k, v| { s.config.opponent_limit = int(k, v, 1, CAND)? as u8; Ok(()) }, label: |s| num("opponent_limit", s.config.opponent_limit.into(), D.opponent_limit.into()) },
    Key { name: "stop_early", section: Search, state: Built, default: "true", set: |s, k, v| { s.config.stop_early = boolean(k, v)?; Ok(()) }, label: |s| flag("stop_early", s.config.stop_early, D.stop_early) },
    Key { name: "diverge_siblings", section: Search, state: Built, default: "true", set: |s, k, v| { s.config.diverge_siblings = boolean(k, v)?; Ok(()) }, label: |s| flag("diverge_siblings", s.config.diverge_siblings, D.diverge_siblings) },
    Key { name: "tt", section: Search, state: Built, default: "false", set: |s, k, v| { s.config.tt = boolean(k, v)?; Ok(()) }, label: |s| flag("tt", s.config.tt, D.tt) },
    Key { name: "edge_state", section: Search, state: Built, default: "true", set: |s, k, v| { s.config.edge_state = boolean(k, v)?; Ok(()) }, label: |s| flag("edge_state", s.config.edge_state, D.edge_state) },
    Key { name: "attack_focus", section: Search, state: Built, default: "false", set: |s, k, v| { s.config.attack_focus = boolean(k, v)?; Ok(()) }, label: |s| flag("attack_focus", s.config.attack_focus, D.attack_focus) },
    Key { name: "skip_pass", section: Search, state: Built, default: "false", set: |s, k, v| { s.config.skip_pass = boolean(k, v)?; Ok(()) }, label: |s| flag("skip_pass", s.config.skip_pass, D.skip_pass) },
    // landmiss (gx-b41e): a land the base plays is played, not searched.
    Key { name: "land_first", section: Search, state: Built, default: "false", set: |s, k, v| { s.config.land_first = boolean(k, v)?; Ok(()) }, label: |s| flag("land_first", s.config.land_first, D.land_first) },
    // An activation whose effect is already in force is no candidate (#4870).
    Key { name: "drop_in_force", section: Search, state: Built, default: "false", set: |s, k, v| { s.config.drop_in_force = boolean(k, v)?; Ok(()) }, label: |s| flag("drop_in_force", s.config.drop_in_force, D.drop_in_force) },
    Key { name: "opponent_nodes", section: Search, state: Built, default: "true", set: |s, k, v| { s.config.opponent_nodes = boolean(k, v)?; Ok(()) }, label: |s| flag("opponent_nodes", s.config.opponent_nodes, D.opponent_nodes) },
    Key { name: "opponent_focus", section: Search, state: Built, default: "\"all\"", set: |s, k, v| { s.config.opponent_focus = match word(k, v, &["all", "leader"])? { "leader" => crate::sim::OpponentFocus::Leader, _ => crate::sim::OpponentFocus::All }; Ok(()) }, label: |s| (s.config.opponent_focus == crate::sim::OpponentFocus::Leader).then(|| "opponent_focus=leader".to_owned()) },
    Key { name: "cand_order", section: Search, state: Built, default: "\"key\"", set: |s, k, v| { s.config.cand_order = match word(k, v, &["key", "rank", "side", "net"])? { "rank" => crate::sim::CandOrder::Rank, "side" => crate::sim::CandOrder::Side, "net" => crate::sim::CandOrder::Net, _ => crate::sim::CandOrder::Key }; Ok(()) }, label: |s| match s.config.cand_order { crate::sim::CandOrder::Key => None, crate::sim::CandOrder::Rank => Some("cand_order=rank".to_owned()), crate::sim::CandOrder::Side => Some("cand_order=side".to_owned()), crate::sim::CandOrder::Net => Some("cand_order=net".to_owned()) } },
    Key { name: "cand_random", section: Search, state: Built, default: "false", set: |s, k, v| { s.config.cand_random = boolean(k, v)?; Ok(()) }, label: |s| flag("cand_random", s.config.cand_random, D.cand_random) },
    Key { name: "leaf_settle", section: Search, state: Built, default: "\"stack\"", set: |s, k, v| { s.config.leaf_settle = settle(k, v)?; Ok(()) }, label: settle_label },
    // C07, the turn horizon: decisions a `turns:N` settle answers a boundary.
    Key { name: "settle_cap", section: Search, state: Built, default: "160", set: |s, k, v| { s.config.settle_cap = int(k, v, 1, MAX)? as u32; Ok(()) }, label: |s| num("settle_cap", s.config.settle_cap, D.settle_cap) },
    Key { name: "leaf_weights", section: Search, state: Built, default: "[1, 2, 3, 1, -2]", set: set_leaf_weights, label: weights_label },
    // C38a: the played leaf's weight on mana sources; its label is the row's.
    Key { name: "leaf_mana", section: Search, state: Built, default: "3", set: set_leaf_mana, label: |_| None },
    Key { name: "fpu", section: Search, state: Built, default: "0.0", set: |s, k, v| { s.config.fpu = unit_q16(k, v)?; Ok(()) }, label: |s| num("fpu_q16", s.config.fpu, D.fpu) },
    Key { name: "rollout_random", section: Search, state: Reserved, default: "false", set: |_, k, v| reserved(k, boolean(k, v)?, false), label: |_| None },
    Key { name: "dedupe_rollouts", section: Search, state: Reserved, default: "false", set: |_, k, v| reserved(k, boolean(k, v)?, false), label: |_| None },
    Key { name: "node_cache", section: Search, state: Built, default: "256", set: |s, k, v| { s.config.node_cache = int(k, v, 0, u16::MAX as i64)? as u16; if s.config.node_cache > 0 { s.config.world_seeds = true; } Ok(()) }, label: |s| num("node_cache", s.config.node_cache.into(), D.node_cache.into()) },
    Key { name: "tt_entries", section: Search, state: Reserved, default: "4096", set: |_, k, v| reserved(k, int(k, v, 0, MAX)?, 4096), label: |_| None },
    Key { name: "name_keys", section: Search, state: Reserved, default: "false", set: |_, k, v| reserved(k, boolean(k, v)?, false), label: |_| None },
    Key { name: "noise", section: Search, state: Built, default: "0.0", set: |s, k, v| { s.config.noise = unit_q16(k, v)?; Ok(()) }, label: |s| num("noise_q16", s.config.noise, D.noise) },
    Key { name: "noise_alpha", section: Search, state: Built, default: "1.0", set: |s, k, v| { s.config.noise_alpha = noise_alpha(k, v)?; Ok(()) }, label: |s| num("noise_alpha_q16", s.config.noise_alpha, D.noise_alpha) },
    Key { name: "temp", section: Search, state: Built, default: "0.0", set: set_temp, label: |s| num("temp_q16", s.config.temp, D.temp) },
    Key { name: "urgency", section: Search, state: Built, default: "0.0", set: set_urgency, label: |s| num("urgency_q16", s.config.urgency, D.urgency) },
    Key { name: "adapt_fast_sims", section: Search, state: Built, default: "0", set: |s, k, v| { s.config.adapt_fast_sims = int(k, v, 0, MAX)? as u32; Ok(()) }, label: |s| num("adapt_fast_sims", s.config.adapt_fast_sims, D.adapt_fast_sims) },
    Key { name: "adapt_top1", section: Search, state: Built, default: "0.0", set: |s, k, v| { s.config.adapt_top1 = unit_q16(k, v)?; Ok(()) }, label: |s| num("adapt_top1_q16", s.config.adapt_top1, D.adapt_top1) },
    // `1` reads as "unset", as gorge's `Discount` does.
    Key { name: "discount", section: Search, state: Reserved, default: "0.0", set: |_, k, v| reserved(k, Some(decimal(k, v)?).filter(|&g| g != 1.0).unwrap_or(0.0), 0.0), label: |_| None },
    Key { name: "max_n", section: Search, state: Built, default: "true", set: |s, k, v| { s.config.max_n = boolean(k, v)?; Ok(()) }, label: |s| flag("max_n", s.config.max_n, D.max_n) },
    // The seat's roles, its preset and its list knowledge.
    Key { name: "base", section: Seat, state: Reserved, default: "\"engine\"", set: |_, k, v| reserved(k, text(k, v)?, "engine"), label: |_| None },
    Key { name: "fallback", section: Seat, state: Reserved, default: "\"walk\"", set: |_, k, v| reserved(k, text(k, v)?, "walk"), label: |_| None },
    Key { name: "settle_policy", section: Seat, state: Reserved, default: "\"walk\"", set: |_, k, v| reserved(k, text(k, v)?, "walk"), label: |_| None },
    // The fast-evaluation preset (owner): an alias of `sims = 25`; the label records the sims.
    Key { name: "preset", section: Seat, state: Built, default: "none", set: |s, k, v| { word(k, v, &["fast"])?; s.config.sims = 25; Ok(()) }, label: |_| None },
    // What the seat knows of each opponent's list (owner Q1): exact (today) or inferred.
    Key { name: "lists", section: Seat, state: Built, default: "\"exact\"", set: |_, k, v| reserved(k, word(k, v, &["exact", "inferred"])?, "exact"), label: |_| None },
    // The leaf evaluator (`gx_search::eval`): `leaf = "mix"` scores with the
    // spec the other keys write; its label part carries the spec's hash.
    Key { name: "leaf", section: Eval, state: Built, default: "\"played\"", set: set_leaf, label: leaf_label },
    Key { name: "signals", section: Eval, state: Built, default: "all seven", set: |s, k, v| s.eval.set_signal_names(&names(k, v)?), label: |_| None },
    Key { name: "weights", section: Eval, state: Built, default: "[1, 2, 3, 1, -2, 0, 3]", set: |s, k, v| s.eval.set_weights(&eval_weights(k, v)?), label: |_| None },
    Key { name: "mixer", section: Eval, state: Built, default: "\"fixed\"", set: |_, k, v| reserved(k, text(k, v)?, "fixed"), label: |_| None },
    Key { name: "normalise", section: Eval, state: Built, default: "\"shares\"", set: set_normalise, label: |_| None },
    Key { name: "belief", section: Eval, state: Reserved, default: "\"even\"", set: |_, k, v| reserved(k, text(k, v)?, "even"), label: |_| None },
    // N2: the tree's prior, PUCT's uniform one or the net's policy head; read
    // under any leaf, so its label part is its own.
    Key { name: "prior", section: Eval, state: Built, default: "\"uniform\"", set: set_prior, label: |s| (s.eval.prior() == Prior::Net).then(|| "prior=net".into()) },
    Key { name: "prior_temp", section: Eval, state: Built, default: "1.0", set: set_prior_temp, label: |s| num("prior_temp_q16", s.eval.prior_temp(), ONE as u32) },
    Key { name: "base_prior_own", section: Eval, state: Built, default: "0.7", set: |s, k, v| set_base_prior(s, k, v, true), label: |s| num("base_prior_own_q16", s.eval.prior_base(), Spec::DEFAULT.prior_base()) },
    Key { name: "base_prior_opp", section: Eval, state: Built, default: "0.0", set: |s, k, v| set_base_prior(s, k, v, false), label: |s| num("base_prior_opp_q16", s.eval.prior_base_opp(), Spec::DEFAULT.prior_base_opp()) },
    Key { name: "prior_mix", section: Eval, state: Built, default: "0.0", set: set_prior_mix, label: |s| num("prior_mix_q16", s.eval.prior_mix(), 0) },
    // N1: the net `"net:<head>"` signals read, loaded once a seat; its label
    // part is the file's digest, never the path.
    Key { name: "net", section: Eval, state: Built, default: "\"none\"", set: set_net, label: |s| s.eval.net().map(|n| format!("net={:016x}", n.digest())) },
];

/// The row of `name` in `section`.
pub fn key(section: Section, name: &str) -> Option<&'static Key> {
    KEYS.iter().find(|k| k.section == section && k.name == name)
}

/// Writes `name = v` of `section` into `s`, or says why not: an unknown key,
/// a wrong type, a value out of range, or a reserved key off its default.
pub fn set(s: &mut Settings, section: Section, name: &str, v: &Value) -> Result<(), String> {
    match key(section, name) {
        Some(k) => (k.set)(s, k.name, v),
        None => Err(format!("`{name}` is not a key of {}", section.table())),
    }
}

/// The keys together, once every table is read: `weights` has one entry per
/// listed signal, and `[seat.eval]` moved off its defaults only under
/// `leaf = "mix"`, which is the one leaf that reads it. Says which key to
/// blame.
pub fn check(s: &Settings) -> Result<(), (&'static str, String)> {
    s.eval.check().map_err(|m| ("weights", m))?;
    s.eval.check_net().map_err(|m| ("signals", m))?;
    s.eval.check_prior().map_err(|m| ("prior", m))?;
    if s.eval.prior() == Prior::Net && s.strategy != Strategy::Tree {
        let m = "`prior = \"net\"` is the tree's prior; the flat strategy has none";
        return Err(("prior", m.into()));
    }
    if s.config.leaf != Leaf::Mix && s.eval.leafless() != s.eval {
        let m = "`[seat.eval]` `signals` and `weights` are read under `leaf = \"mix\"` only";
        return Err(("leaf", m.into()));
    }
    Ok(())
}

/// A row's name of a seat: `policy`, and every setting that differs from
/// the defaults (`search[sims=16;limit=4]`), so `--resume` never mixes rows
/// of different settings.
pub fn label(policy: &str, s: &Settings) -> String {
    let parts: Vec<String> = KEYS.iter().filter_map(|k| (k.label)(s)).collect();
    if parts.is_empty() {
        policy.to_owned()
    } else {
        format!("{policy}[{}]", parts.join(";"))
    }
}

/// The `[seat.eval]` parts of [`label`], in label order: `leaf=mix`, then
/// `eval=<hash>` off the default spec, then `net=<digest>`; none under the
/// played leaf. A driver that names a seat by its written keys puts these in
/// place of the `[seat.eval]` keys, so a net is named by its digest.
pub fn eval_label(s: &Settings) -> Vec<String> {
    KEYS.iter()
        .filter(|k| k.section == Eval)
        .filter_map(|k| (k.label)(s))
        .collect()
}

fn num(k: &str, v: u32, d: u32) -> Option<String> {
    (v != d).then(|| format!("{k}={v}"))
}

fn flag(k: &str, v: bool, d: bool) -> Option<String> {
    (v != d).then(|| format!("{k}={v}"))
}

/// A reserved key at a value other than its default.
fn reserved<T: PartialEq + fmt::Display>(k: &str, got: T, default: T) -> Result<(), String> {
    if got == default {
        return Ok(());
    }
    Err(format!(
        "`{k}` = {got} is not built yet; only {default} is accepted (runs/README.md, \"Search settings\")"
    ))
}

fn int(k: &str, v: &Value, lo: i64, hi: i64) -> Result<i64, String> {
    let range = if hi == MAX {
        format!("`{k}` is at least {lo}")
    } else {
        format!("`{k}` is {lo}..={hi}")
    };
    match v {
        Value::Int(n) if (lo..=hi).contains(n) => Ok(*n),
        Value::Int(_) => Err(range),
        _ => Err(format!("`{k}` is an integer")),
    }
}

fn boolean(k: &str, v: &Value) -> Result<bool, String> {
    match v {
        Value::Bool(b) => Ok(*b),
        _ => Err(format!("`{k}` is true or false")),
    }
}

/// A decimal number; an integer is one too.
fn decimal(k: &str, v: &Value) -> Result<f64, String> {
    match v {
        Value::Decimal(x) => Ok(*x),
        Value::Int(n) => Ok(*n as f64),
        _ => Err(format!("`{k}` is a number")),
    }
}

fn text<'v>(k: &str, v: &'v Value) -> Result<&'v str, String> {
    match v {
        Value::Word(w) => Ok(w),
        _ => Err(format!("`{k}` is a string")),
    }
}

/// One of `words`.
fn word<'v>(k: &str, v: &'v Value, words: &[&str]) -> Result<&'v str, String> {
    let w = text(k, v)?;
    if words.contains(&w) {
        return Ok(w);
    }
    let list: Vec<String> = words.iter().map(|w| format!("{w:?}")).collect();
    Err(format!("`{k}` is one of {}", list.join(", ")))
}

/// PUCT's constant as a decimal, stored in Q16 ([`ONE`]).
fn cpuct(k: &str, v: &Value) -> Result<u32, String> {
    match decimal(k, v)? {
        c if c.is_finite() && c > 0.0 && c <= 1000.0 => {
            Ok((c * ONE as f64).round().max(1.0) as u32)
        }
        _ => Err(format!("`{k}` is above 0 and at most 1000")),
    }
}

/// `0` and `1` are the engine's plan alone.
fn plans(k: &str, v: &Value) -> Result<u8, String> {
    match int(k, v, 0, 3) {
        Ok(n) => Ok(n.max(1) as u8),
        Err(_) => Err(format!("`{k}` is 1..=3")),
    }
}

/// `"none"`, `"stack"`, `"turn"`, or the turn horizon `"turns:N"`, N in 1..=8.
fn settle(k: &str, v: &Value) -> Result<Settle, String> {
    let w = text(k, v)?;
    Ok(match (w, w.strip_prefix("turns:").map(str::as_bytes)) {
        ("none", _) => Settle::None,
        ("stack", _) => Settle::Stack,
        ("turn", _) => Settle::Turn,
        (_, Some(&[n @ b'1'..=b'8'])) => Settle::Turns(n - b'0'),
        (_, Some(_)) => return Err(format!("`{k}` = \"turns:N\" takes N in 1..=8")),
        _ => {
            let m = "is one of \"none\", \"stack\", \"turn\", \"turns:N\"";
            return Err(format!("`{k}` {m}"));
        }
    })
}

fn settle_label(s: &Settings) -> Option<String> {
    let mode = match s.config.leaf_settle {
        Settle::None => "none".into(),
        Settle::Stack => "stack".into(),
        Settle::Turn => "turn".into(),
        Settle::Turns(n) => format!("turns:{n}"),
    };
    (s.config.leaf_settle != D.leaf_settle).then(|| format!("leaf_settle={mode}"))
}

/// Five or six integers in -99..=99: life, hand, permanents, stats,
/// commander, and a spell on the stack (0 when left out).
fn weights(k: &str, v: &Value) -> Result<Leaf, String> {
    let Value::Row(row) = v else {
        return Err(format!("`{k}` is five or six integers"));
    };
    if !matches!(row.len(), 5 | 6) {
        let m = "is five or six integers: life, hand, permanents, stats, commander, stack";
        return Err(format!("`{k}` {m}"));
    }
    if row.iter().any(|w| !(-99..=99).contains(w)) {
        return Err(format!("each `{k}` entry is -99..=99"));
    }
    let w = |i: usize| row.get(i).copied().unwrap_or(0) as i16;
    Ok(Leaf::Weighted(Weights {
        life: w(0),
        hand: w(1),
        permanents: w(2),
        stats: w(3),
        commander: w(4),
        stack: w(5),
        mana: 0,
    }))
}

/// `w` as a leaf: [`Leaf::Played`] when it is the played row, so a key
/// written at its default leaves the settings as they were.
fn row(w: Weights) -> Leaf {
    if w == Weights::PLAYED {
        Leaf::Played
    } else {
        Leaf::Weighted(w)
    }
}

/// `leaf_weights`: the played leaf's row, keeping `leaf_mana`'s weight;
/// under `leaf = "mix"` the row is `[seat.eval] weights`, so only the default
/// row is accepted there.
fn set_leaf_weights(s: &mut Settings, k: &'static str, v: &Value) -> Result<(), String> {
    let l = weights(k, v)?;
    if s.config.leaf != Leaf::Mix {
        let mana = s.config.leaf.weights().mana;
        s.config.leaf = row(Weights {
            mana,
            ..l.weights()
        });
    } else if (Weights {
        mana: Weights::PLAYED.mana,
        ..l.weights()
    }) != Weights::PLAYED
    {
        return Err(format!(
            "`{k}` is the played leaf's row; under `leaf = \"mix\"` write `[seat.eval] weights`"
        ));
    }
    Ok(())
}

/// `leaf_mana`: the played leaf's weight on mana sources, -99..=99 (3 by
/// default), kept with the rest of the row; under `leaf = "mix"` the
/// evaluator's `mana` signal and its weight are written in `[seat.eval]`
/// instead, so only the default is accepted there.
fn set_leaf_mana(s: &mut Settings, k: &'static str, v: &Value) -> Result<(), String> {
    let mana = int(k, v, -99, 99)? as i16;
    if s.config.leaf == Leaf::Mix {
        if mana == Weights::PLAYED.mana {
            return Ok(());
        }
        let m = "is the played leaf's; under `leaf = \"mix\"` weigh `mana` in `[seat.eval]`";
        return Err(format!("`{k}` {m}"));
    }
    s.config.leaf = row(Weights {
        mana,
        ..s.config.leaf.weights()
    });
    Ok(())
}

/// `leaf`: `"played"`, the weight row of `leaf_weights`, or `"mix"`, the
/// evaluator of `[seat.eval]`.
fn set_leaf(s: &mut Settings, k: &'static str, v: &Value) -> Result<(), String> {
    if word(k, v, &["played", "mix"])? == "played" {
        if s.config.leaf == Leaf::Mix {
            s.config.leaf = Leaf::Played;
        }
        return Ok(());
    }
    if s.config.leaf.weights() != Weights::PLAYED {
        return Err(format!(
            "`{k}` = \"mix\" takes its row from `[seat.eval] weights`; leave `leaf_weights` and `leaf_mana` out"
        ));
    }
    s.config.leaf = Leaf::Mix;
    Ok(())
}

/// `leaf=mix`, and the evaluator's hash when it is not the default one.
fn leaf_label(s: &Settings) -> Option<String> {
    if s.config.leaf != Leaf::Mix {
        return None;
    }
    if s.eval == Spec::DEFAULT {
        return Some("leaf=mix".into());
    }
    Some(format!("leaf=mix;eval={:016x}", s.eval.hash()))
}

/// Signal names: a list of words, or one word of names joined by commas.
fn names<'v>(k: &str, v: &'v Value) -> Result<Vec<&'v str>, String> {
    match v {
        Value::Words(w) => Ok(w.iter().map(String::as_str).collect()),
        Value::Word(w) => Ok(w.split(',').collect()),
        _ => Err(format!("`{k}` is a list of signal names")),
    }
}

/// `net`: `"none"`, or the path of a `gxnet/2` file, loaded here, once.
fn set_net(s: &mut Settings, k: &'static str, v: &Value) -> Result<(), String> {
    let net = match text(k, v)? {
        "none" => None,
        path => Some(Net::load(path)?),
    };
    s.eval.set_net(net);
    Ok(())
}

/// `prior`: `"uniform"` or `"net"` (the net's policy head; `net = PATH`
/// names the net).
fn set_prior(s: &mut Settings, k: &'static str, v: &Value) -> Result<(), String> {
    let p = Prior::of(text(k, v)?).ok_or_else(|| format!("`{k}` is \"uniform\" or \"net\""))?;
    s.eval.set_prior(p);
    Ok(())
}

/// `normalise`: `"shares"` or `"direct"`.
fn set_normalise(s: &mut Settings, k: &'static str, v: &Value) -> Result<(), String> {
    let n =
        Normalise::of(text(k, v)?).ok_or_else(|| format!("`{k}` is \"shares\" or \"direct\""))?;
    s.eval.set_normalise(n);
    Ok(())
}

/// `prior_temp`: policy softmax temperature in `0.1..=100.0`, stored in Q16.
fn set_prior_temp(s: &mut Settings, k: &'static str, v: &Value) -> Result<(), String> {
    match decimal(k, v)? {
        t if t.is_finite() && (0.1..=100.0).contains(&t) => {
            s.eval
                .set_prior_temp((t * ONE as f64).round().max(1.0) as u32);
            Ok(())
        }
        _ => Err(format!("`{k}` is 0.1..=100.0")),
    }
}

/// `prior_mix`: uniform-prior mixing fraction in `0.0..=1.0`, stored in Q16.
fn set_prior_mix(s: &mut Settings, k: &'static str, v: &Value) -> Result<(), String> {
    match decimal(k, v)? {
        m if m.is_finite() && (0.0..=1.0).contains(&m) => {
            s.eval.set_prior_mix((m * ONE as f64).round() as u32);
            Ok(())
        }
        _ => Err(format!("`{k}` is 0.0..=1.0")),
    }
}

/// `base_prior_own` / `base_prior_opp`: base-policy prior share in `0.0..=1.0`,
/// stored in Q16 (own defaults to 0.7, `0` = off; no effect while `prior = "net"`).
fn set_base_prior(s: &mut Settings, k: &'static str, v: &Value, own: bool) -> Result<(), String> {
    match decimal(k, v)? {
        m if m.is_finite() && (0.0..=1.0).contains(&m) => {
            let b = (m * ONE as f64).round() as u32;
            s.eval.set_prior_base(own.then_some(b), (!own).then_some(b));
            Ok(())
        }
        _ => Err(format!("`{k}` is 0.0..=1.0")),
    }
}

/// `temp`: root visit-sampling temperature in `0.0..=10.0`, stored in Q16 (`0` = greedy).
fn set_temp(s: &mut Settings, k: &'static str, v: &Value) -> Result<(), String> {
    match decimal(k, v)? {
        0.0 => {
            s.config.temp = 0;
            Ok(())
        }
        t if t.is_finite() && t > 0.0 && t <= 10.0 => {
            s.config.temp = (t * ONE as f64).round().max(1.0) as u32;
            Ok(())
        }
        _ => Err(format!("`{k}` is 0.0..=10.0")),
    }
}

/// A Q16 setting in `0.0..=1.0`; 0 is off, any other value at least one unit.
fn unit_q16(k: &'static str, v: &Value) -> Result<u32, String> {
    match decimal(k, v)? {
        0.0 => Ok(0),
        x if (0.0..=1.0).contains(&x) => Ok((x * ONE as f64).round().max(1.0) as u32),
        _ => Err(format!("`{k}` is 0.0..=1.0")),
    }
}

/// `noise_alpha`: the root noise's Dirichlet concentration in `0.1..=100.0`, stored in Q16.
fn noise_alpha(k: &'static str, v: &Value) -> Result<u32, String> {
    match decimal(k, v)? {
        a if (0.1..=100.0).contains(&a) => Ok((a * ONE as f64).round() as u32),
        _ => Err(format!("`{k}` is 0.1..=100.0")),
    }
}

/// `urgency`: non-muting winning-line urgency bonus in `0.0..=0.5`, stored in Q16.
fn set_urgency(s: &mut Settings, k: &'static str, v: &Value) -> Result<(), String> {
    match decimal(k, v)? {
        0.0 => {
            s.config.urgency = 0;
            Ok(())
        }
        u if u.is_finite() && u > 0.0 && u <= 0.5 => {
            s.config.urgency = (u * ONE as f64).round().max(1.0) as u32;
            Ok(())
        }
        _ => Err(format!("`{k}` is 0.0..=0.5")),
    }
}

/// `sims_pool`: `/`‑separated list of 1..=8 positive `u32` simulation budgets, or `""` for off.
fn set_sims_pool(s: &mut Settings, k: &'static str, v: &Value) -> Result<(), String> {
    let mut pool = [0u32; 8];
    match v {
        Value::Int(n) => {
            if !(1..=MAX).contains(n) {
                return Err(format!("`{k}` entries are positive integers"));
            }
            pool[0] = *n as u32;
            s.config.sims_pool = pool;
            s.config.sims_pool_len = 1;
            Ok(())
        }
        Value::Word(w) if w.is_empty() => {
            s.config.sims_pool = pool;
            s.config.sims_pool_len = 0;
            Ok(())
        }
        Value::Word(w) => {
            let mut len = 0usize;
            for part in w.split('/') {
                if len >= pool.len() {
                    return Err(format!("`{k}` takes at most 8 entries"));
                }
                let n: u32 = part.parse().ok().filter(|&x| x >= 1).ok_or_else(|| {
                    format!("`{k}` entries are positive integers separated by `/`")
                })?;
                pool[len] = n;
                len += 1;
            }
            s.config.sims_pool = pool;
            s.config.sims_pool_len = len as u8;
            Ok(())
        }
        _ => Err(format!(
            "`{k}` is a `/`-separated list of 1..=8 positive integers"
        )),
    }
}

fn sims_pool_label(s: &Settings) -> Option<String> {
    let len = usize::from(s.config.sims_pool_len).min(s.config.sims_pool.len());
    if len == 0 {
        return None;
    }
    let parts: Vec<String> = s.config.sims_pool[..len]
        .iter()
        .map(u32::to_string)
        .collect();
    Some(format!("sims_pool={}", parts.join("/")))
}

/// `[seat.eval] weights`: integers in -999..=999, one per listed signal
/// (a lone integer is a row of one, as `search[weights=4]` writes it).
fn eval_weights(k: &str, v: &Value) -> Result<Vec<i16>, String> {
    let one;
    let row = match v {
        Value::Row(row) => row,
        Value::Int(n) => {
            one = [*n];
            &one[..]
        }
        _ => return Err(format!("`{k}` is a list of integers")),
    };
    if row.iter().any(|w| !(-999..=999).contains(w)) {
        return Err(format!("each `{k}` entry is -999..=999"));
    }
    Ok(row.iter().map(|&w| w as i16).collect())
}

/// The row by its numbers: the stack weight when it is not 0 or the mana
/// weight follows, the mana weight when it is not `leaf_mana`'s default.
fn weights_label(s: &Settings) -> Option<String> {
    let w = s.config.leaf.weights();
    if w == D.leaf.weights() {
        return None;
    }
    let mut l = format!(
        "leaf_weights={}.{}.{}.{}.{}",
        w.life, w.hand, w.permanents, w.stats, w.commander
    );
    let mana = w.mana != Weights::PLAYED.mana;
    if w.stack != 0 || mana {
        l.push_str(&format!(".{}", w.stack));
    }
    if mana {
        l.push_str(&format!(".{}", w.mana));
    }
    Some(l)
}

#[cfg(test)]
mod tests;
