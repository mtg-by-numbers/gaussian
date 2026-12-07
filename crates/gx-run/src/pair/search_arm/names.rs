//! The search arm names: the grammar of `search-flat`, `search-tree` and their
//! suffixes and key blocks, parsed into a [`Named`] arm: its [`Kind`],
//! [`Config`], [`Walk`], evaluator [`Spec`] and label (the module doc of
//! `search_arm` lists the forms).

use gx_search::eval::Spec;
use gx_search::seat::keys::{self, Section, Settings, Value};
use gx_search::sim::leaf::Weights;
use gx_search::sim::{Config, Leaf, Settle};

use super::{FORMS, Kind, WALK_CAP, Walk};

/// A search arm as its name asks for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    pub kind: Kind,
    pub cfg: Config,
    pub walk: Walk,
    /// The evaluator a `leaf=mix` block writes (`[seat.eval]`), else the
    /// default.
    pub eval: Spec,
    /// The name a result is compared by: the name as written when its block
    /// writes no `[seat.eval]` key, else the block's other parts as written
    /// and then the evaluator's label parts (`leaf=mix`, `eval=<hash>`,
    /// `net=<digest>`, `keys::eval_label`), so a net is named by its digest,
    /// never its path.
    pub label: String,
}

/// The settings a search arm name asks for: `None` when it is not a `search-`
/// name, `Some(Err)` when it is one in no accepted form.
#[cfg(test)]
pub fn config(name: &str) -> Option<Result<(Kind, Config), String>> {
    spec(name).map(|r| r.map(|(kind, cfg, _)| (kind, cfg)))
}

/// [`config`] and the walk policy (`-hbot`) the name asks for; its evaluator
/// and label are [`named`]'s.
pub fn spec(name: &str) -> Option<Result<(Kind, Config, Walk), String>> {
    named(name).map(|r| r.map(|n| (n.kind, n.cfg, n.walk)))
}

/// The arm `name` asks for: `None` when it is not a `search-` name,
/// `Some(Err)` when it is one in no accepted form or its block is refused.
pub fn named(name: &str) -> Option<Result<Named, String>> {
    let rest = name.strip_prefix("search-")?;
    let bad = || format!("no search arm called {name:?}; the accepted forms are {FORMS}");
    let (rest, block) = match rest.split_once('[') {
        Some((r, b)) => match b.strip_suffix(']') {
            Some(b) => (r, Some(b)),
            None => return Some(Err(bad())),
        },
        None => (rest, None),
    };
    let (kind, n) = if let Some(n) = rest.strip_prefix("flat") {
        (Kind::Flat, n.to_owned())
    } else if let Some(n) = rest.strip_prefix("tree") {
        (Kind::Tree, n.to_owned())
    } else if let Some(n) = rest.strip_prefix("fast") {
        (Kind::Tree, format!("-25{n}"))
    } else {
        return Some(Err(bad()));
    };
    let arm = parse(kind, &n).ok_or_else(bad);
    let head = &name[..name.len() - block.map_or(0, |b| b.len() + 2)];
    Some(arm.and_then(|(kind, cfg, walk)| {
        let plain = Named {
            kind,
            cfg,
            walk,
            eval: Spec::DEFAULT,
            label: name.to_owned(),
        };
        match block {
            Some(b) => keyed(plain, head, b).map_err(|m| format!("{name:?}: {m}")),
            None => Ok(plain),
        }
    }))
}

/// The keys of `block` written over an arm's settings through the key table:
/// the run file's `[seat.search]` keys, the seat's `preset` and `lists`, and
/// the `[seat.eval]` keys, checked together (`keys::check`).
fn keyed(arm: Named, head: &str, block: &str) -> Result<Named, String> {
    let hbot = |w| {
        if w == Walk::Hbot {
            keys::Walk::Hbot
        } else {
            keys::Walk::Heuristic
        }
    };
    let mut s = Settings {
        strategy: if arm.kind == Kind::Flat {
            keys::Strategy::Flat
        } else {
            keys::Strategy::Tree
        },
        walk: hbot(arm.walk),
        config: arm.cfg,
        ..Settings::DEFAULT
    };
    let (mut other, mut evals) = (Vec::new(), false);
    for part in block.split(';').filter(|p| !p.is_empty()) {
        let (k, v) = part
            .split_once('=')
            .ok_or_else(|| format!("`{part}` is a key=value"))?;
        if k == "strategy" || (k == "walk" && arm.kind == Kind::Flat) {
            return Err(format!("`{k}` is the arm's name's, not its block's"));
        }
        let section = [Section::Search, Section::Seat, Section::Eval]
            .into_iter()
            .find(|&sec| keys::key(sec, k).is_some())
            .ok_or_else(|| format!("`{k}` is not a search key"))?;
        keys::set(&mut s, section, k, &Value::of_text(v))?;
        if section == Section::Eval {
            evals = true;
        } else {
            other.push(part);
        }
    }
    keys::check(&s).map_err(|(k, m)| format!("`{k}`: {m}"))?;
    let walk = if s.walk == keys::Walk::Hbot {
        Walk::Hbot
    } else {
        Walk::Heuristic
    };
    let label = if evals {
        let eval = keys::eval_label(&s);
        let parts: Vec<&str> = other
            .into_iter()
            .chain(eval.iter().map(String::as_str))
            .collect();
        if parts.is_empty() {
            head.to_owned()
        } else {
            format!("{head}[{}]", parts.join(";"))
        }
    } else {
        arm.label
    };
    Ok(Named {
        kind: arm.kind,
        cfg: s.config,
        walk,
        eval: s.eval,
        label,
    })
}

/// `name` with the harness's `--defaults` keys first in its block, for a
/// `search-` arm; any other arm as it is.
pub fn with_defaults(name: &str, defaults: Option<&str>) -> String {
    match defaults.filter(|_| name.starts_with("search-")) {
        Some(d) => match name.split_once('[') {
            Some((head, own)) => format!("{head}[{d};{own}"),
            None => format!("{name}[{d}]"),
        },
        None => name.to_owned(),
    }
}

/// A count of digits only (`u32::from_str` also takes a `+`).
fn digits(s: &str) -> Option<u32> {
    s.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| s.parse().ok())
        .flatten()
}

/// The number `s` spells when it lies in `lo..=hi`.
fn within(s: &str, lo: u32, hi: u32) -> Option<u32> {
    digits(s).filter(|n| (lo..=hi).contains(n))
}

/// A leaf weight row, `<life>.<hand>.<permanents>.<stats>.<commander>` (LEAF-1)
/// and optionally `.<stack>` (LEAF-3; 0 when left out): counts of digits, each
/// at most 99. The commander weight is written unsigned and applied negative,
/// as the formula subtracts it.
fn weights(s: &str) -> Option<Weights> {
    let mut it = s.split('.');
    let mut next = || -> Option<i16> {
        let n = digits(it.next()?)?;
        i16::try_from(n).ok().filter(|&n| n <= 99)
    };
    let w = Weights {
        life: next()?,
        hand: next()?,
        permanents: next()?,
        stats: next()?,
        commander: -next()?,
        stack: 0,
        mana: 0,
    };
    match it.next() {
        None => Some(w),
        Some(t) => {
            let stack = i16::try_from(digits(t)?).ok().filter(|&n| n <= 99)?;
            it.next().is_none().then_some(Weights { stack, ..w })
        }
    }
}

/// One tree option token: its rank in the grammar, `Some(None)` when `t` is
/// not a tree option (it is the simulations), `None` when it is malformed.
fn tree_option(t: &str, cfg: &mut Config, walk: &mut Walk) -> Option<Option<u8>> {
    let r = match t {
        "tt" => {
            cfg.tt = true;
            1
        }
        "skip" => {
            cfg.skip_pass = true;
            2
        }
        _ if t.starts_with("opp") => {
            let n = u8::try_from(digits(&t[3..])?).ok()?;
            match n {
                0 => cfg.opponent_nodes = false,
                1..=6 => cfg.opponent_limit = n,
                _ => return None,
            }
            3
        }
        _ if t.starts_with("pay") => {
            cfg.payment_plans = u8::try_from(within(&t[3..], 1, 3)?).ok()?;
            4
        }
        "leaf1" => {
            cfg.leaf = Leaf::Played;
            5
        }
        "wseed" => {
            cfg.world_seeds = true;
            9
        }
        _ if t.starts_with('w') => {
            cfg.leaf = Leaf::Weighted(weights(&t[1..])?);
            5
        }
        "settle" | "nosettle" => {
            cfg.leaf_settle = if t == "settle" {
                Settle::Stack
            } else {
                Settle::None
            };
            6
        }
        _ if t.starts_with("turns") => {
            cfg.leaf_settle = Settle::Turns(u8::try_from(within(&t[5..], 1, 8)?).ok()?);
            6
        }
        "hbot" | "heuristic" => {
            *walk = if t == "hbot" {
                Walk::Hbot
            } else {
                Walk::Heuristic
            };
            7
        }
        _ if t.starts_with("held") => {
            cfg.worlds = within(&t[4..], 1, 64)?;
            8
        }
        _ if t.starts_with("resume") => {
            cfg.node_cache = u16::try_from(within(&t[6..], 1, 256)?).ok()?;
            10
        }
        _ => return Some(None),
    };
    Some(Some(r))
}

/// The settings behind `rest`, what follows `flat` or `tree`: `-<sims>`, then
/// on the tree `-tt`, `-skip`, `-opp<N>`, `-pay<N>`, `-leaf1` or `-w<row>`, `-settle`, `-hbot`, each at
/// most once and in that order. `-tt` before `-<sims>` is the one alias.
fn parse(kind: Kind, rest: &str) -> Option<(Kind, Config, Walk)> {
    let mut cfg = Config::DEFAULT;
    let mut walk = if kind == Kind::Tree {
        Walk::Hbot
    } else {
        Walk::Heuristic
    };
    let mut toks = rest.split('-');
    if toks.next() != Some("") {
        return None;
    }
    // The tree's options rank in the order the grammar fixes; a token must rank
    // above the one before it.
    let mut rank = 0u8;
    let mut sims = false;
    for t in toks {
        let r = match if kind == Kind::Tree {
            tree_option(t, &mut cfg, &mut walk)?
        } else {
            None
        } {
            Some(r) => r,
            None => {
                // The simulations: first, or right after an aliased `-tt`.
                let n = digits(t).filter(|&n| n > 0)?;
                if sims || rank > 1 {
                    return None;
                }
                sims = true;
                cfg.sims = n;
                cfg.walk_cap = WALK_CAP;
                continue;
            }
        };
        if r <= rank {
            return None;
        }
        rank = r;
    }
    // Resume replays nothing only under held worlds and world seeds.
    if cfg.node_cache > 0 && (cfg.worlds == 0 || !cfg.world_seeds) {
        return None;
    }
    Some((kind, cfg, walk))
}
