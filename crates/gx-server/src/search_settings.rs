//! `gx-server::search_settings`: a hosted search seat's settings, read from
//! its seat kind and checked against the table's caps.
//!
//! A table seats a search seat by kind: `search` for the defaults, or
//! `search[k=v;k=v]`, each key read through the one key table every driver
//! reads ([`gx_search::seat::keys`], "Search settings" in `runs/README.md`),
//! with its ranges: `strategy` (`tree` or `flat`), `walk` (`hbot` or
//! `heuristic`, [`Walk`]), `sims`, `worlds`,
//! `max_steps`, `limit`, `cpuct`, `tt`, `edge_state`, `opponent_nodes`,
//! `opponent_limit`, `skip_pass`, `leaf_settle` (`turns:N` to at most
//! [`SearchCaps::settle_turns_max`] turns), the evaluator's `base_prior_own`
//! and `base_prior_opp` (shares of the base policy's answer in the tree's
//! prior), and the seat's `lists` (`exact` only). A key that holds a path
//! (`net`, `signals`, `prior`) is refused by name: a net for a hosted seat is
//! an operator setting. A key
//! whose feature is not built yet is reserved, as it is there: it is read,
//! and any value but its default is refused, so a table never asks for
//! something it does not get; `payment_plans` and `prior_top_k` are held at
//! their defaults here.
//!
//! The server's caps bound what a table may ask for ([`SearchCaps`]): a
//! value above one is refused by name (`sims 128 is above this server's
//! 64`), so one search can never spend a table's time. The total
//! simulations of one game are capped too, and the seat answers with its
//! base policy once they are spent (`bot::SearchSeat`).
//!
//! Design: [18-production-service.md](../../../docs/hld/18-production-service.md),
//! [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md).

use gx_search::eval::{Evaluator, Spec};
use gx_search::seat::keys::{self, Section, Settings, State, Value};
use gx_search::sim::{Config, MAX_CANDIDATES, Settle};

/// Which searcher a search seat runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Strategy {
    /// [`gx_search::tree`]: PUCT with max-n opponent nodes.
    #[default]
    Tree,
    /// [`gx_search::sim::flat`]: candidates scored by their mean, no tree.
    Flat,
}

/// The policy a tree walks its simulations with, as the run file's `walk`
/// key names it. The flat strategy always walks with the heuristic.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Walk {
    /// `hbot` with the program's card facts attached, and the seat's base
    /// answers with them too: the tree's default since SRCH-FLIP2 (D26),
    /// as the pair arm and the run file's seat walk.
    #[default]
    Hbot,
    /// `gx_policy::Heuristic`, the hosted walk before D26 reached the
    /// server (`walk = "heuristic"`); the base answers without card facts.
    Heuristic,
}

/// A checked search seat's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchSettings {
    /// The searcher.
    pub strategy: Strategy,
    /// The tree's walk policy ([`Walk`]); the flat strategy ignores it.
    pub walk: Walk,
    /// Simulations per searched decision.
    pub sims: u32,
    /// Worlds per search; `0` is one world per simulation.
    pub worlds: u32,
    /// Decisions one simulation's walk may answer.
    pub max_steps: u32,
    /// Candidates one root is scored on.
    pub limit: u8,
    /// The tree's exploration constant, in Q16.
    pub cpuct: u32,
    /// A transposition table at tree nodes ([`Config::tt`]).
    pub tt: bool,
    /// The public-state digest in edge keys ([`Config::edge_state`]).
    pub edge_state: bool,
    /// Whether an opponent's searched points are tree nodes.
    pub opponent_nodes: bool,
    /// Candidates an opponent's node keeps, `1..=limit`.
    pub opponent_limit: u8,
    /// Whether a priority pass outside a main phase with an empty stack is
    /// played without a search.
    pub skip_pass: bool,
    /// The share of the base policy's answer in the tree's prior at the
    /// seat's own points, in Q16 (`0` is off).
    pub base_prior_own: u32,
    /// The same share at an opponent's points, in Q16.
    pub base_prior_opp: u32,
    /// Where a leaf's stack has to be before it is scored
    /// ([`Config::leaf_settle`]), at most [`SearchCaps::settle_turns_max`]
    /// turns.
    pub leaf_settle: Settle,
}

impl SearchSettings {
    /// The defaults, read from the key table's defaults
    /// ([`Settings::DEFAULT`]), so a library default that moves moves here.
    pub fn defaults() -> Self {
        Self::of(&Settings::DEFAULT)
    }

    /// `s`'s search keys and its evaluator's two prior shares.
    fn of(s: &Settings) -> Self {
        let c = s.config;
        Self {
            strategy: match s.strategy {
                keys::Strategy::Tree => Strategy::Tree,
                keys::Strategy::Flat => Strategy::Flat,
            },
            walk: match s.walk {
                keys::Walk::Hbot => Walk::Hbot,
                keys::Walk::Heuristic => Walk::Heuristic,
            },
            sims: c.sims,
            worlds: c.worlds,
            max_steps: c.walk_cap,
            limit: c.candidates,
            cpuct: c.cpuct,
            tt: c.tt,
            edge_state: c.edge_state,
            opponent_nodes: c.opponent_nodes,
            opponent_limit: c.opponent_limit,
            skip_pass: c.skip_pass,
            base_prior_own: s.eval.prior_base(),
            base_prior_opp: s.eval.prior_base_opp(),
            leaf_settle: c.leaf_settle,
        }
    }

    /// Whether the seat walks, and answers its base, with `hbot` and the
    /// program's card facts: the tree with [`Walk::Hbot`].
    pub fn hbot(&self) -> bool {
        self.strategy == Strategy::Tree && self.walk == Walk::Hbot
    }

    /// The settings as a [`Config`] a searcher reads. A `Config` field these
    /// settings do not name keeps its default ([`Config::DEFAULT`]).
    pub fn config(&self) -> Config {
        let mut c = Config::DEFAULT;
        c.sims = self.sims;
        c.worlds = self.worlds;
        c.walk_cap = self.max_steps;
        c.candidates = self.limit;
        c.cpuct = self.cpuct;
        c.tt = self.tt;
        c.edge_state = self.edge_state;
        c.opponent_nodes = self.opponent_nodes;
        c.opponent_limit = self.opponent_limit;
        c.skip_pass = self.skip_pass;
        c.leaf_settle = self.leaf_settle;
        // The node cache is off, and `world_seeds` is not copied: the seat
        // builds a new searcher at each decision and the cache's pool is about
        // 56 MB, so a hosted seat with `worlds > 0` runs without it.
        c.node_cache = 0;
        c
    }

    /// The evaluator a searcher scores with: the default spec with the two
    /// base-policy prior shares set.
    pub fn eval(&self) -> Evaluator {
        let mut spec = Spec::DEFAULT;
        spec.set_prior_base(Some(self.base_prior_own), Some(self.base_prior_opp));
        spec.resolve()
    }
}

impl Default for SearchSettings {
    fn default() -> Self {
        Self::defaults()
    }
}

/// What one table's search may ask for, and spend over the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchCaps {
    /// Simulations one searched decision may run.
    pub sims_max: u32,
    /// Decisions one simulation's walk may answer.
    pub steps_max: u32,
    /// Candidates one root may be scored on.
    pub limit_max: u8,
    /// Simulations one seat may run in one game; the base policy answers
    /// the seat's decisions after them.
    pub game_sims: u64,
    /// Turn boundaries a `leaf_settle = "turns:N"` may cross: its cost grows
    /// with N.
    pub settle_turns_max: u8,
}

impl SearchCaps {
    /// 64 simulations, a 256-decision walk, six candidates, and 200,000
    /// simulations per game (D-SVC-3), and a settle of at most two turns.
    pub const DEFAULT: Self = Self {
        sims_max: 64,
        steps_max: 256,
        limit_max: MAX_CANDIDATES as u8,
        game_sims: 200_000,
        settle_turns_max: 2,
    };
}

impl Default for SearchCaps {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// The keys a hosted seat builds: the run file's, less its leaf and the knobs
/// a table never needed (`leaf_weights`, `stop_early`, `diverge_siblings`,
/// `widen_visits`, refused by name), and never a key that holds a path
/// (`net`, `signals`, `prior`). Every reserved key of the table is read, as
/// in the run file.
const BUILT: [&str; 15] = [
    "strategy",
    "walk",
    "sims",
    "worlds",
    "max_steps",
    "limit",
    "cpuct",
    "tt",
    "edge_state",
    "opponent_nodes",
    "opponent_limit",
    "skip_pass",
    "leaf_settle",
    "base_prior_own",
    "base_prior_opp",
];

/// Built in the run file and held at their defaults here.
const HELD: [&str; 2] = ["payment_plans", "prior_top_k"];

/// A value above this server's cap, named before its range is checked.
fn capped(key: &str, v: &Value, caps: &SearchCaps) -> Result<(), String> {
    let top = match key {
        "sims" => caps.sims_max,
        "max_steps" => caps.steps_max,
        "limit" => u32::from(caps.limit_max.min(MAX_CANDIDATES as u8)),
        _ => return Ok(()),
    };
    match *v {
        Value::Int(n) if n > i64::from(top) => {
            Err(format!("{key} {n} is above this server's {top}"))
        }
        Value::Int(0) if key == "limit" => Err(format!("`limit` is 1..={top}")),
        _ => Ok(()),
    }
}

/// The section a key is read from, looked up in the key table.
fn section_of(key: &str) -> Section {
    [Section::Search, Section::Eval, Section::Seat]
        .into_iter()
        .find(|&s| keys::key(s, key).is_some())
        .unwrap_or(Section::Search)
}

/// `key=got` written into `s` through the one key table
/// ([`gx_search::seat::keys`]), or why not.
fn put(s: &mut Settings, key: &str, got: &str, caps: &SearchCaps) -> Result<(), String> {
    let v = Value::of_text(got);
    capped(key, &v, caps)?;
    // The key's section is looked up in the table: `lists` is the seat's,
    // the base prior shares are the evaluator's.
    let section = section_of(key);
    let read = keys::key(section, key).is_some_and(|k| {
        k.state == State::Reserved || BUILT.contains(&key) || HELD.contains(&key) || key == "lists"
    });
    if !read {
        return Err(format!("`{key}` is not a search key"));
    }
    let mut t = *s;
    keys::set(&mut t, section, key, &v)?;
    if HELD.contains(&key) && t != *s {
        return Err(if key == "prior_top_k" {
            "`prior_top_k` is not settable on a hosted search seat; only 0".into()
        } else {
            format!(
                "`{key}` = {v} is not built yet; only 1 is accepted (runs/README.md, \"Search settings\")"
            )
        });
    }
    if let (true, Settle::Turns(n)) = (key == "leaf_settle", t.config.leaf_settle)
        && n > caps.settle_turns_max
    {
        return Err(format!(
            "leaf_settle turns:{n} is above this server's turns:{}",
            caps.settle_turns_max
        ));
    }
    *s = t;
    Ok(())
}

/// `text` (`search` or `search[k=v;k=v]`) as checked settings, or why not:
/// an unknown key, a value outside its range, or a value above `caps`.
pub fn parse(text: &str, caps: &SearchCaps) -> Result<SearchSettings, String> {
    if text == "search" {
        return Ok(SearchSettings::defaults());
    }
    let body = text
        .strip_prefix("search[")
        .and_then(|r| r.strip_suffix(']'))
        .ok_or_else(|| format!("{text:?}: a search seat is `search` or `search[key=value;...]`"))?;
    let mut s = Settings::DEFAULT;
    for part in body.split(';').filter(|p| !p.is_empty()) {
        let (key, got) = part
            .split_once('=')
            .ok_or_else(|| format!("`{part}` is a key=value"))?;
        put(&mut s, key, got, caps)?;
    }
    Ok(SearchSettings::of(&s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opponent_keys_reach_the_config() {
        let caps = SearchCaps::DEFAULT;
        let s = parse("search[opponent_nodes=false;opponent_limit=2]", &caps).unwrap();
        let c = s.config();
        assert_eq!((c.opponent_nodes, c.opponent_limit), (false, 2));
        let plain = Config {
            node_cache: 0,
            ..Config::DEFAULT
        };
        assert_eq!(parse("search", &caps).unwrap().config(), plain);
        let s = parse("search[skip_pass=true]", &caps).unwrap();
        assert!(s.config().skip_pass);
        assert!(parse("search[skip_pass=1]", &caps).is_err());
        assert!(parse("search[opponent_limit=0]", &caps).is_err());
        assert!(parse("search[opponent_limit=7]", &caps).is_err());
        assert!(parse("search[opponent_nodes=maybe]", &caps).is_err());
    }

    /// D26 on the hosted seat: the tree walks with `hbot` unless told
    /// otherwise, `walk = "heuristic"` names the earlier walk, and the key
    /// changes no `Config` field.
    #[test]
    fn the_tree_walks_with_hbot_unless_told_otherwise() {
        let caps = SearchCaps::DEFAULT;
        let d = parse("search", &caps).unwrap();
        assert_eq!((d.walk, d.hbot()), (Walk::Hbot, true));
        assert_eq!(parse("search[walk=hbot]", &caps).unwrap(), d);
        let h = parse("search[walk=heuristic]", &caps).unwrap();
        assert_eq!((h.walk, h.hbot()), (Walk::Heuristic, false));
        assert_eq!(h.config(), d.config());
        assert!(!parse("search[strategy=flat]", &caps).unwrap().hbot());
        assert!(parse("search[walk=random]", &caps).is_err());
    }

    /// C03: the hosted keys read through the one key table: `lists = exact`
    /// is the seat's one key, `inferred` is reserved, and a run-file key the
    /// hosted seat does not take is refused by name.
    #[test]
    fn hosted_keys_read_through_the_key_table() {
        let caps = SearchCaps::DEFAULT;
        assert_eq!(
            parse("search[lists=exact]", &caps),
            Ok(SearchSettings::defaults())
        );
        let e = parse("search[lists=inferred]", &caps).unwrap_err();
        assert!(e.contains("not built yet"), "{e}");
        for key in ["widen_visits=16", "preset=fast"] {
            let e = parse(&format!("search[{key}]"), &caps).unwrap_err();
            assert!(e.contains("is not a search key"), "{key}: {e}");
        }
        assert!(parse("search[payment_plans=2]", &caps).is_err());
        assert!(parse("search[payment_plans=0]", &caps).is_ok());
    }

    /// The base prior shares and the settle read through the key table, reach
    /// the evaluator and the config, and take the library's defaults.
    #[test]
    fn the_prior_and_settle_keys_reach_the_search() {
        let caps = SearchCaps::DEFAULT;
        let d = parse("search", &caps).unwrap();
        assert_eq!(d.eval().prior_base(), Spec::DEFAULT.prior_base());
        assert_eq!(d.leaf_settle, Config::DEFAULT.leaf_settle);
        let s = parse(
            "search[base_prior_own=0.7;base_prior_opp=0.25;leaf_settle=turns:2]",
            &caps,
        )
        .unwrap();
        assert_eq!(s.base_prior_own, (0.7_f64 * 65_536.0).round() as u32);
        assert_eq!(s.base_prior_opp, 16_384);
        assert_eq!(
            (s.eval().prior_base(), s.eval().prior_base_opp()),
            (s.base_prior_own, 16_384)
        );
        assert_eq!(s.config().leaf_settle, Settle::Turns(2));
        assert_eq!(s.config().node_cache, 0);
        assert_eq!(
            parse("search[leaf_settle=turn]", &caps)
                .unwrap()
                .leaf_settle,
            Settle::Turn
        );
        // Only the shares and the settle differ from the defaults.
        assert_eq!(
            SearchSettings {
                base_prior_own: 0,
                ..s
            }
            .base_prior_own,
            0
        );
    }

    /// An out-of-range share, a settle above the cap and a key that holds a
    /// path are refused by name.
    #[test]
    fn prior_settle_and_path_keys_are_refused_by_name() {
        let caps = SearchCaps::DEFAULT;
        let e = parse("search[base_prior_own=1.5]", &caps).unwrap_err();
        assert!(e.contains("base_prior_own"), "{e}");
        let e = parse("search[base_prior_opp=-0.1]", &caps).unwrap_err();
        assert!(e.contains("base_prior_opp"), "{e}");
        let e = parse("search[leaf_settle=turns:3]", &caps).unwrap_err();
        assert!(e.contains("leaf_settle") && e.contains("turns:2"), "{e}");
        let wide = SearchCaps {
            settle_turns_max: 3,
            ..caps
        };
        assert!(parse("search[leaf_settle=turns:3]", &wide).is_ok());
        for key in ["net=x", "signals=life", "prior=net", "weights=1.2"] {
            let e = parse(&format!("search[{key}]"), &caps).unwrap_err();
            assert!(e.contains("is not a search key"), "{key}: {e}");
        }
    }
}
