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
//!         --policy canon-heuristic --start-out start.jsonl \
//!         --facts-out facts.tsv --trace gaussian.trace
//! xengine --seats 2 --decks DIR --games G --seed-list FILE --digest FILE
//! xengine --self-check
//! xengine --check --decks DIR
//! xengine --list-cards
//! ```

#[path = "xengine/canon_adapter.rs"]
mod canon_adapter;
#[path = "xengine/canon_state.rs"]
mod canon_state;
#[path = "xengine/canon_view.rs"]
mod canon_view;
#[path = "xengine/native.rs"]
mod native;
#[path = "xengine/report.rs"]
mod report;
#[path = "xengine/self_check.rs"]
mod self_check;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use report::{RunTotals, print_report};

use gx_bench::real_cmdr::link::{self, List, Pool};
use gx_bench::real_cmdr::names::{self, Names, Resolved};
use gx_bench::transition::n4::{Dv, St};
use gx_oracle::canon::{FNV1A_OFFSET, fnv1a64_update};
use gx_oracle::trace::{Header, PayRole as TracePayRole, ViewMode as TraceViewMode};
use gx_policy::ViewMode;
use gx_prog::format::FormatId;
use gx_state::scratch::n4::Scratch;

use canon_adapter::PayScript;

use canon_adapter::{CanonKind, CanonRunCfg, play_canon};
use canon_state::SeatDeck;
use canon_view::FactsTable;
pub(crate) use native::{Kinds, NativeRunCfg, play_native_game};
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
    pub policy: PolicyChoice,
    pub view: ViewMode,
    pub check: bool,
    pub list: bool,
    pub kinds: bool,
    pub self_check: bool,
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
            "policy" => a.policy = PolicyChoice::parse(&val()?)?,
            "view" => {
                let v = val()?;
                a.view = ViewMode::parse(&v)
                    .ok_or_else(|| format!("unknown --view {v}: expected masked or clairvoyant"))?;
            }
            "check" => a.check = true,
            "list-cards" => a.list = true,
            "kinds" => a.kinds = true,
            "self-check" => a.self_check = true,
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
    if a.pay_trace && a.pay_follow.is_some() {
        return Err(
            "--pay-trace (leader) and --pay-follow (follower) are one run each; pick one".into(),
        );
    }
    Ok(())
}

/// The deck files of `dir`: its `*.txt`, sorted by name.
fn deck_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .collect();
    v.sort();
    Ok(v)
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

fn read_seeds(path: Option<&Path>, games: u64) -> Result<Vec<u64>, String> {
    let Some(p) = path else {
        return Ok((1..=games.max(1)).collect());
    };
    let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let v: Vec<u64> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            l.parse::<u64>()
                .map_err(|_| format!("{}: bad seed {l}", p.display()))
        })
        .collect::<Result<_, _>>()?;
    if v.is_empty() {
        return Err(format!("{}: empty seed list", p.display()));
    }
    Ok(v)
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
        Names::load().map_err(missing)?,
    ))
}

/// `--check`: one line per refused card of each deck.
fn check(dir: &Path) -> Result<(), String> {
    let (pool, names) = pool()?;
    for f in deck_files(dir)? {
        let stem = f
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (list, _, pairs) = read_list(&names, &f)?;
        let name_of = |line: &str| {
            pairs
                .iter()
                .find(|(o, _)| o == line)
                .map_or(line.to_owned(), |(_, n)| n.clone())
        };
        match link::link(&pool, core::slice::from_ref(&list)) {
            Ok(_) => {}
            Err(r) if r.cards.is_empty() => {
                for reason in r.by_reason.keys() {
                    println!("{stem}\t*\t{reason}");
                }
            }
            Err(r) => {
                for (card, reasons) in &r.cards {
                    println!("{stem}\t{}\t{}", name_of(card), reasons.join(","));
                }
            }
        }
    }
    Ok(())
}

/// `--list-cards`: every lowered card that compiles, with the facts a deck
/// builder sorts by.
fn list_cards() -> Result<(), String> {
    let dir = gx_front::ogram::default_dir().ok_or(gx_front::ogram::ABSENT)?;
    let rel = gx_front::ogram::Release::open(&dir).map_err(|e| format!("{e:?}"))?;
    let all = gx_front::lower::cached(&rel).map_err(|e| format!("{e:?}"))?;
    let st = gx_compile::filter::Subtypes::default();
    let mut out = String::new();
    for l in &all {
        if let Ok(row) = gx_compile::layout::compile(&l.card, &st) {
            let id = gx_compile::layout::identity_of(&[&l.card]);
            out += &format!(
                "{}\t{}\t{id}\t{}\t{}\n",
                l.name, row.mana_value, row.types, row.supertypes
            );
        }
    }
    print!("{out}");
    Ok(())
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

fn format_digest_line(
    seed: u64,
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
        "{seed}\t{turns}\t{}\t{}\t{}\t{life_s}\t{winner}\n",
        lca.0, lca.1, lca.2
    )
}

fn run(a: &Args) -> Result<(), String> {
    if a.self_check {
        println!("{}", run_self_check()?);
        return Ok(());
    }
    if a.list {
        return list_cards();
    }
    let dir = a.decks.as_deref().ok_or("--decks DIR is required")?;
    if a.check {
        return check(dir);
    }
    let games = a.games.ok_or("--games G is required")?;
    let seeds = read_seeds(a.seeds.as_deref(), games)?;
    // XPAY2b: the leader's `M` records, read once and searched by key; no
    // per-game file read and no hash table (design §4.2 step 1).
    let script = match a.pay_follow.as_deref() {
        Some(p) => {
            let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
            Some(PayScript::parse(&text).map_err(|e| format!("{}: {e}", p.display()))?)
        }
        None => None,
    };
    let (book, loaded) = load_decks(dir, a.seats)?;
    let need_facts = a.facts_out.is_some()
        || a.facts.is_some()
        || matches!(a.policy, PolicyChoice::Canon(CanonKind::Heuristic));
    let own_facts = if need_facts {
        let deck_refs: Vec<(&str, &[u16])> = loaded
            .iter()
            .map(|d| (d.file_name.as_str(), d.expanded.as_slice()))
            .collect();
        Some(FactsTable::from_decks(&deck_refs, &book))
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
    let mut fold = FNV1A_OFFSET;
    let mut tot = RunTotals::default();
    let mut kinds = (a.kinds || a.policy.is_canon()).then(Kinds::default);
    let mut buf = RunBuffers {
        script: script.as_ref(),
        tot: &mut tot,
        fold: &mut fold,
        digest: &mut digest,
        start_buf: &mut start_buf,
        trace_body: &mut trace_body,
        offer_body: &mut offer_body,
        kinds: kinds.as_mut(),
    };
    let c0 = cpu_ns();
    for game_idx in 0..games {
        let seed = seeds[(game_idx % seeds.len() as u64) as usize];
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
            (game_idx as u32, seed, life, format),
            &seat_decks,
            &mut buf,
        )?;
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
    Ok(())
}

struct RunBuffers<'a> {
    /// `--pay-follow`: the leader's `M` records, shared by every game.
    script: Option<&'a PayScript>,
    tot: &'a mut RunTotals,
    fold: &'a mut u64,
    digest: &'a mut String,
    start_buf: &'a mut String,
    trace_body: &'a mut String,
    /// XPAY5: the follower's offered-set differences, written beside the trace
    /// as `<trace>.offer.tsv` (one `g k seat leader-only follower-only` line).
    offer_body: &'a mut String,
    kinds: Option<&'a mut Kinds>,
}

fn run_one_game(
    a: &Args,
    state: (&mut St, &mut Dv, &mut Scratch),
    book: &gx_bench::real::RealBook,
    facts: Option<&FactsTable>,
    meta: (u32, u64, i32, u8),
    seat_decks: &[SeatDeck<'_>],
    out: &mut RunBuffers<'_>,
) -> Result<(), String> {
    let (g, d, x) = state;
    let (game_idx, seed, life, format) = meta;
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
                max_turns: MAX_TURNS,
                max_decisions: MAX_DECISIONS,
                seats: seat_decks,
                facts,
            };
            let r = play_canon(g, d, x, book, &cfg, out.kinds.as_deref_mut())?;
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
            *out.digest += &format_digest_line(
                seed,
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
            let r = play_native_game(g, d, x, book, &cfg, out.kinds.as_deref_mut())?;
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
                seed,
                r.turns,
                (r.lands, r.casts, r.attackers),
                &r.life[..a.seats],
                r.winner,
            );
        }
    }
    Ok(())
}

fn write_outputs(
    a: &Args,
    digest: &str,
    start_buf: &str,
    facts: Option<&FactsTable>,
    trace_body: &str,
    offer_body: &str,
) -> Result<(), String> {
    let commit = std::env::var("XENGINE_ENGINE_COMMIT").unwrap_or_else(|_| "unknown".into());
    if let Some(p) = &a.digest {
        std::fs::write(p, digest).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    if let Some(p) = &a.start_out {
        std::fs::write(p, start_buf).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    if let Some(p) = &a.facts_out
        && let Some(f) = facts
    {
        std::fs::write(p, f.format(&commit)).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    if let Some(p) = &a.trace {
        let start_sha = sha256_hex(start_buf.as_bytes());
        let mut out = String::with_capacity(trace_body.len() + 160);
        let hdr = Header {
            engine: "gaussian",
            commit: &commit,
            policy: a.policy.name(),
            view: match a.view {
                ViewMode::Masked => TraceViewMode::Masked,
                ViewMode::Clairvoyant => TraceViewMode::Clairvoyant,
            },
            start: &start_sha,
            seats: a.seats as u8,
            // XPAY2a: `--pay-trace` names gaussian the leader of each payment
            // window; `--pay-follow` names it the follower of a leader's `M`
            // records, so the header says which role wrote this trace.
            pay: if a.pay_trace {
                Some(TracePayRole::Lead)
            } else {
                a.pay_follow.as_ref().map(|_| TracePayRole::Follow)
            },
            ..Header::default()
        };
        let _ = hdr.write(&mut out);
        out.push('\n');
        out.push_str(trace_body);
        std::fs::write(p, out).map_err(|e| format!("{}: {e}", p.display()))?;
        // XPAY5: the offered-set differences go beside the trace, never into
        // it: they are report data, not a parity record. The header makes the
        // file self-describing even when the two sides agreed everywhere.
        if a.pay_follow.is_some() {
            let side = format!("{}.offer.tsv", p.display());
            let body = format!("#\tg\tk\tseat\tref-only-leader\tref-only-follower\n{offer_body}");
            std::fs::write(&side, body).map_err(|e| format!("{side}: {e}"))?;
        }
    }
    Ok(())
}

/// This thread's on-CPU nanoseconds (`/proc/self/schedstat`, first field).
fn cpu_ns() -> Option<u64> {
    std::fs::read_to_string("/proc/self/schedstat")
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

fn main() -> std::process::ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match parse(&argv).and_then(|a| run(&a)) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xengine: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
gx_alloc::install!();

#[cfg(test)]
mod tests {
    #[test]
    fn xengine_self_checks() {
        let msg = super::self_check::run_self_check().expect("self-check failed");
        assert!(msg.contains("PASS"), "{msg}");
    }
}
