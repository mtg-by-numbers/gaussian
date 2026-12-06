//! `gx-server::search_settings`: a hosted search seat's settings, read from
//! its seat kind and checked against the table's caps.
//!
//! A table seats a search seat by kind: `search` for the defaults, or
//! `search[k=v;k=v]` with the run file's `[seat.search]` keys and ranges
//! (`crates/gx-bench/examples/play/search.rs`, "Search settings" in
//! `runs/README.md`): `strategy` (`tree` or `flat`), `walk` (`hbot` or
//! `heuristic`, [`Walk`]), `sims`, `worlds`,
//! `max_steps`, `limit`, `cpuct`, `tt`, `edge_state`, `opponent_nodes`,
//! `opponent_limit`, `skip_pass`. `cpuct` is read as a decimal and converted
//! to the Q16 `u32` the tree reads, as that file does with
//! [`gx_search::tree::node::ONE`]. A key whose feature is not built yet is
//! reserved, as it is there: it is read, and any value but its default is
//! refused, so a table never asks for something it does not get.
//!
//! The server's caps bound what a table may ask for ([`SearchCaps`]): a
//! value above one is refused by name (`sims 128 is above this server's
//! 64`), so one search can never spend a table's time. The total
//! simulations of one game are capped too, and the seat answers with its
//! base policy once they are spent (`bot::SearchSeat`).
//!
//! Design: [18-production-service.md](../../../docs/hld/18-production-service.md),
//! [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md).

use gx_search::sim::{Config, MAX_CANDIDATES};
use gx_search::tree::node::ONE;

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

/// A reserved key at a value other than its default: `(key, value, default)`.
fn reserved<T: PartialEq + core::fmt::Display>(
    key: &str,
    got: T,
    default: T,
) -> Result<(), String> {
    if got == default {
        return Ok(());
    }
    Err(format!(
        "`{key}` = {got} is not built yet; only {default} is accepted (runs/README.md, \"Search settings\")"
    ))
}

/// A decimal number of a key.
fn number<T: core::str::FromStr>(key: &str, got: &str) -> Result<T, String> {
    got.parse()
        .map_err(|_| format!("`{key}` = {got:?} is not a number"))
}

/// The integer of a key.
fn integer(key: &str, got: &str) -> Result<u32, String> {
    got.parse()
        .map_err(|_| format!("`{key}` = {got:?} is not an integer from 0 to {}", u32::MAX))
}

/// The boolean of a key.
fn boolean(key: &str, got: &str) -> Result<bool, String> {
    match got {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(format!("`{key}` = {got:?} is true or false")),
    }
}

/// `text` (`search` or `search[k=v;k=v]`) as checked settings, or why not:
/// an unknown key, a value outside its range, or a value above `caps`.
/// The tree's on/off and narrowing knobs (`tt`, `edge_state`,
/// `opponent_nodes`, `opponent_limit`, `skip_pass`) and its walk (`walk`):
/// `true` when `key` is one and its value was taken, `false` for any other key.
fn knob(s: &mut SearchSettings, key: &str, got: &str) -> Result<bool, String> {
    match key {
        "walk" => {
            s.walk = match got {
                "hbot" => Walk::Hbot,
                "heuristic" => Walk::Heuristic,
                _ => return Err(format!("`walk` = {got:?} is hbot or heuristic")),
            };
        }
        "tt" => s.tt = boolean(key, got)?,
        "edge_state" => s.edge_state = boolean(key, got)?,
        "skip_pass" => s.skip_pass = boolean(key, got)?,
        "opponent_nodes" => s.opponent_nodes = boolean(key, got)?,
        "opponent_limit" => {
            let v = integer(key, got)?;
            let top = u32::from(MAX_CANDIDATES as u8);
            if !(1..=top).contains(&v) {
                return Err(format!("`opponent_limit` is 1..={top}"));
            }
            s.opponent_limit = v as u8;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

pub fn parse(text: &str, caps: &SearchCaps) -> Result<SearchSettings, String> {
    if text == "search" {
        return Ok(SearchSettings::DEFAULT);
    }
    let Some(rest) = text.strip_prefix("search[") else {
        return Err(format!(
            "{text:?}: a search seat is `search` or `search[key=value;...]`"
        ));
    };
    let Some(body) = rest.strip_suffix(']') else {
        return Err(format!(
            "{text:?}: a search seat is `search` or `search[key=value;...]`"
        ));
    };
    let mut s = SearchSettings::DEFAULT;
    for part in body.split(';').filter(|p| !p.is_empty()) {
        let (key, got) = part
            .split_once('=')
            .ok_or_else(|| format!("`{part}` is a key=value"))?;
        if knob(&mut s, key, got)? {
            continue;
        }
        match key {
            "strategy" => {
                s.strategy = match got {
                    "tree" => Strategy::Tree,
                    "flat" => Strategy::Flat,
                    _ => return Err(format!("`strategy` = {got:?} is tree or flat")),
                };
            }
            "sims" => {
                let v = integer(key, got)?;
                if v == 0 {
                    return Err("`sims` is at least 1".into());
                }
                if v > caps.sims_max {
                    return Err(format!("sims {v} is above this server's {}", caps.sims_max));
                }
                s.sims = v;
            }
            "worlds" => s.worlds = integer(key, got)?,
            "max_steps" => {
                let v = integer(key, got)?;
                if v == 0 {
                    return Err("`max_steps` is at least 1".into());
                }
                if v > caps.steps_max {
                    return Err(format!(
                        "max_steps {v} is above this server's {}",
                        caps.steps_max
                    ));
                }
                s.max_steps = v;
            }
            "limit" => {
                let v = integer(key, got)?;
                let top = u32::from(caps.limit_max.min(MAX_CANDIDATES as u8));
                if v > top {
                    return Err(format!("limit {v} is above this server's {top}"));
                }
                if v == 0 {
                    return Err(format!("`limit` is 1..={top}"));
                }
                s.limit = u8::try_from(v).map_err(|_| format!("`limit` is 1..={top}"))?;
            }
            "cpuct" => {
                let c: f64 = number(key, got)?;
                if !(c.is_finite() && c > 0.0 && c <= 1000.0) {
                    return Err("`cpuct` is above 0 and at most 1000".into());
                }
                s.cpuct = (c * ONE as f64).round().max(1.0) as u32;
            }
            // Reserved, as in the run file: read, and refused unless at the
            // default.
            "fpu" => reserved(key, number::<f64>(key, got)?, 0.0)?,
            "payment_plans" => reserved(key, integer(key, got)?.max(1), 1)?,
            "rollout_random" => reserved(key, boolean(key, got)?, false)?,
            "dedupe_rollouts" => reserved(key, boolean(key, got)?, false)?,
            "node_cache" => reserved(key, integer(key, got)?, 0)?,
            "tt_entries" => reserved(key, integer(key, got)?, 4096)?,
            "name_keys" => reserved(key, boolean(key, got)?, false)?,
            "noise" => reserved(key, boolean(key, got)?, false)?,
            "temp" => reserved(key, number::<f64>(key, got)?, 0.0)?,
            "prior_top_k" => {
                if integer(key, got)? != 0 {
                    return Err(
                        "`prior_top_k` is not settable on a hosted search seat; only 0".into(),
                    );
                }
            }
            // The run file reads 1 as "unset" and compares the rest to 0.
            "discount" => {
                let d: f64 = number(key, got)?;
                if d != 1.0 {
                    reserved(key, d, 0.0)?;
                }
            }
            "max_n" => reserved(key, boolean(key, got)?, true)?,
            _ => return Err(format!("`{key}` is not a search key")),
        }
    }
    Ok(s)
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
}
