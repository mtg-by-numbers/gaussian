//! The run-file reader: TOML through `serde` and `toml`, every struct
//! `deny_unknown_fields` but a seat's and `[seat_defaults]`, whose keys go to
//! the key table (`gx_search::seat::keys`), which refuses an unknown one; so
//! an unknown key and a duplicate key are errors (`file:line: message`).

use std::path::{Path, PathBuf};

use gx_policy::Policies;
use gx_search::seat::keys::Section;
use serde::Deserialize;

use super::search::{Search, Tables, label, read, read_defaults};
use super::spec::{self, Keys};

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
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Lists {
    /// The committed `<stem>.ids.tsv` files, read by Oracle id only.
    #[default]
    Ids,
    /// The player's name lists (`GX_DECKS_DIR/precons/<stem>.txt`).
    Names,
}

/// `[run]`, as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRun {
    name: String,
    #[serde(default)]
    decks: Vec<String>,
    #[serde(default)]
    lists: Lists,
    #[serde(default)]
    standins: bool,
    orders: Option<RawOrders>,
    seeds: Option<(u64, u64)>,
    cap: Option<u64>,
    // The common match vocabulary (`spec.rs`).
    pairs: Option<u64>,
    first_seed: Option<u64>,
    seat_swap: Option<bool>,
    a: Option<String>,
    b: Option<String>,
    max_turns: Option<u32>,
    max_decisions: Option<u64>,
    out: PathBuf,
    mode: Option<String>,
    batch: Option<u64>,
    cursor: Option<PathBuf>,
    rebase_seeds: Option<u64>,
    replay_every: Option<u64>,
    evidence: Option<PathBuf>,
    evidence_max_mb: Option<u64>,
    stop_after_cycles: Option<u64>,
    #[serde(default)]
    metrics: bool,
    #[serde(default)]
    peaks: bool,
    #[serde(default = "yes")]
    record: bool,
}

fn yes() -> bool {
    true
}

impl RawRun {
    fn keys(&self) -> Keys {
        Keys {
            pairs: self.pairs,
            first_seed: self.first_seed,
            seat_swap: self.seat_swap,
            a: self.a.clone(),
            b: self.b.clone(),
            max_turns: self.max_turns,
            max_decisions: self.max_decisions,
        }
    }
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

/// `[[seat]]`, as written: a policy name and, for `policy = "search"`, the
/// seat's keys beside it and optional `[seat.search]` and `[seat.eval]`
/// tables. Every other key reaches the key table, which refuses an unknown one.
#[derive(Clone, Deserialize)]
struct RawSeat {
    policy: String,
    search: Option<toml::Table>,
    eval: Option<toml::Table>,
    #[serde(flatten)]
    keys: toml::Table,
}

/// `[seat_defaults]`, as written: the file's layer under every seat, with
/// `.search` and `.eval`. Reserved: read, and only the defaults accepted.
#[derive(Deserialize)]
struct RawDefaults {
    search: Option<toml::Table>,
    eval: Option<toml::Table>,
    #[serde(flatten)]
    keys: toml::Table,
}

/// The tables of a seat or of `[seat_defaults]`, in the order they are read.
fn tables<'a>(
    keys: &'a toml::Table,
    search: &'a Option<toml::Table>,
    eval: &'a Option<toml::Table>,
) -> Tables<'a> {
    [
        (Section::Seat, Some(keys).filter(|t| !t.is_empty())),
        (Section::Search, search.as_ref()),
        (Section::Eval, eval.as_ref()),
    ]
}

/// `[[seat]]`, checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatSpec {
    pub policy: String,
    /// `Some` exactly when `policy` is [`SEARCH`]: its settings, the
    /// defaults where the table leaves a key out.
    pub search: Option<Search>,
}

/// The policy name that runs `gx-search` and reads `[seat.search]`.
pub const SEARCH: &str = "search";

/// The policies the bench world answers itself.
pub const WORLD: [&str; 2] = ["commander", "uniform"];

/// Whether `policy` names a bot of the registry: neither the bench world's
/// own policy nor the search seat.
pub fn is_bot(policy: &str) -> bool {
    !WORLD.contains(&policy) && policy != SEARCH
}

/// The names a `[[seat]]` may take: the bench world's two, `search`, then the
/// registry's, in registry order.
pub fn valid_names(policies: &Policies) -> Vec<&'static str> {
    let mut v = vec![WORLD[0], WORLD[1], SEARCH];
    v.extend(policies.names());
    v
}

impl SeatSpec {
    /// A seat of `policy` at its default settings.
    pub fn of(policy: String) -> Self {
        let search = (policy == SEARCH).then(Search::default);
        SeatSpec { policy, search }
    }

    /// The seat as a row names it: the policy, and any search setting that
    /// differs from the defaults.
    pub fn label(&self) -> String {
        match &self.search {
            Some(s) => label(&self.policy, s),
            None => self.policy.clone(),
        }
    }
}

/// `[game]`: the engine's game options (`gx_core::control::game::Options`).
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Game {
    /// Automatic payment (05 "Automatic payment"): the engine pays a cast's
    /// mana by its one rule instead of posing the mana window.
    #[serde(default)]
    pub autopay: bool,
    /// Seats per game: 4 (Commander, the default) or 2 (a Limited game of
    /// each order's first two seat positions, no commanders).
    #[serde(default = "four")]
    pub seats: u8,
}

fn four() -> u8 {
    4
}

impl Default for Game {
    fn default() -> Self {
        Game {
            autopay: false,
            seats: four(),
        }
    }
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
    /// Continuous mode: games whose replay differed from the played game.
    pub replay_mismatches: Option<u64>,
    #[serde(default)]
    pub seat: Vec<SeatExpect>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Doc {
    run: RawRun,
    #[serde(default)]
    game: Game,
    #[serde(default)]
    seat: Vec<RawSeat>,
    #[serde(default)]
    expect: Expect,
    #[serde(default)]
    table: Vec<RawTable>,
    seat_defaults: Option<RawDefaults>,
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
    /// The turn cap per game (`max_turns`, default `game::TURNS`).
    pub max_turns: u32,
    /// `seat_swap = true`: every deal is played twice, the policies of seat
    /// positions 0 and 1 swapped in the second game (`spec::SWAP_MARK`).
    pub swap: bool,
    /// Print the per-seat metrics tables (`metrics.rs`) on stderr.
    pub metrics: bool,
    pub peaks: bool,
    /// Record each game (the `Full` journal and the reach counts); `false`
    /// plays unrecorded (`NoJournal`), for throughput. Rows are the same.
    pub record: bool,
    /// `[game]`: the options every game starts with.
    pub game: Game,
    /// The output file, made absolute against the run file's directory (in
    /// continuous mode: as written, relative to `GX_SOAK_DIR`).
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
    /// `Some` when `[run] mode = "continuous"`.
    pub soak: Option<Soak>,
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

/// The line of `key = ...` at or after line `from`, else the first anywhere.
fn key_line(text: &str, key: &str, from: usize) -> usize {
    let at = |l: &str| {
        l.trim_start()
            .strip_prefix(key)
            .is_some_and(|r| r.trim_start().starts_with('='))
    };
    let found = |skip: usize| text.lines().enumerate().skip(skip).find(|(_, l)| at(l));
    found(from.saturating_sub(1))
        .or_else(|| found(0))
        .map_or(1, |(i, _)| i + 1)
}

/// The line of the `n`th (from 0) line of `text` holding every needle, else 1.
fn nth_line(text: &str, needles: &[&str], n: usize) -> usize {
    text.lines()
        .enumerate()
        .filter(|(_, l)| needles.iter().all(|k| l.contains(k)))
        .nth(n)
        .map_or(1, |(i, _)| i + 1)
}

/// The `[[seat]]` tables as specs, each checked against the registry.
fn read_seats(
    file: &str,
    text: &str,
    doc: &Doc,
    policies: &Policies,
) -> Result<Vec<SeatSpec>, String> {
    let at = |line: usize, m: &str| format!("{file}:{line}: {m}");
    let mut seat: Vec<SeatSpec> = Vec::new();
    let valid = valid_names(policies);
    for (k, s) in doc.seat.iter().enumerate() {
        let q = format!("\"{}\"", s.policy);
        let nth = doc.seat[..k]
            .iter()
            .filter(|o| o.policy == s.policy)
            .count();
        let here = nth_line(text, &["policy", &q], nth);
        if !valid.contains(&s.policy.as_str()) {
            let m = format!("unknown policy `{}`; valid: {}", s.policy, valid.join(", "));
            return Err(at(here, &m));
        }
        if policies.info(&s.policy).is_some_and(|i| i.needs_autopay) && !doc.game.autopay {
            let m = format!(
                "policy `{}` does not pay for spells itself: it needs `[game] autopay = true`",
                s.policy
            );
            return Err(at(here, &m));
        }
        let mut spec = SeatSpec::of(s.policy.clone());
        let t = tables(&s.keys, &s.search, &s.eval);
        match spec.search {
            Some(base) => {
                let head = nth_line(text, &["[[seat]]"], k);
                let checked = read(base, &t).map_err(|(k, m)| at(key_line(text, &k, head), &m))?;
                spec.search = Some(checked);
            }
            None => {
                if let Some((section, t)) = t.iter().find(|(_, t)| t.is_some()) {
                    let what = match (section, t.and_then(|t| t.keys().next())) {
                        (Section::Seat, Some(key)) => format!("`{key}`"),
                        _ => section.table().replace("[[", "[").replace("]]", "]"),
                    };
                    let m = format!("{what} is for `policy = \"{SEARCH}\"`");
                    return Err(at(find_line(text, &["policy", &q]), &m));
                }
            }
        }
        seat.push(spec);
    }
    Ok(seat)
}

/// The `[expect]` table's own rules.
fn check_expect(file: &str, text: &str, expect: &Expect) -> Result<(), String> {
    let at = |line: usize, m: &str| format!("{file}:{line}: {m}");
    let line = |k: &str| find_line(text, &[k, "="]);
    for x in &expect.seat {
        if x.seat > 3 || (x.min.is_none() && x.max.is_none()) {
            let m = "[[expect.seat]] wants `seat` 0..3 and win_share_min or win_share_max";
            return Err(at(line("seat"), m));
        }
    }
    if expect
        .same_at_workers
        .as_ref()
        .is_some_and(|v| v.is_empty() || v.contains(&0))
    {
        return Err(at(
            line("same_at_workers"),
            "worker counts, each at least 1",
        ));
    }
    Ok(())
}

impl RunFile {
    /// Parses `text`, read from `path`, against the registry's policies.
    pub fn parse(path: &Path, text: &str, policies: &Policies) -> Result<RunFile, String> {
        let file = path.display().to_string();
        let at = |line: usize, m: &str| format!("{file}:{line}: {m}");
        let doc: Doc = toml::from_str(text).map_err(|e| {
            let line = e.span().map_or(1, |s| line_of(text, s.start));
            at(line, e.message().trim())
        })?;
        if let Some(d) = &doc.seat_defaults {
            let head = find_line(text, &["[seat_defaults"]);
            read_defaults(&tables(&d.keys, &d.search, &d.eval))
                .map_err(|(k, m)| at(key_line(text, &k, head), &m))?;
        }
        let seat = read_seats(&file, text, &doc, policies)?;
        if doc.run.mode.as_deref() == Some("continuous") {
            if doc.game.seats != four() {
                return Err(at(
                    find_line(text, &["seats", "="]),
                    "continuous mode plays four seats: `[game] seats` is not read",
                ));
            }
            let tables = (doc.table, doc.game);
            return continuous(path, text, doc.run, tables, doc.expect, &seat, policies);
        }
        let line = |k: &str| find_line(text, &[k, "="]);
        let given = spec::Given {
            seeds: doc.run.seeds.is_some(),
            orders: doc.run.orders.is_some(),
            cap: doc.run.cap,
            seat_tables: seat.len(),
            game_seats: doc.game.seats,
        };
        let matched = spec::resolve(&doc.run.keys(), &given).map_err(|(k, m)| at(line(k), &m))?;
        let seats = match matched.seats.unwrap_or(seat) {
            s if s.len() == 4 => s,
            s if s.len() == 1 => vec![s[0].clone(); 4],
            s => {
                let n = s.len();
                let m = format!("{n} [[seat]] entries; give one (all four seats) or exactly four");
                return Err(at(1, &m));
            }
        };
        let r = doc.run;
        if !doc.table.is_empty() {
            return Err(at(
                line("table"),
                "[[table]] is for `mode = \"continuous\"`",
            ));
        }
        let Some(seeds) = matched.seeds.or(r.seeds) else {
            return Err(at(line("name"), "`seeds` is required"));
        };
        if r.decks.len() != 4 {
            return Err(at(line("decks"), "`decks` names exactly four decks"));
        }
        if !matches!(doc.game.seats, 2 | 4) {
            return Err(at(line("seats"), "`[game] seats` is 2 or 4"));
        }
        if seeds.0 > seeds.1 {
            return Err(at(
                line("seeds"),
                "`seeds` is [first, last] with first <= last",
            ));
        }
        let orders = match matched.orders {
            Some(o) => o,
            None => orders_of(r.orders.unwrap_or_default()).map_err(|m| at(line("orders"), &m))?,
        };
        check_expect(&file, text, &doc.expect)?;
        let base = path.parent().unwrap_or(Path::new("."));
        Ok(RunFile {
            path: path.to_path_buf(),
            run: Run {
                name: r.name,
                decks: r.decks,
                lists: r.lists,
                standins: r.standins,
                orders,
                seeds,
                cap: matched.cap.or(r.cap).unwrap_or(spec::DEFAULT_CAP),
                max_turns: matched.max_turns.unwrap_or(super::game::TURNS),
                swap: matched.swap,
                metrics: r.metrics,
                peaks: r.peaks,
                record: r.record,
                game: doc.game,
                out: if r.out.is_absolute() {
                    r.out
                } else {
                    base.join(r.out)
                },
            },
            seats,
            expect: doc.expect,
            soak: None,
        })
    }

    /// Reads and parses the file at `path`.
    pub fn read(path: &Path, policies: &Policies) -> Result<RunFile, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(path, &text, policies)
    }
}

/// `[[table]]`: one deck set and seating a continuous soak rotates through.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTable {
    name: String,
    decks: Vec<String>,
    #[serde(default)]
    lists: Lists,
    #[serde(default)]
    standins: bool,
    #[serde(default)]
    orders: RawOrders,
    #[serde(default)]
    seats: Vec<String>,
}

/// A checked `[[table]]`.
#[derive(Clone, Debug)]
pub struct Table {
    pub name: String,
    pub decks: Vec<String>,
    pub lists: Lists,
    pub standins: bool,
    pub orders: Orders,
    /// Always four entries.
    pub seats: Vec<SeatSpec>,
}

/// The continuous keys of `[run]`, checked. Every path is relative to
/// `GX_SOAK_DIR`.
#[derive(Clone, Debug)]
pub struct Soak {
    /// Seeds per table, order and cycle.
    pub batch: u64,
    pub cursor: PathBuf,
    pub evidence: PathBuf,
    pub evidence_max_mb: u64,
    /// Seeds replayed first, per table and order, when the commit changed.
    pub rebase_seeds: u64,
    /// Every this many games a played game is replayed and compared.
    pub replay_every: u64,
    /// Tests only: stop after this many cycles. Default: forever.
    pub stop_after_cycles: Option<u64>,
    pub tables: Vec<Table>,
}

/// The `[[table]]` entries of a continuous run file, each checked.
fn read_tables(
    file: &str,
    text: &str,
    tables: Vec<RawTable>,
    (policies, autopay): (&Policies, bool),
) -> Result<Vec<Table>, String> {
    let mut out_tables: Vec<Table> = Vec::new();
    for t in tables {
        let tl = |m: &str| {
            format!(
                "{file}:{}: table `{}`: {m}",
                find_line(text, &["name", &t.name]),
                t.name
            )
        };
        if t.decks.len() != 4 {
            return Err(tl("`decks` names exactly four decks"));
        }
        if out_tables.iter().any(|o| o.name == t.name) {
            return Err(tl("listed twice"));
        }
        let policy_names = if t.seats.is_empty() {
            vec!["commander".to_owned()]
        } else {
            t.seats
        };
        let mut seats: Vec<SeatSpec> = Vec::new();
        for p in policy_names {
            if p == SEARCH {
                return Err(tl("continuous mode plays no search seat yet"));
            }
            if policies.info(&p).is_some_and(|i| i.needs_autopay) && !autopay {
                return Err(tl(&format!(
                    "policy `{p}` does not pay for spells itself: it needs `[game] autopay = true`"
                )));
            }
            if !WORLD.contains(&p.as_str()) && policies.info(&p).is_none() {
                return Err(tl(&format!(
                    "unknown policy `{p}`; valid: {}",
                    valid_names(policies).join(", ")
                )));
            }
            seats.push(SeatSpec::of(p));
        }
        let seats = match seats.len() {
            1 => vec![seats[0].clone(); 4],
            4 => seats,
            _ => return Err(tl("`seats` names one policy (all four seats) or four")),
        };
        let orders = orders_of(t.orders).map_err(|m| tl(&m))?;
        out_tables.push(Table {
            name: t.name,
            decks: t.decks,
            lists: t.lists,
            standins: t.standins,
            orders,
            seats,
        });
    }
    Ok(out_tables)
}

fn continuous(
    path: &Path,
    text: &str,
    r: RawRun,
    (tables, game): (Vec<RawTable>, Game),
    expect: Expect,
    seat: &[SeatSpec],
    policies: &Policies,
) -> Result<RunFile, String> {
    let file = path.display().to_string();
    let line = |k: &str| find_line(text, &[k, "="]);
    let at = |k: &str, m: &str| format!("{file}:{}: {m}", line(k));
    if r.keys().any() {
        return Err(at(
            "mode",
            "continuous mode reads none of `pairs`, `first_seed`, `seat_swap`, `a`, `b`, `max_turns`, `max_decisions`",
        ));
    }
    if !seat.is_empty() || !r.decks.is_empty() || r.seeds.is_some() {
        return Err(at(
            "mode",
            "continuous mode takes `[[table]]` entries, not `[[seat]]`, `decks` or `seeds`",
        ));
    }
    let need = |v: Option<u64>, k: &str| match v {
        Some(n) if n >= 1 => Ok(n),
        _ => Err(at(k, &format!("continuous mode wants `{k}`, at least 1"))),
    };
    let batch = need(r.batch, "batch")?;
    let replay_every = need(r.replay_every.or(Some(50)), "replay_every")?;
    let evidence_max_mb = need(r.evidence_max_mb.or(Some(2048)), "evidence_max_mb")?;
    let rebase_seeds = r.rebase_seeds.unwrap_or(64);
    let Some(cursor) = r.cursor else {
        return Err(at("mode", "continuous mode wants `cursor`"));
    };
    if tables.is_empty() {
        return Err(at("mode", "continuous mode wants at least one [[table]]"));
    }
    let out_tables = read_tables(&file, text, tables, (policies, game.autopay))?;
    let seats = out_tables[0].seats.clone();
    Ok(RunFile {
        path: path.to_path_buf(),
        run: Run {
            name: r.name,
            decks: Vec::new(),
            lists: Lists::Ids,
            standins: false,
            orders: Orders::Cyclic,
            seeds: (1, batch),
            cap: r.cap.unwrap_or(spec::DEFAULT_CAP),
            max_turns: super::game::TURNS,
            swap: false,
            metrics: false,
            peaks: false,
            record: r.record,
            game,
            out: r.out,
        },
        seats,
        expect,
        soak: Some(Soak {
            batch,
            cursor,
            evidence: r.evidence.unwrap_or_else(|| PathBuf::from("evidence")),
            evidence_max_mb,
            rebase_seeds,
            replay_every,
            stop_after_cycles: r.stop_after_cycles,
            tables: out_tables,
        }),
    })
}
