//! `pair`'s rule settings: every setting of the sequential read, one row
//! each, and the settings they resolve to (the default-move rule's design,
//! chunks R1 and R1b).
//!
//! A row names its key, the flag that gives it, whether it is built or
//! reserved ([`State`], as in `gx_search::seat::keys`), its default as the
//! docs write it, and its setter (type and range included). A setting is
//! given either as its flag (`--seq-alpha 0.03`) or as its key in a `[rule]`
//! table (`--rule FILE`, `alpha = 0.03`), through the same setter, so a key
//! means the same both ways. A setting given both ways is refused: a run's
//! settings have one source. An unknown key is refused by name, and a
//! reserved key is read, its default accepted and any other value refused
//! with "not built yet", never ignored.
//!
//! `--rule-read NAME` layers the sub-table `[rule.NAME]` over the keys of
//! `[rule]` itself, so one file holds every read of a stage; the other
//! sub-tables are other reads and are not read.
//!
//! Design: [docs/eval/README.md](../../../../../docs/eval/README.md#the-rule-table).

use gx_search::seat::keys::{State, Value};

use super::{Bounds, Flags};

use State::{Built, Reserved};

/// The settings as given, by flag and by a `[rule]` table.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Given {
    flags: Flags,
    /// The keys given by flag, one bit per row of [`KEYS`].
    by_flag: u32,
    /// `--rule FILE` and `--rule-read NAME`.
    file: Option<String>,
    read: Option<String>,
}

type Setter = fn(&mut Flags, &str, &Value) -> Result<(), String>;

/// One setting.
pub struct Key {
    /// Its key in a `[rule]` table.
    pub name: &'static str,
    /// Its flag: `--seq-` and the key with `-` for `_`, but for `delta`
    /// (`--seq`, which turns the read on), `tried` and `stall_policy`, which
    /// are not settings of the read alone.
    pub flag: &'static str,
    pub state: State,
    /// The default, as the docs write it.
    pub default: &'static str,
    /// What it sets, one line (the usage text).
    pub meaning: &'static str,
    set: Setter,
}

/// Every setting, in the order the docs list them.
#[rustfmt::skip]
pub const KEYS: &[Key] = &[
    Key { name: "delta", flag: "--seq", state: Built, default: "none", meaning: "the gain over the null the read tests for; no read without it", set: |g, k, v| { g.delta = Some(within(k, v, 0.0, 0.75)?); Ok(()) } },
    Key { name: "tried", flag: "--tried", state: Built, default: "1", meaning: "arms tried in the family; the accept side reads alpha / tried", set: |g, k, v| { g.tried = Some(count(k, v)? as u32); Ok(()) } },
    Key { name: "alpha", flag: "--seq-alpha", state: Built, default: "0.05", meaning: "the false-accept rate, before the division by tried", set: |g, k, v| { g.alpha = Some(within(k, v, 0.0, 1.0)?); Ok(()) } },
    Key { name: "beta", flag: "--seq-beta", state: Built, default: "0.05", meaning: "the false-reject rate", set: |g, k, v| { g.beta = Some(within(k, v, 0.0, 1.0)?); Ok(()) } },
    Key { name: "start", flag: "--seq-start", state: Built, default: "10", meaning: "the first block a verdict is read at", set: |g, k, v| { g.start = Some(count(k, v)?); Ok(()) } },
    Key { name: "cap", flag: "--seq-cap", state: Built, default: "none", meaning: "the most blocks read; none reads the seed range", set: |g, k, v| { g.cap = Some(count(k, v)?); Ok(()) } },
    Key { name: "bounds", flag: "--seq-bounds", state: Built, default: "\"wald\"", meaning: "\"wald\" (flat) or \"trunc\" (accept_at before the cap, cut_at on it)", set: |g, k, v| { g.bounds = Some(word(k, v, &["wald", "trunc"])?.to_owned()); Ok(()) } },
    Key { name: "accept_at", flag: "--seq-accept-at", state: Built, default: "none", meaning: "trunc: the fitted accept bound before the cap", set: |g, k, v| { g.accept = Some(number(k, v)?); Ok(()) } },
    Key { name: "cut_at", flag: "--seq-cut-at", state: Built, default: "none", meaning: "trunc: on the cap's block, accept iff the ratio is above it", set: |g, k, v| { g.cut = Some(number(k, v)?); Ok(()) } },
    Key { name: "statistic", flag: "--seq-statistic", state: Reserved, default: "\"win\"", meaning: "what the read decides on: \"win\" (win share) or \"place\"", set: |_, k, v| reserved(k, v, word(k, v, &["win", "place"])? == "win", "\"win\"") },
    Key { name: "null", flag: "--seq-null", state: Reserved, default: "0.25", meaning: "the statistic's null", set: |_, k, v| reserved(k, v, number(k, v)? == 0.25, "0.25") },
    Key { name: "place_win_margin", flag: "--seq-place-win-margin", state: Reserved, default: "none", meaning: "a place read also holds win share above the null less this", set: |_, k, v| reserved(k, v, false, "none") },
    Key { name: "stall_policy", flag: "--stall-policy", state: Reserved, default: "\"drop-game\"", meaning: "\"drop-game\" or \"drop-seed\" (a stall drops the seed's block)", set: |_, k, v| reserved(k, v, word(k, v, &["drop-game", "drop-seed"])? == "drop-game", "\"drop-game\"") },
    Key { name: "stall_worst_fill", flag: "--seq-stall-worst-fill", state: Reserved, default: "false", meaning: "an accept also holds with dropped blocks at the worst value", set: |_, k, v| reserved(k, v, *v == Value::Bool(false), "false") },
];

/// The row of `flag`.
fn by_flag(flag: &str) -> Option<(usize, &'static Key)> {
    KEYS.iter().enumerate().find(|(_, k)| k.flag == flag)
}

/// The usage lines of every setting: `  FLAG  meaning (default)`.
pub fn usage() -> String {
    let rows: Vec<String> = KEYS
        .iter()
        .map(|k| format!("  {:<24}{} ({})", k.flag, k.meaning, k.default))
        .collect();
    rows.join("\n")
}

/// A reserved key at a value other than its default.
fn reserved(k: &str, v: &Value, at_default: bool, default: &str) -> Result<(), String> {
    if at_default {
        return Ok(());
    }
    Err(format!(
        "`{k}` = {v} is not built yet; only {default} is accepted (docs/eval/README.md, \"The rule table\")"
    ))
}

/// A finite number; an integer is one too.
fn number(k: &str, v: &Value) -> Result<f64, String> {
    match v {
        Value::Decimal(x) if x.is_finite() => Ok(*x),
        Value::Int(n) => Ok(*n as f64),
        _ => Err(format!("`{k}` is a number")),
    }
}

/// A number strictly between `lo` and `hi`.
fn within(k: &str, v: &Value, lo: f64, hi: f64) -> Result<f64, String> {
    Some(number(k, v)?)
        .filter(|x| *x > lo && *x < hi)
        .ok_or_else(|| format!("`{k}` is above {lo} and below {hi}"))
}

/// A count of at least 1.
fn count(k: &str, v: &Value) -> Result<usize, String> {
    match v {
        Value::Int(n) if *n >= 1 && *n <= i64::from(u32::MAX) => Ok(*n as usize),
        Value::Int(_) => Err(format!("`{k}` is at least 1")),
        _ => Err(format!("`{k}` is an integer")),
    }
}

/// One of `words`.
fn word<'v>(k: &str, v: &'v Value, words: &[&str]) -> Result<&'v str, String> {
    match v {
        Value::Word(w) if words.contains(&w.as_str()) => Ok(w),
        _ => {
            let list: Vec<String> = words.iter().map(|w| format!("{w:?}")).collect();
            Err(format!("`{k}` is one of {}", list.join(", ")))
        }
    }
}

/// A TOML value as a key reads it; `None` for a table, an array or a date.
fn value(v: &toml::Value) -> Option<Value> {
    Some(match v {
        toml::Value::Boolean(b) => Value::Bool(*b),
        toml::Value::Integer(n) => Value::Int(*n),
        toml::Value::Float(x) => Value::Decimal(*x),
        toml::Value::String(w) => Value::Word(w.clone()),
        _ => return None,
    })
}

/// Where a run's settings came from, when a `[rule]` table gave them: the
/// file, the read, and an FNV-1a hash of the table the run read (the keys
/// of `[rule]` with the read's over them, as TOML).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub path: String,
    pub read: Option<String>,
    pub hash: u64,
}

impl Source {
    /// The document's `rule` object.
    pub fn json(&self) -> String {
        use crate::pair::json::quote;
        let (path, h) = (quote(&self.path), self.hash);
        let read = self
            .read
            .as_deref()
            .map_or_else(|| "null".to_owned(), quote);
        format!("{{\"path\": {path}, \"read\": {read}, \"fnv1a64\": \"{h:016x}\"}}")
    }
}

/// FNV-1a, 64 bits.
fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The 1-based line of `key = ...` in the table whose header is `head`
/// (`[rule]` or `[rule.NAME]`); 1 when it is not found.
fn key_line(text: &str, head: &str, key: &str) -> usize {
    let mut inside = false;
    for (i, line) in text.lines().enumerate() {
        let t = line.trim_start();
        if t.starts_with('[') {
            inside = t.starts_with(head);
        } else if inside
            && t.strip_prefix(key)
                .is_some_and(|r| r.trim_start().starts_with('='))
        {
            return i + 1;
        }
    }
    1
}

/// The keys a read takes from `doc`: `[rule]`'s own, with `[rule.NAME]`'s
/// over them for `read`, each with the header it is written under.
fn layered<'d>(
    doc: &'d toml::Table,
    read: Option<&str>,
) -> Result<Vec<(String, String, &'d toml::Value)>, String> {
    let Some(toml::Value::Table(rule)) = doc.get("rule") else {
        return Err("no [rule] table".to_owned());
    };
    let mut used: Vec<(String, String, &toml::Value)> = rule
        .iter()
        .filter(|(_, v)| !v.is_table())
        .map(|(k, v)| (k.clone(), "[rule]".to_owned(), v))
        .collect();
    let Some(name) = read else {
        return Ok(used);
    };
    let head = format!("[rule.{name}]");
    let Some(toml::Value::Table(sub)) = rule.get(name) else {
        return Err(format!("no {head} table for --rule-read {name}"));
    };
    for (k, v) in sub {
        used.retain(|(u, ..)| u != k);
        used.push((k.clone(), head.clone(), v));
    }
    Ok(used)
}

impl Given {
    /// Takes `flag value` if it is a setting's flag, `--rule` or
    /// `--rule-read`; `false` if it is none of them.
    pub fn take(&mut self, flag: &str, value: &str) -> Result<bool, String> {
        match flag {
            "--rule" => self.file = Some(value.to_owned()),
            "--rule-read" => self.read = Some(value.to_owned()),
            _ => {
                let Some((i, k)) = by_flag(flag) else {
                    return Ok(false);
                };
                self.put(k, flag, &Value::of_text(value))
                    .map_err(|m| format!("{flag} {value}: {m}"))?;
                self.by_flag |= 1 << i;
            }
        }
        Ok(true)
    }

    /// Writes row `i`'s value, `k` naming it in a refusal.
    fn put(&mut self, key: &Key, k: &str, v: &Value) -> Result<(), String> {
        (key.set)(&mut self.flags, k, v)?;
        self.flags.stated |= key.state == Built && !matches!(key.name, "delta" | "tried");
        Ok(())
    }

    /// The `[rule]` table of `--rule FILE` (with `[rule.NAME]` over it for
    /// `--rule-read NAME`), each key through its row; `None` without
    /// `--rule`. A key a flag also gave is refused.
    fn read_file(&mut self) -> Result<Option<Source>, String> {
        let Some(path) = self.file.clone() else {
            return match &self.read {
                Some(_) => Err("--rule-read NAME needs --rule FILE".to_owned()),
                None => Ok(None),
            };
        };
        let text = std::fs::read_to_string(&path).map_err(|e| format!("--rule {path}: {e}"))?;
        let doc: toml::Table = text.parse().map_err(|e: toml::de::Error| {
            let line = e
                .span()
                .map_or(1, |s| text[..s.start].lines().count().max(1));
            format!("{path}:{line}: {}", e.message().trim())
        })?;
        let used = layered(&doc, self.read.as_deref()).map_err(|m| format!("{path}: {m}"))?;
        let mut table = toml::Table::new();
        for (k, head, v) in used {
            let at = |m: String| format!("{path}:{}: {m}", key_line(&text, &head, &k));
            self.put_key(&k, v).map_err(at)?;
            table.insert(k, v.clone());
        }
        let canonical = toml::to_string(&table).map_err(|e| format!("{path}: {e}"))?;
        Ok(Some(Source {
            path,
            read: self.read.clone(),
            hash: fnv1a64(canonical.as_bytes()),
        }))
    }

    /// `k = v` of the file, through its row; refused when a flag gave it too.
    fn put_key(&mut self, k: &str, v: &toml::Value) -> Result<(), String> {
        let Some((i, key)) = KEYS.iter().enumerate().find(|(_, r)| r.name == k) else {
            return Err(format!("`{k}` is not a key of [rule]"));
        };
        if self.by_flag & (1 << i) != 0 {
            let f = key.flag;
            return Err(format!(
                "`{k}` is also given as {f}; a setting has one source"
            ));
        }
        let v = value(v).ok_or_else(|| format!("`{k}` has a value of the wrong type"))?;
        self.put(key, k, &v)
    }

    /// The gain the read tests for, its settings over `seeds` seeds, and the
    /// `[rule]` table that gave them ([`Flags::read`] checks them together).
    pub fn read(mut self, seeds: u64) -> Result<Read, String> {
        let source = self.read_file()?;
        let (delta, bounds) = self.flags.read(seeds)?;
        Ok(Read {
            delta,
            bounds,
            source,
        })
    }
}

/// The settings, read: `delta` (`None` reads nothing), the bounds, and the
/// `[rule]` table that gave settings, if one did.
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    pub delta: Option<f64>,
    pub bounds: Bounds,
    pub source: Option<Source>,
}

#[cfg(test)]
pub(crate) mod tests;
