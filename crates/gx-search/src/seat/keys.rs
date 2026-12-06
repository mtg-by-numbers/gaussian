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

use crate::eval::{Net, Prior, Spec};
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
    Key { name: "worlds", section: Search, state: Built, default: "0", set: |s, k, v| { s.config.worlds = int(k, v, 0, MAX)? as u32; Ok(()) }, label: |s| num("worlds", s.config.worlds, D.worlds) },
    Key { name: "max_steps", section: Search, state: Built, default: "256", set: |s, k, v| { s.config.walk_cap = int(k, v, 1, MAX)? as u32; Ok(()) }, label: |s| num("max_steps", s.config.walk_cap, D.walk_cap) },
    Key { name: "limit", section: Search, state: Built, default: "6", set: |s, k, v| { s.config.candidates = int(k, v, 1, CAND)? as u8; Ok(()) }, label: |s| num("limit", s.config.candidates.into(), D.candidates.into()) },
    Key { name: "cpuct", section: Search, state: Built, default: "1.25", set: |s, k, v| { s.config.cpuct = cpuct(k, v)?; Ok(()) }, label: |s| num("cpuct_q16", s.config.cpuct, D.cpuct) },
    Key { name: "prior_top_k", section: Search, state: Built, default: "0", set: |s, k, v| { s.config.prior_top_k = int(k, v, 0, CAND)? as u8; Ok(()) }, label: |s| num("prior_top_k", s.config.prior_top_k.into(), D.prior_top_k.into()) },
    Key { name: "widen_visits", section: Search, state: Built, default: "8", set: |s, k, v| { s.config.widen_visits = int(k, v, 1, 1024)? as u32; Ok(()) }, label: |s| num("widen_visits", s.config.widen_visits, D.widen_visits) },
    Key { name: "payment_plans", section: Search, state: Built, default: "1", set: |s, k, v| { s.config.payment_plans = plans(k, v)?; Ok(()) }, label: |s| num("payment_plans", s.config.payment_plans.into(), D.payment_plans.into()) },
    Key { name: "opponent_limit", section: Search, state: Built, default: "6", set: |s, k, v| { s.config.opponent_limit = int(k, v, 1, CAND)? as u8; Ok(()) }, label: |s| num("opponent_limit", s.config.opponent_limit.into(), D.opponent_limit.into()) },
    Key { name: "stop_early", section: Search, state: Built, default: "true", set: |s, k, v| { s.config.stop_early = boolean(k, v)?; Ok(()) }, label: |s| flag("stop_early", s.config.stop_early, D.stop_early) },
    Key { name: "diverge_siblings", section: Search, state: Built, default: "true", set: |s, k, v| { s.config.diverge_siblings = boolean(k, v)?; Ok(()) }, label: |s| flag("diverge_siblings", s.config.diverge_siblings, D.diverge_siblings) },
    Key { name: "tt", section: Search, state: Built, default: "false", set: |s, k, v| { s.config.tt = boolean(k, v)?; Ok(()) }, label: |s| flag("tt", s.config.tt, D.tt) },
    Key { name: "edge_state", section: Search, state: Built, default: "true", set: |s, k, v| { s.config.edge_state = boolean(k, v)?; Ok(()) }, label: |s| flag("edge_state", s.config.edge_state, D.edge_state) },
    Key { name: "skip_pass", section: Search, state: Built, default: "false", set: |s, k, v| { s.config.skip_pass = boolean(k, v)?; Ok(()) }, label: |s| flag("skip_pass", s.config.skip_pass, D.skip_pass) },
    Key { name: "opponent_nodes", section: Search, state: Built, default: "true", set: |s, k, v| { s.config.opponent_nodes = boolean(k, v)?; Ok(()) }, label: |s| flag("opponent_nodes", s.config.opponent_nodes, D.opponent_nodes) },
    Key { name: "leaf_settle", section: Search, state: Built, default: "\"stack\"", set: |s, k, v| { s.config.leaf_settle = settle(k, v)?; Ok(()) }, label: settle_label },
    // C07, the turn horizon: decisions a `turns:N` settle answers a boundary.
    Key { name: "settle_cap", section: Search, state: Built, default: "160", set: |s, k, v| { s.config.settle_cap = int(k, v, 1, MAX)? as u32; Ok(()) }, label: |s| num("settle_cap", s.config.settle_cap, D.settle_cap) },
    Key { name: "leaf_weights", section: Search, state: Built, default: "[1, 2, 3, 1, -2]", set: set_leaf_weights, label: weights_label },
    // C38a: the played leaf's weight on mana sources; its label is the row's.
    Key { name: "leaf_mana", section: Search, state: Built, default: "3", set: set_leaf_mana, label: |_| None },
    Key { name: "fpu", section: Search, state: Reserved, default: "0.0", set: |_, k, v| reserved(k, decimal(k, v)?, 0.0), label: |_| None },
    Key { name: "rollout_random", section: Search, state: Reserved, default: "false", set: |_, k, v| reserved(k, boolean(k, v)?, false), label: |_| None },
    Key { name: "dedupe_rollouts", section: Search, state: Reserved, default: "false", set: |_, k, v| reserved(k, boolean(k, v)?, false), label: |_| None },
    Key { name: "node_cache", section: Search, state: Reserved, default: "0", set: |_, k, v| reserved(k, int(k, v, 0, MAX)?, 0), label: |_| None },
    Key { name: "tt_entries", section: Search, state: Reserved, default: "4096", set: |_, k, v| reserved(k, int(k, v, 0, MAX)?, 4096), label: |_| None },
    Key { name: "name_keys", section: Search, state: Reserved, default: "false", set: |_, k, v| reserved(k, boolean(k, v)?, false), label: |_| None },
    Key { name: "noise", section: Search, state: Reserved, default: "false", set: |_, k, v| reserved(k, boolean(k, v)?, false), label: |_| None },
    Key { name: "temp", section: Search, state: Reserved, default: "0.0", set: |_, k, v| reserved(k, decimal(k, v)?, 0.0), label: |_| None },
    // `1` reads as "unset", as gorge's `Discount` does.
    Key { name: "discount", section: Search, state: Reserved, default: "0.0", set: |_, k, v| reserved(k, Some(decimal(k, v)?).filter(|&g| g != 1.0).unwrap_or(0.0), 0.0), label: |_| None },
    Key { name: "max_n", section: Search, state: Reserved, default: "true", set: |_, k, v| reserved(k, boolean(k, v)?, true), label: |_| None },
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
    Key { name: "normalise", section: Eval, state: Built, default: "\"shares\"", set: |_, k, v| reserved(k, text(k, v)?, "shares"), label: |_| None },
    Key { name: "belief", section: Eval, state: Reserved, default: "\"even\"", set: |_, k, v| reserved(k, text(k, v)?, "even"), label: |_| None },
    // N2: the tree's prior, PUCT's uniform one or the net's policy head; read
    // under any leaf, so its label part is its own.
    Key { name: "prior", section: Eval, state: Built, default: "\"uniform\"", set: set_prior, label: |s| (s.eval.prior() == Prior::Net).then(|| "prior=net".into()) },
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
    Some(format!("leaf=mix;eval={:016x}", s.eval.resolve().hash()))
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
mod tests {
    use super::*;
    use crate::eval::Signal;

    /// No key is listed twice in one section, and every key at its default
    /// leaves the settings and the label as they were.
    #[test]
    fn keys_are_unique_and_defaults_change_nothing() {
        for (i, k) in KEYS.iter().enumerate() {
            let first = KEYS
                .iter()
                .position(|f| (f.section, f.name) == (k.section, k.name));
            assert_eq!(first, Some(i), "{} is listed twice", k.name);
        }
        let mut s = Settings::DEFAULT;
        for (name, v) in [
            ("sims", Value::Int(100)),
            ("leaf_weights", Value::Row(vec![1, 2, 3, 1, -2])),
            ("fpu", Value::Int(0)),
            ("discount", Value::Decimal(1.0)),
        ] {
            set(&mut s, Search, name, &v).unwrap();
        }
        for (name, w) in [("base", "engine"), ("fallback", "walk"), ("lists", "exact")] {
            set(&mut s, Seat, name, &Value::Word(w.into())).unwrap();
        }
        assert_eq!(label("search", &s), "search");
        assert_eq!(s.config.leaf.weights(), Weights::PLAYED);
        let e = set(&mut s, Seat, "lists", &Value::Word("inferred".into())).unwrap_err();
        assert!(e.contains("not built yet"), "{e}");
        set(&mut s, Seat, "preset", &Value::Word("fast".into())).unwrap();
        assert_eq!(label("search", &s), "search[sims=25]");
        assert!(set(&mut s, Seat, "preset", &Value::Word("slow".into())).is_err());
    }

    /// C07: `leaf_settle = "turns:N"` is the turn horizon under its own cap,
    /// `settle_cap` (160 a boundary, ignored by the other modes), and the
    /// earlier modes read and label as before.
    #[test]
    fn turn_horizon_keys() {
        let w = |t: &str| Value::Word(t.into());
        let mut s = Settings::DEFAULT;
        for (t, mode, l) in [
            ("none", Settle::None, "search[leaf_settle=none]"),
            ("turn", Settle::Turn, "search[leaf_settle=turn]"),
            ("stack", Settle::Stack, "search"),
            ("turns:1", Settle::Turns(1), "search[leaf_settle=turns:1]"),
            ("turns:8", Settle::Turns(8), "search[leaf_settle=turns:8]"),
        ] {
            set(&mut s, Search, "leaf_settle", &w(t)).unwrap();
            assert_eq!(
                (s.config.leaf_settle, label("search", &s).as_str()),
                (mode, l)
            );
        }
        for t in [
            "turns:0", "turns:9", "turns:", "turns:02", "turns", "turnss",
        ] {
            assert!(set(&mut s, Search, "leaf_settle", &w(t)).is_err(), "{t}");
        }
        set(&mut s, Search, "leaf_settle", &w("turns:2")).unwrap();
        set(&mut s, Search, "settle_cap", &Value::Int(160)).unwrap();
        assert_eq!(
            s.config,
            Config {
                leaf_settle: Settle::Turns(2),
                ..D
            }
        );
        assert_eq!(
            s.config.settle_budget(250),
            320,
            "its own cap, not the walk's"
        );
        set(&mut s, Search, "settle_cap", &Value::Int(40)).unwrap();
        assert_eq!(
            label("search", &s),
            "search[leaf_settle=turns:2;settle_cap=40]"
        );
        assert!(set(&mut s, Search, "settle_cap", &Value::Int(0)).is_err());
        for mode in [Settle::None, Settle::Stack, Settle::Turn] {
            let c = Config {
                leaf_settle: mode,
                settle_cap: 1,
                ..D
            };
            assert_eq!(c.settle_budget(250), D.walk_cap - 250, "{mode:?}");
            assert_eq!(c.settle_budget(300), 0, "{mode:?}");
        }
    }

    fn word(w: &str) -> Value {
        Value::Word(w.into())
    }

    /// C21: `[seat.eval]` at its defaults is today's seat; `leaf = "mix"`
    /// with the default spec is labelled `leaf=mix` and resolves to the
    /// default evaluator; a written spec adds its hash; the keys refuse
    /// what the README refuses.
    #[test]
    fn eval_keys_resolve_and_refuse() {
        let all = Signal::ALL.map(|g| g.name().to_owned()).to_vec();
        let mut s = Settings::DEFAULT;
        for (k, v) in [
            ("leaf", word("played")),
            ("mixer", word("fixed")),
            ("normalise", word("shares")),
            ("signals", Value::Words(all)),
            ("weights", Value::Row(vec![1, 2, 3, 1, -2, 0, 3])),
        ] {
            set(&mut s, Eval, k, &v).unwrap();
        }
        check(&s).unwrap();
        assert_eq!(s, Settings::DEFAULT);
        assert_eq!(label("search", &s), "search");
        set(&mut s, Eval, "leaf", &word("mix")).unwrap();
        assert_eq!(s.config.leaf, Leaf::Mix);
        assert_eq!(s.eval.resolve(), crate::eval::Evaluator::default());
        assert_eq!(label("search", &s), "search[leaf=mix]");
        set(&mut s, Eval, "signals", &word("life,hand")).unwrap();
        assert_eq!(check(&s).unwrap_err().0, "weights");
        set(&mut s, Eval, "weights", &Value::Row(vec![1, 2])).unwrap();
        check(&s).unwrap();
        let l = label("search", &s);
        assert!(
            l.starts_with("search[leaf=mix;eval=") && l.len() == 38,
            "{l}"
        );
        assert!(set(&mut s, Eval, "signals", &word("life,clock")).is_err());
        assert!(set(&mut s, Eval, "signals", &word("life,life")).is_err());
        assert!(set(&mut s, Eval, "weights", &Value::Row(vec![1000])).is_err());
        let e = set(&mut s, Eval, "mixer", &word("phase")).unwrap_err();
        assert!(e.contains("not built yet"), "{e}");
        // The spec is read under `mix` only.
        set(&mut s, Eval, "leaf", &word("played")).unwrap();
        assert_eq!(check(&s).unwrap_err().0, "leaf");
        // `leaf_weights` is the played leaf's row: refused beside `mix`.
        let mut s = Settings::DEFAULT;
        set(
            &mut s,
            Search,
            "leaf_weights",
            &Value::Row(vec![1, 2, 1, 1, -2]),
        )
        .unwrap();
        assert!(set(&mut s, Eval, "leaf", &word("mix")).is_err());
        let mut s = Settings::DEFAULT;
        set(&mut s, Eval, "leaf", &word("mix")).unwrap();
        set(
            &mut s,
            Search,
            "leaf_weights",
            &Value::Row(vec![1, 2, 3, 1, -2]),
        )
        .unwrap();
        assert!(
            set(
                &mut s,
                Search,
                "leaf_weights",
                &Value::Row(vec![1, 2, 1, 1, -2])
            )
            .is_err()
        );
        assert_eq!(s.config.leaf, Leaf::Mix);
    }

    /// C38a and the leaf-mana flip: the default evaluator reads `mana` at 3
    /// (a spec of the first six signals keeps the hash the default had
    /// before), `leaf_mana` is the played row's mana weight (3 by default),
    /// labelled through the row when it is not 3, kept by `leaf_weights` and,
    /// beside `leaf = "mix"`, refused off its default, where `[seat.eval]`
    /// weighs `mana` instead.
    #[test]
    fn mana_is_the_default_and_an_arm() {
        assert_eq!(Spec::DEFAULT.resolve().hash(), 0xeff5_d0c0_f92a_a25d);
        let mut six = Spec::DEFAULT;
        six.set_signals(&Signal::ALL[..6]).unwrap();
        assert_eq!(six.resolve().hash(), 0x0a4b_615a_fc66_d99f);
        let mut two = Spec::DEFAULT;
        two.set_signals(&[Signal::Life, Signal::Hand]).unwrap();
        assert_eq!(two.resolve().hash(), 0x055f_d143_b4d1_c340);
        assert_eq!(Weights::PLAYED.mana, 3);
        let mut s = Settings::DEFAULT;
        set(&mut s, Search, "leaf_mana", &Value::Int(3)).unwrap();
        assert_eq!(
            (s, label("search", &s).as_str()),
            (Settings::DEFAULT, "search")
        );
        set(&mut s, Search, "leaf_mana", &Value::Int(0)).unwrap();
        assert_eq!(s.config.leaf.weights().mana, 0);
        assert_eq!(label("search", &s), "search[leaf_weights=1.2.3.1.-2.0.0]");
        set(&mut s, Search, "leaf_mana", &Value::Int(2)).unwrap();
        assert_eq!(label("search", &s), "search[leaf_weights=1.2.3.1.-2.0.2]");
        let plain = Value::Row(vec![1, 2, 1, 1, -2]);
        set(&mut s, Search, "leaf_weights", &plain).unwrap();
        let w = s.config.leaf.weights();
        assert!(w.mana == 2 && w.permanents == 1);
        assert!(set(&mut s, Search, "leaf_mana", &Value::Int(100)).is_err());
        assert!(set(&mut s, Eval, "leaf", &word("mix")).is_err());
        let mut m = Settings::DEFAULT;
        set(&mut m, Eval, "leaf", &word("mix")).unwrap();
        set(&mut m, Search, "leaf_mana", &Value::Int(3)).unwrap();
        assert!(set(&mut m, Search, "leaf_mana", &Value::Int(2)).is_err());
        assert_eq!(m.eval.resolve().weights()[Signal::Mana as usize], 3);
        assert_eq!(label("search", &m), "search[leaf=mix]");
        let six = word("life,hand,permanents,stats,commander,stack");
        set(&mut m, Eval, "signals", &six).unwrap();
        let l = label("search", &m);
        assert_eq!(l, "search[leaf=mix;eval=0a4b615afc66d99f]");
    }
}
