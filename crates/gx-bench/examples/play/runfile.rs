//! The run-file reader: TOML through `serde` and `toml`, every struct
//! `deny_unknown_fields`, so an unknown key and a duplicate key are errors.
//! Errors read `file:line: message`.

use std::path::{Path, PathBuf};

use serde::Deserialize;

/// The seat orders a run plays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Orders {
    /// The four rotations of the deck list.
    Cyclic,
    /// All 24 permutations.
    All,
    /// Listed orders: seat `k` takes deck `order[k]`.
    List(Vec<[u8; 4]>),
}

/// Where the deck lists come from.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Lists {
    /// The committed `<stem>.ids.tsv` files, read by Oracle id only.
    Ids,
    /// The player's name lists (`GX_DECKS_DIR/precons/<stem>.txt`).
    Names,
}

/// `[run]`, as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRun {
    name: String,
    decks: Vec<String>,
    #[serde(default = "ids")]
    lists: Lists,
    #[serde(default)]
    standins: bool,
    #[serde(default)]
    orders: RawOrders,
    seeds: (u64, u64),
    #[serde(default = "cap")]
    cap: u64,
    out: PathBuf,
}

fn ids() -> Lists {
    Lists::Ids
}

fn cap() -> u64 {
    20_000
}

/// `orders = "cyclic" | "all" | ["0123", ...]`.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawOrders {
    Word(String),
    List(Vec<String>),
}

impl Default for RawOrders {
    fn default() -> Self {
        RawOrders::Word("cyclic".into())
    }
}

/// `[[seat]]`: a policy name (its options would be more keys here).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SeatSpec {
    pub policy: String,
}

/// `[[expect.seat]]`: bounds on one seat position's 95 % interval.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SeatExpect {
    pub seat: u8,
    #[serde(rename = "win_share_min")]
    pub min: Option<f64>,
    #[serde(rename = "win_share_max")]
    pub max: Option<f64>,
}

/// `[expect]`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Expect {
    pub loops: Option<u64>,
    pub panics: Option<u64>,
    pub errors: Option<u64>,
    pub same_at_workers: Option<Vec<usize>>,
    #[serde(default)]
    pub seat: Vec<SeatExpect>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Doc {
    run: RawRun,
    #[serde(default)]
    seat: Vec<SeatSpec>,
    #[serde(default)]
    expect: Expect,
}

/// `[run]`, checked.
#[derive(Clone, Debug)]
pub struct Run {
    pub name: String,
    pub decks: Vec<String>,
    pub lists: Lists,
    pub standins: bool,
    pub orders: Orders,
    /// First and last seed, inclusive.
    pub seeds: (u64, u64),
    /// Decisions per game before a game counts as a loop.
    pub cap: u64,
    /// The output file, made absolute against the run file's directory.
    pub out: PathBuf,
}

/// A parsed run file.
#[derive(Clone, Debug)]
pub struct RunFile {
    pub path: PathBuf,
    pub run: Run,
    /// Always four entries.
    pub seats: Vec<SeatSpec>,
    pub expect: Expect,
}

/// Seat order `k` of the cyclic family: seat `s` takes deck `(s + k) % 4`.
fn rotation(k: u8) -> [u8; 4] {
    core::array::from_fn(|s| (s as u8 + k) % 4)
}

fn permutations() -> Vec<[u8; 4]> {
    let mut v = Vec::with_capacity(24);
    for a in 0..4u8 {
        for b in (0..4u8).filter(|&b| b != a) {
            for c in (0..4u8).filter(|&c| c != a && c != b) {
                v.push([a, b, c, 6 - a - b - c]);
            }
        }
    }
    v
}

impl Orders {
    /// The orders in play order.
    pub fn list(&self) -> Vec<[u8; 4]> {
        match self {
            Orders::Cyclic => (0..4).map(rotation).collect(),
            Orders::All => permutations(),
            Orders::List(v) => v.clone(),
        }
    }
}

/// An order as its four-digit name, e.g. `"1230"`.
pub fn order_name(o: &[u8; 4]) -> String {
    o.iter().map(|d| char::from(b'0' + d)).collect()
}

fn orders_of(raw: RawOrders) -> Result<Orders, String> {
    const WANT: &str = "`orders` is \"cyclic\", \"all\" or an array of four-digit strings";
    match raw {
        RawOrders::Word(w) if w == "cyclic" => Ok(Orders::Cyclic),
        RawOrders::Word(w) if w == "all" => Ok(Orders::All),
        RawOrders::List(items) if !items.is_empty() => {
            let mut v: Vec<[u8; 4]> = Vec::new();
            for s in &items {
                let d: Vec<u8> = s.bytes().map(|b| b.wrapping_sub(b'0')).collect();
                if d.len() != 4 || !(0..4u8).all(|x| d.contains(&x)) {
                    return Err(format!("order `{s}` is not a permutation of 0123"));
                }
                let o = [d[0], d[1], d[2], d[3]];
                if v.contains(&o) {
                    return Err(format!("order `{s}` is listed twice"));
                }
                v.push(o);
            }
            Ok(Orders::List(v))
        }
        _ => Err(WANT.into()),
    }
}

/// The 1-based line of byte offset `at` in `text`.
fn line_of(text: &str, at: usize) -> usize {
    text[..at.min(text.len())].matches('\n').count() + 1
}

/// The first line of `text` holding every needle, else 1.
fn find_line(text: &str, needles: &[&str]) -> usize {
    text.lines()
        .position(|l| needles.iter().all(|n| l.contains(n)))
        .map_or(1, |i| i + 1)
}

impl RunFile {
    /// Parses `text`, read from `path`, against the valid policy names.
    pub fn parse(path: &Path, text: &str, policies: &[&str]) -> Result<RunFile, String> {
        let file = path.display().to_string();
        let at = |line: usize, m: &str| format!("{file}:{line}: {m}");
        let doc: Doc = toml::from_str(text).map_err(|e| {
            let line = e.span().map_or(1, |s| line_of(text, s.start));
            at(line, e.message().trim())
        })?;
        for s in &doc.seat {
            if !policies.contains(&s.policy.as_str()) {
                let q = format!("\"{}\"", s.policy);
                let m = format!(
                    "unknown policy `{}`; valid: {}",
                    s.policy,
                    policies.join(", ")
                );
                return Err(at(find_line(text, &["policy", &q]), &m));
            }
        }
        let seats = match doc.seat.len() {
            1 => vec![doc.seat[0].clone(); 4],
            4 => doc.seat,
            n => {
                let m = format!("{n} [[seat]] entries; give one (all four seats) or exactly four");
                return Err(at(1, &m));
            }
        };
        let r = doc.run;
        let line = |k: &str| find_line(text, &[k, "="]);
        if r.decks.len() != 4 {
            return Err(at(line("decks"), "`decks` names exactly four decks"));
        }
        if r.seeds.0 > r.seeds.1 {
            return Err(at(
                line("seeds"),
                "`seeds` is [first, last] with first <= last",
            ));
        }
        let orders = orders_of(r.orders).map_err(|m| at(line("orders"), &m))?;
        for x in &doc.expect.seat {
            if x.seat > 3 || (x.min.is_none() && x.max.is_none()) {
                let m = "[[expect.seat]] wants `seat` 0..3 and win_share_min or win_share_max";
                return Err(at(line("seat"), m));
            }
        }
        if doc
            .expect
            .same_at_workers
            .as_ref()
            .is_some_and(|v| v.is_empty() || v.contains(&0))
        {
            return Err(at(
                line("same_at_workers"),
                "worker counts, each at least 1",
            ));
        }
        let base = path.parent().unwrap_or(Path::new("."));
        Ok(RunFile {
            path: path.to_path_buf(),
            run: Run {
                name: r.name,
                decks: r.decks,
                lists: r.lists,
                standins: r.standins,
                orders,
                seeds: r.seeds,
                cap: r.cap,
                out: if r.out.is_absolute() {
                    r.out
                } else {
                    base.join(r.out)
                },
            },
            seats,
            expect: doc.expect,
        })
    }

    /// Reads and parses the file at `path`.
    pub fn read(path: &Path, policies: &[&str]) -> Result<RunFile, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(path, &text, policies)
    }
}
