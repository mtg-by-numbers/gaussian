//! `xengine`: gaussian's cross-engine driver (2 or 4 seats) and parity dealer.
//!
//! Deals each game, exports `--start-out` and `--facts-out` for the other
//! engines, translates decisions to `gx_oracle::canon` under `canon-fixed`,
//! `canon-random`, or `canon-heuristic`, or drives native `gx-policy`
//! baselines (`fixed`, `random`, `first`, `heuristic`) under
//! `--view=masked|clairvoyant`.
//!
//! ```text
//! xengine --seats 4 --decks DIR --games G --seed-list FILE \
//!         --policy canon-heuristic [--deal shuffle|ordered] \
//!         --start-out start.jsonl --facts-out facts.tsv --trace gaussian.trace
//! xengine --seats 2 ... --policy canon-fixed --shuffles partner.trace
//! xengine --seats 2 --decks DIR --games G --seed-list FILE --digest FILE
//! xengine --seats 2 ... --policy canon-fixed --only FILE [--ops 25,50,75 [--ops-reps N]]
//! xengine --self-check
//! xengine --check [--format F [--min-deck-size N]] --decks DIR
//! xengine --list-cards [--facts-table]
//! xengine --resolve FILE
//! ```

#[path = "xengine/canon_adapter.rs"]
mod canon_adapter;
#[path = "xengine/canon_chance.rs"]
mod canon_chance;
#[path = "xengine/canon_created.rs"]
mod canon_created;
#[path = "xengine/canon_shuffle_follow.rs"]
mod canon_shuffle_follow;
#[path = "xengine/canon_state.rs"]
mod canon_state;
#[path = "xengine/canon_view.rs"]
mod canon_view;
#[path = "xengine/card_facts.rs"]
mod card_facts;
#[path = "xengine/deal.rs"]
mod deal;
#[path = "xengine/names_cache.rs"]
mod names_cache;
#[path = "xengine/native.rs"]
mod native;
#[path = "xengine/out.rs"]
mod out;
#[path = "xengine/report.rs"]
mod report;
#[path = "xengine/run_io.rs"]
mod run_io;
#[path = "xengine/self_check.rs"]
mod self_check;
#[path = "xengine/xe_ops.rs"]
mod xe_ops;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use report::{RunTotals, print_report};
use run_io::{cpu_ns, deck_files, read_seeds};

use gx_bench::real_cmdr::link::{self, List, Pool};
use gx_bench::real_cmdr::names::{self, Names, Resolved};
use gx_bench::transition::n4::{Dv, St};
use gx_oracle::canon::{FNV1A_OFFSET, fnv1a64_update};
use gx_policy::ViewMode;
use gx_policy::seed::{NUMBERED, game_seed};
use gx_prog::format::FormatId;
use gx_state::scratch::n4::Scratch;
use gx_view::ce::part::Program;

use canon_adapter::PayScript;
use canon_adapter::{CanonKind, CanonRunCfg, Script, play_canon_with};
use canon_state::SeatDeck;
use canon_view::FactsTable;
use deal::{DealMode, list_cards};
pub(crate) use native::{Kinds, NativeRunCfg, play_native_game, play_native_game_with};
use out::{RunLog, write_outputs};
use self_check::{run_self_check, sha256_hex};

/// Turn cap and decision cap shared by the cross-engine drivers.
pub(crate) const MAX_TURNS: u32 = 300;
pub(crate) const MAX_DECISIONS: u64 = 200_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PolicyChoice {
    Canon(CanonKind),
    Native(String),
}

impl Default for PolicyChoice {
    fn default() -> Self {
        Self::Native("fixed".to_owned())
    }
}

impl PolicyChoice {
    fn parse(s: &str) -> Result<Self, String> {
        match s {
            "canon-fixed" => Ok(Self::Canon(CanonKind::Fixed)),
            "canon-random" => Ok(Self::Canon(CanonKind::Random)),
            "canon-heuristic" => Ok(Self::Canon(CanonKind::Heuristic)),
            "fixed" | "fixed-commander" | "random" | "first" | "heuristic" => {
                Ok(Self::Native(s.to_owned()))
            }
            _ => Err(format!(
                "unknown --policy {s}: expected canon-fixed, canon-random, canon-heuristic, fixed, random, first, or heuristic"
            )),
        }
    }

    fn name(&self) -> &str {
        match self {
            Self::Canon(k) => k.name(),
            Self::Native(s) => s.as_str(),
        }
    }

    fn is_canon(&self) -> bool {
        matches!(self, Self::Canon(_))
    }
}

#[derive(Default)]
pub(crate) struct Args {
    pub seats: usize,
    pub decks: Option<PathBuf>,
    pub games: Option<u64>,
    pub seeds: Option<PathBuf>,
    pub digest: Option<PathBuf>,
    pub start_out: Option<PathBuf>,
    pub facts_out: Option<PathBuf>,
    pub facts: Option<PathBuf>,
    pub trace: Option<PathBuf>,
    pub trace_verbose: bool,
    /// `--pay-trace`: gaussian leads every payment, one `M` per window (XPAY2a).
    pub pay_trace: bool,
    /// `--pay-follow FILE`: gaussian follows the `M` records of a leader trace
    /// (XPAY2b; design `xpar-payment-design-1204.md` §4.2, §4.3).
    pub pay_follow: Option<PathBuf>,
    /// `--script FILE`: gaussian follows the `D` records of a leader trace, one
    /// answer per posed canonical decision (D13, `ls_script.rs`).
    pub script: Option<PathBuf>,
    /// `--shuffles FILE`: gaussian applies the `R` records of a partner trace
    /// at its own post-deal library shuffles (`canon_shuffle_follow.rs`).
    pub shuffles: Option<PathBuf>,
    /// `--lslog FILE`: one `L` row per posed decision, plus a `C` footer per
    /// status (the gorge driver's format, so one reader takes both).
    pub lslog: Option<PathBuf>,
    pub policy: PolicyChoice,
    pub view: ViewMode,
    pub deal: DealMode,
    pub check: bool,
    pub format: Option<&'static gx_prog::format::Format>,
    pub min_deck_size: Option<u16>,
    pub list: bool,
    pub facts_table: bool,
    pub resolve: Option<PathBuf>,
    pub kinds: bool,
    pub self_check: bool,
    /// `--only FILE`, `--ops PCTS`, `--ops-reps N` (`xengine/xe_ops.rs`).
    pub only: Option<PathBuf>,
    pub ops: Option<String>,
    pub ops_reps: Option<u32>,
}

fn parse(argv: &[String]) -> Result<Args, String> {
    let mut a = Args {
        seats: 2,
        ..Args::default()
    };
    let mut it = argv.iter();
    while let Some(raw) = it.next() {
        let trimmed = raw.trim_start_matches('-');
        let (flag, inline) = match trimmed.split_once('=') {
            Some((k, v)) => (k, Some(v.to_owned())),
            None => (trimmed, None),
        };
        let mut val = || -> Result<String, String> {
            if let Some(v) = inline.clone() {
                return Ok(v);
            }
            it.next()
                .cloned()
                .ok_or_else(|| format!("{raw} wants a value"))
        };
        match flag {
            "seats" => a.seats = val()?.parse().map_err(|_| "--seats wants a number")?,
            "decks" => a.decks = Some(val()?.into()),
            "games" => a.games = Some(val()?.parse().map_err(|_| "--games wants a number")?),
            "seed-list" => a.seeds = Some(val()?.into()),
            "digest" => a.digest = Some(val()?.into()),
            "start-out" => a.start_out = Some(val()?.into()),
            "facts-out" => a.facts_out = Some(val()?.into()),
            "facts" => a.facts = Some(val()?.into()),
            "trace" => a.trace = Some(val()?.into()),
            "trace-verbose" => a.trace_verbose = true,
            "pay-trace" => a.pay_trace = true,
            "pay-follow" => a.pay_follow = Some(val()?.into()),
            "script" => a.script = Some(val()?.into()),
            "shuffles" => a.shuffles = Some(val()?.into()),
            "lslog" => a.lslog = Some(val()?.into()),
            "policy" => a.policy = PolicyChoice::parse(&val()?)?,
            "view" => {
                let v = val()?;
                a.view = ViewMode::parse(&v)
                    .ok_or_else(|| format!("unknown --view {v}: expected masked or clairvoyant"))?;
            }
            "deal" => a.deal = DealMode::parse(&val()?)?,
            "check" => a.check = true,
            "format" => a.format = Some(card_facts::parse_format(&val()?)?),
            "min-deck-size" => {
                a.min_deck_size = Some(
                    val()?
                        .parse()
                        .map_err(|_| "--min-deck-size wants a number")?,
                );
            }
            "list-cards" => a.list = true,
            "facts-table" => a.facts_table = true,
            "resolve" => a.resolve = Some(val()?.into()),
            "kinds" => a.kinds = true,
            "self-check" => a.self_check = true,
            "only" => a.only = Some(val()?.into()),
            "ops" => a.ops = Some(val()?),
            "ops-reps" => a.ops_reps = val()?.parse().ok(),
            "start" => {
                return Err("--start (scripted starts) is not supported by this driver".into());
            }
            _ => return Err(format!("unknown flag {raw}")),
        }
    }
    validate_args(&a)?;
    Ok(a)
}

pub(crate) fn validate_args(a: &Args) -> Result<(), String> {
    if a.seats != 2 && a.seats != 4 {
        return Err(format!("--seats {}: expected 2 or 4", a.seats));
    }
    let parity_mode = a.policy.is_canon()
        || a.trace.is_some()
        || a.start_out.is_some()
        || a.facts_out.is_some()
        || a.facts.is_some();
    if a.view == ViewMode::Clairvoyant && parity_mode {
        return Err(
            "--view=clairvoyant is not allowed in parity mode (canon-*, --trace, --start-out, --facts-out, --facts); parity runs are masked-only"
                .into(),
        );
    }
    if a.trace.is_some() && !a.policy.is_canon() {
        return Err(
            "--trace requires a canonical policy (canon-fixed, canon-random, or canon-heuristic)"
                .into(),
        );
    }
    if a.pay_trace && a.trace.is_none() {
        return Err("--pay-trace requires --trace (the `M` records go into the trace)".into());
    }
    if a.pay_follow.is_some() && !a.policy.is_canon() {
        return Err("--pay-follow requires a canonical policy (canon-fixed, canon-random, or canon-heuristic)".into());
    }
    if (a.script.is_some() || a.lslog.is_some() || a.shuffles.is_some()) && !a.policy.is_canon() {
        return Err(
            "--script, --shuffles and --lslog require a canonical policy (canon-fixed, canon-random, or canon-heuristic)"
                .into(),
        );
    }
    if (a.only.is_some() || a.ops.is_some()) && !a.policy.is_canon() {
        return Err("--only and --ops require a canonical policy".into());
    }
    if a.pay_trace && a.pay_follow.is_some() {
        return Err(
            "--pay-trace (leader) and --pay-follow (follower) are one run each; pick one".into(),
        );
    }
    card_facts::validate_modes([
        a.self_check,
        a.list,
        a.facts_table,
        a.check,
        a.format.is_some(),
        a.min_deck_size.is_some(),
        a.resolve.is_some(),
    ])?;
    Ok(())
}

type ParsedList = (List, Vec<Resolved>, Vec<(String, String)>);

fn read_list(names: &Names, path: &Path) -> Result<ParsedList, String> {
    let (_, lines) = names::read_list(names, path)?;
    let pairs = lines
        .iter()
        .filter_map(|r| r.oracle.clone().map(|o| (o, r.line.name.clone())))
        .collect();
    let list = names::list_of(&lines);
    Ok((list, lines, pairs))
}

/// Builds the expanded deck list (in file line order) as linked card ids.
fn expand_deck_ids(
    lines: &[Resolved],
    main: &[u16],
    commanders: &[u16],
    list: &List,
) -> Result<Vec<u16>, String> {
    let mut id_by_key: BTreeMap<String, u16> = BTreeMap::new();
    let mut main_it = main.iter().copied();
    for (key, count) in &list.main {
        for _ in 0..*count {
            if let Some(id) = main_it.next() {
                id_by_key.entry(key.clone()).or_insert(id);
            }
        }
    }
    for (key, &id) in list.commanders.iter().zip(commanders.iter()) {
        id_by_key.entry(key.clone()).or_insert(id);
    }
    let mut expanded = Vec::with_capacity(main.len() + commanders.len());
    for r in lines {
        let key = r.oracle.as_deref().unwrap_or(r.line.name.as_str());
        let Some(&id) = id_by_key.get(key) else {
            return Err(format!(
                "deck line '{}' missing linked card id",
                r.line.name
            ));
        };
        for _ in 0..r.line.count {
            expanded.push(id);
        }
    }
    Ok(expanded)
}

pub(crate) fn format_report_view(view: ViewMode) -> String {
    format!(",\"view\":\"{}\"", view.name())
}

fn missing(e: gx_bench::real::Missing) -> String {
    match e {
        gx_bench::real::Missing::Absent => gx_front::ogram::ABSENT.to_owned(),
        gx_bench::real::Missing::Broken(b) => b,
    }
}

fn pool() -> Result<(Pool, Names), String> {
    Ok((
        Pool::load().map_err(missing)?,
        names_cache::load().map_err(missing)?,
    ))
}

struct LoadedDeck {
    file_name: String,
    main: Vec<u16>,
    commanders: Vec<u16>,
    expanded: Vec<u16>,
}

fn load_decks(
    dir: &Path,
    seats: usize,
) -> Result<(gx_bench::real::RealBook, Vec<LoadedDeck>), String> {
    let files = deck_files(dir)?;
    if files.len() < seats {
        return Err(format!(
            "{}: need {seats} *.txt deck lists (found {})",
            dir.display(),
            files.len()
        ));
    }
    let (pool, names) = pool()?;
    let mut lists = Vec::with_capacity(seats);
    let mut resolved = Vec::with_capacity(seats);
    let mut file_names = Vec::with_capacity(seats);
    for f in &files[..seats] {
        let (list, lines, _) = read_list(&names, f)?;
        let fname = f
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        lists.push(list);
        resolved.push(lines);
        file_names.push(fname);
    }
    let linked = link::link(&pool, &lists).map_err(|r| {
        format!(
            "the decks do not link: {} cards refused ({})",
            r.cards.len(),
            r.by_reason.keys().cloned().collect::<Vec<_>>().join(", ")
        )
    })?;
    let mut decks = Vec::with_capacity(seats);
    for i in 0..seats {
        let expanded = expand_deck_ids(
            &resolved[i],
            &linked.decks[i],
            &linked.commanders[i],
            &lists[i],
        )?;
        decks.push(LoadedDeck {
            file_name: file_names[i].clone(),
            main: linked.decks[i].clone(),
            commanders: linked.commanders[i].clone(),
            expanded,
        });
    }
    Ok((linked.book, decks))
}

/// One `--digest` line; it names the game by its seed-list number.
fn format_digest_line(
    number: u64,
    turns: u32,
    lca: (u32, u32, u32),
    life: &[i32],
    winner: i8,
) -> String {
    let life_s = life
        .iter()
        .map(i32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{number}\t{turns}\t{}\t{}\t{}\t{life_s}\t{winner}\n",
        lca.0, lca.1, lca.2
    )
}

/// A leader's record file (XPAY2b `M` records, D13 `D` records), read once and searched by key;
/// no per-game file read and no hash table (design §4.2 step 1).
fn read_script<T>(
    path: Option<&Path>,
    parse: fn(&str) -> Result<T, String>,
) -> Result<Option<T>, String> {
    let Some(p) = path else {
        return Ok(None);
    };
    let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
    parse(&text)
        .map(Some)
        .map_err(|e| format!("{}: {e}", p.display()))
}

/// The facts table this run's decks give (when a flag or the policy needs it), and the one it
/// plays with: `--facts`, verified against its own, or its own.
fn facts_of(
    a: &Args,
    book: &gx_bench::real::RealBook,
    loaded: &[LoadedDeck],
) -> Result<(Option<FactsTable>, Option<FactsTable>), String> {
    let need_facts = a.facts_out.is_some()
        || a.facts.is_some()
        || matches!(a.policy, PolicyChoice::Canon(CanonKind::Heuristic));
    let own_facts = if need_facts {
        let deck_refs: Vec<(&str, &[u16])> = loaded
            .iter()
            .map(|d| (d.file_name.as_str(), d.expanded.as_slice()))
            .collect();
        Some(FactsTable::from_decks(&deck_refs, book))
    } else {
        None
    };
    let run_facts = if let Some(p) = &a.facts {
        let f = FactsTable::read_file(p)?;
        if let Some(own) = own_facts.as_ref() {
            f.verify_against(own)?;
        }
        Some(f)
    } else {
        own_facts.clone()
    };
    Ok((own_facts, run_facts))
}

fn run_utility(a: &Args) -> Result<Option<bool>, String> {
    if a.self_check {
        println!("{}", run_self_check()?);
        return Ok(Some(true));
    }
    if let Some(path) = a.resolve.as_deref() {
        print!("{}", card_facts::resolve_file(path)?);
        return Ok(Some(true));
    }
    if a.list {
        if a.facts_table {
            print!("{}", card_facts::list_cards_facts_table()?);
        } else {
            list_cards()?;
        }
        return Ok(Some(true));
    }
    if a.check {
        let dir = a.decks.as_deref().ok_or("--decks DIR is required")?;
        let opts = card_facts::CheckOpts {
            format: a.format,
            min_deck_size: a.min_deck_size,
        };
        let (out, clean) = card_facts::check_decks(dir, opts)?;
        print!("{out}");
        return Ok(Some(a.format.is_none() || clean));
    }
    Ok(None)
}

fn run(a: &Args) -> Result<bool, String> {
    if let Some(ok) = run_utility(a)? {
        return Ok(ok);
    }
    let dir = a.decks.as_deref().ok_or("--decks DIR is required")?;
    let games = a.games.ok_or("--games G is required")?;
    let seeds = read_seeds(a.seeds.as_deref(), games)?;
    let order = run_io::plan(a, games)?;
    let games = order.len() as u64;
    let script = read_script(a.pay_follow.as_deref(), PayScript::parse)?;
    let ls = read_script(a.script.as_deref(), Script::parse)?;
    canon_shuffle_follow::install(read_script(
        a.shuffles.as_deref(),
        canon_shuffle_follow::ShuffleScript::parse,
    )?);
    let (book, loaded) = load_decks(dir, a.seats)?;
    let (own_facts, run_facts) = facts_of(a, &book, &loaded)?;
    let has_cmd = a.seats > 2 || loaded.iter().any(|d| !d.commanders.is_empty());
    let (life, format) = if has_cmd {
        (40i32, FormatId::Commander as u8)
    } else {
        (20i32, FormatId::Legacy as u8)
    };
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let mut digest = String::new();
    let mut start_buf = String::new();
    let mut trace_body = String::new();
    let mut offer_body = String::new();
    let mut ls_run = RunLog::new(games);
    let mut fold = FNV1A_OFFSET;
    let mut tot = RunTotals::default();
    let mut kinds = (a.kinds || a.policy.is_canon()).then(Kinds::default);
    let mut buf = RunBuffers {
        script: script.as_ref(),
        ls: ls.as_ref(),
        lslog: a.lslog.is_some(),
        tot: &mut tot,
        fold: &mut fold,
        digest: &mut digest,
        start_buf: &mut start_buf,
        trace_body: &mut trace_body,
        offer_body: &mut offer_body,
        ls_run: &mut ls_run,
        kinds: kinds.as_mut(),
    };
    let c0 = cpu_ns();
    for &game_idx in &order {
        let number = seeds[(game_idx % seeds.len() as u64) as usize];
        let rot = (game_idx as usize) % a.seats;
        let seat_decks: Vec<SeatDeck<'_>> = (0..a.seats)
            .map(|s| {
                let ld = &loaded[(s + rot) % a.seats];
                SeatDeck {
                    file_name: &ld.file_name,
                    main: &ld.main,
                    commanders: &ld.commanders,
                    expanded: &ld.expanded,
                }
            })
            .collect();
        run_one_game(
            a,
            (&mut g, &mut d, &mut x),
            &book,
            run_facts.as_ref(),
            (game_idx as u32, number, life, format),
            &seat_decks,
            &mut buf,
        )?;
    }
    // D13: a script written for another deal stops the run by name instead of
    // comparing two different games. The header's start digest is this run's
    // only once every start line is written, so the check is here.
    if let Some(s) = ls.as_ref() {
        s.verify(&sha256_hex(start_buf.as_bytes()), a.seats)?;
    }
    if let Some(p) = &a.lslog {
        ls_run.write(p, ls.as_ref())?;
    }
    let cpu = match (c0, cpu_ns()) {
        (Some(a), Some(b)) => format!(",\"cpu_s\":{:.9}", b.saturating_sub(a) as f64 / 1e9),
        _ => String::new(),
    };
    write_outputs(
        a,
        &digest,
        &start_buf,
        own_facts.as_ref(),
        &trace_body,
        &offer_body,
    )?;
    print_report(a, games, &tot, &cpu, fold, kinds.as_ref());
    Ok(true)
}

struct RunBuffers<'a> {
    /// `--pay-follow`: the leader's `M` records, shared by every game.
    script: Option<&'a PayScript>,
    /// `--script`: the leader's `D` records, shared by every game.
    ls: Option<&'a Script>,
    /// `--lslog`: whether the run writes the answer log at all.
    lslog: bool,
    tot: &'a mut RunTotals,
    fold: &'a mut u64,
    digest: &'a mut String,
    start_buf: &'a mut String,
    trace_body: &'a mut String,
    /// XPAY5: the follower's offered-set differences, written beside the trace
    /// as `<trace>.offer.tsv` (one `g k seat leader-only follower-only` line).
    offer_body: &'a mut String,
    /// D13: the follower's `L` rows and what its statuses counted.
    ls_run: &'a mut RunLog,
    kinds: Option<&'a mut Kinds>,
}

/// Plays game `game_idx`, numbered `number` by the seed list. The list names
/// game numbers: the game is dealt, and its seats seeded, from
/// `game_seed(NUMBERED, number)` (`docs/seeding.md`, #6238), never the raw
/// number, so no two seats of a numbered series share a stream. The start line
/// carries that game seed, so every follower draws the same streams from it;
/// the digest line keeps the number.
fn run_one_game<P: Program>(
    a: &Args,
    state: (&mut St, &mut Dv, &mut Scratch),
    book: &P,
    facts: Option<&FactsTable>,
    meta: (u32, u64, i32, u8),
    seat_decks: &[SeatDeck<'_>],
    out: &mut RunBuffers<'_>,
) -> Result<(), String> {
    let (g, d, x) = state;
    let (game_idx, number, life, format) = meta;
    let seed = game_seed(NUMBERED, number);
    match &a.policy {
        PolicyChoice::Canon(ck) => {
            let cfg = CanonRunCfg {
                game_idx,
                seed,
                policy: *ck,
                life,
                format,
                record_trace: a.trace.is_some(),
                verbose: a.trace_verbose,
                pay_trace: a.pay_trace,
                pay_follow: out.script,
                ls: out.ls,
                lslog: out.lslog,
                max_turns: MAX_TURNS,
                max_decisions: MAX_DECISIONS,
                seats: seat_decks,
                facts,
            };
            if xe_ops::installed() {
                // An unmeasured first play counts the game's canonical decisions.
                xe_ops::set_stops(None);
                let n = play_canon_with(g, d, x, book, &cfg, a.deal, None)?.canon;
                xe_ops::set_stops(Some(n));
            }
            let r = play_canon_with(g, d, x, book, &cfg, a.deal, out.kinds.as_deref_mut())?;
            out.tot.turns += u64::from(r.turns);
            out.tot.decisions += u64::from(r.canon);
            out.tot.canon += u64::from(r.canon);
            out.tot.native += u64::from(r.native);
            out.tot.elided += u64::from(r.elided);
            out.tot.stalls += u64::from(r.stalled);
            out.tot.lands += u64::from(r.lands);
            out.tot.casts += u64::from(r.casts);
            out.tot.attackers += u64::from(r.attackers);
            out.tot.pay += u64::from(r.pay);
            out.tot.pay_unknown += u64::from(r.pay_unknown);
            out.tot.pay_policy_diff += u64::from(r.pay_policy_diff);
            out.tot.pay_offer_diff += u64::from(r.pay_offer_diff);
            *out.fold = fnv1a64_update(*out.fold, &r.rolling.to_le_bytes());
            out.start_buf.push_str(&r.start_line);
            out.start_buf.push('\n');
            if a.trace.is_some() {
                out.trace_body.push_str(&r.trace_lines);
            }
            if !r.offer_lines.is_empty() {
                out.offer_body.push_str(&r.offer_lines);
                out.offer_body.push('\n');
            }
            if out.lslog {
                out.ls_run.add(&r.ls_lines, r.ls_counts, r.canon);
            }
            *out.digest += &format_digest_line(
                number,
                r.turns,
                (r.lands, r.casts, r.attackers),
                &r.life[..a.seats],
                r.winner,
            );
        }
        PolicyChoice::Native(name) => {
            let cfg = NativeRunCfg {
                game_idx,
                seed,
                life,
                format,
                policy_name: name,
                view: a.view,
                seats: seat_decks,
            };
            let r = play_native_game_with(g, d, x, book, &cfg, a.deal, out.kinds.as_deref_mut())?;
            out.tot.turns += u64::from(r.turns);
            out.tot.decisions += r.decisions;
            out.tot.native += r.decisions;
            out.tot.stalls += u64::from(r.stalled);
            out.tot.lands += u64::from(r.lands);
            out.tot.casts += u64::from(r.casts);
            out.tot.attackers += u64::from(r.attackers);
            out.start_buf.push_str(&r.start_line);
            out.start_buf.push('\n');
            *out.digest += &format_digest_line(
                number,
                r.turns,
                (r.lands, r.casts, r.attackers),
                &r.life[..a.seats],
                r.winner,
            );
        }
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match parse(&argv).and_then(|a| run(&a)) {
        Ok(true) => std::process::ExitCode::SUCCESS,
        Ok(false) => std::process::ExitCode::FAILURE,
        Err(e) => {
            eprintln!("xengine: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
gx_alloc::install!(root);

#[cfg(test)]
#[path = "xengine/card_facts_tests.rs"]
mod card_facts_tests;

#[cfg(test)]
#[path = "xengine/deal_tests.rs"]
mod deal_tests;

#[cfg(test)]
#[path = "xengine/seed_tests.rs"]
mod seed_tests;

#[cfg(test)]
mod tests {
    #[test]
    fn xengine_self_checks() {
        let msg = super::self_check::run_self_check().expect("self-check failed");
        assert!(msg.contains("PASS"), "{msg}");
    }
}
