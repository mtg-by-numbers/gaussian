//! `gx-server::search_settings`: a hosted search seat's settings, read from
//! its seat kind and checked against the table's caps.
//!
//! A table seats a search seat by kind: `search` for the defaults, or
//! `search[k=v;k=v]`, each key read through the one key table every driver
//! reads ([`gx_search::seat::keys`], "Search settings" in `runs/README.md`),
//! with its ranges: `strategy` (`tree` or `flat`), `walk` (`hbot` or
//! `heuristic`, [`Walk`]), `sims`, `worlds`,
//! `max_steps`, `limit`, `cpuct`, `tt`, `edge_state`, `opponent_nodes`,
//! `opponent_limit`, `skip_pass`, and the seat's `lists` (`exact` only). A key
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

use gx_search::seat::keys::{self, Section, Settings, State, Value};
use gx_search::sim::{Config, MAX_CANDIDATES};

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
}

impl SearchSettings {
    /// The defaults: [`Config::DEFAULT`]'s values and the tree strategy.
    pub const DEFAULT: Self = Self {
        strategy: Strategy::Tree,
        walk: Walk::Hbot,
        sims: Config::DEFAULT.sims,
        worlds: Config::DEFAULT.worlds,
        max_steps: Config::DEFAULT.walk_cap,
        limit: Config::DEFAULT.candidates,
        cpuct: Config::DEFAULT.cpuct,
        tt: Config::DEFAULT.tt,
        edge_state: Config::DEFAULT.edge_state,
        opponent_nodes: Config::DEFAULT.opponent_nodes,
        opponent_limit: Config::DEFAULT.opponent_limit,
        skip_pass: Config::DEFAULT.skip_pass,
    };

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
        c
    }
}

impl Default for SearchSettings {
    fn default() -> Self {
        Self::DEFAULT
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
}

impl SearchCaps {
    /// 64 simulations, a 256-decision walk, six candidates, and 200,000
    /// simulations per game (D-SVC-3).
    pub const DEFAULT: Self = Self {
        sims_max: 64,
        steps_max: 256,
        limit_max: MAX_CANDIDATES as u8,
        game_sims: 200_000,
    };
}

impl Default for SearchCaps {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// The keys a hosted seat builds: the run file's, less its leaf and the knobs
/// a table never needed (`leaf_settle`, `leaf_weights`,
/// `stop_early`, `diverge_siblings`, `widen_visits`, refused by name). Every
/// reserved key of the table is read, as in the run file.
const BUILT: [&str; 12] = [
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

/// `key=got` written into `s` through the one key table
/// ([`gx_search::seat::keys`]), or why not.
fn put(s: &mut Settings, key: &str, got: &str, caps: &SearchCaps) -> Result<(), String> {
    let v = Value::of_text(got);
    capped(key, &v, caps)?;
    // `lists` (what the seat knows of the opponents' lists) is the one seat key.
    let section = if key == "lists" {
        Section::Seat
    } else {
        Section::Search
    };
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
    *s = t;
    Ok(())
}

/// `text` (`search` or `search[k=v;k=v]`) as checked settings, or why not:
/// an unknown key, a value outside its range, or a value above `caps`.
pub fn parse(text: &str, caps: &SearchCaps) -> Result<SearchSettings, String> {
    if text == "search" {
        return Ok(SearchSettings::DEFAULT);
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
    let c = s.config;
    Ok(SearchSettings {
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
    })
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
        assert_eq!(parse("search", &caps).unwrap().config(), Config::DEFAULT);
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
            Ok(SearchSettings::DEFAULT)
        );
        let e = parse("search[lists=inferred]", &caps).unwrap_err();
        assert!(e.contains("not built yet"), "{e}");
        for key in ["leaf_settle=none", "widen_visits=16", "preset=fast"] {
            let e = parse(&format!("search[{key}]"), &caps).unwrap_err();
            assert!(e.contains("is not a search key"), "{key}: {e}");
        }
        assert!(parse("search[payment_plans=2]", &caps).is_err());
        assert!(parse("search[payment_plans=0]", &caps).is_ok());
    }
}
