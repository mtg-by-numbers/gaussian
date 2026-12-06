//! `leaf_screen`: score a leaf formula against what happened, offline (LEAF-2).
//!
//! The paired harness (`gx_run::pair`) says whether a search seat wins more;
//! it needs hundreds of games per arm. This screen asks the two questions a
//! leaf can be asked directly, on thousands of positions in minutes:
//!
//! - **calibration**: are a position's shares right about who goes on to win
//!   (Brier score and log loss against the game's outcome);
//! - **discrimination**: at a searched point, does the leaf rank the candidate
//!   answers the way games played out from each of them do (top-1 agreement,
//!   regret, Kendall tau).
//!
//! It is report-only: no gate, no CI job, and its rows live under `target/`.
//!
//! ```sh
//! leaf_screen --seeds 1..10 --arms plain,played,w1.0.3.1.2,played+settle --commit SHA
//!             [--policy hbot] [--every 25] [--sib-every 12] [--sib-max 8] [--playouts 8]
//!             [--playout-cap 6000] [--cap 20000] [--lists DIR] [--standins true] [--out PATH]
//!             [--signals true] [--playout-policy NAME] [--search ARM[,ARM...]]
//! ```
//!
//! No log is read: a game is a pure function of its decks, its seed and its
//! policies, so the screen plays each seed again with `--policy` at every seat
//! (`gx-policy`'s decision records hold summaries, never a position).
//!
//! # What is scored
//!
//! Every `--every`-th decision of a game, each arm's leaf of the position is a
//! calibration row; the game's outcome (each seat's win share, as `pair`
//! scores it) is attached at its end.
//!
//! Every `--sib-every`-th searched point (`gx_search::sim::walk::searched`), up
//! to `--sib-max` a game, is a sibling row. Its candidates are the policy's own
//! answer, then the other listed answers in ascending code order, mana
//! abilities left out, six at most. For each candidate the game is copied and
//! the candidate applied; each arm's value for the answering seat there is the
//! prediction. The truth is that seat's mean win share over `--playouts`
//! worlds: the position redealt by what the seat may know (the search's own
//! redeal), the candidate applied, and the policy playing to the end. The r-th
//! world is the same for every candidate of a point, so two candidates are
//! compared under the same hidden cards and the same draws. The playouts are
//! labels, never a seat's input. `--playout-policy` names the policy that
//! plays the playouts (by default `--policy`; the game itself and every
//! `+settle` arm keep `--policy`).
//!
//! `--search ARM` (a `pair` search arm name, several by comma) runs that
//! search at each sibling point for the answering seat and writes its choice
//! and that choice's truth beside the leaf arms (see `search`); with neither
//! flag the rows are what they were.
//!
//! An arm is `plain`, `played` or a weight row `w<life>.<hand>.<permanents>.
//! <stats>.<commander>` (as `pair`'s suffix), optionally `+settle`: the policy
//! answers on until the stack is empty before the leaf is read.
//!
//! With `--signals true` each calibration position also writes the leaf's six
//! signals, seat by seat, before and after a settle: the rows a weight row
//! is fitted to offline.
//!
//! Output: one JSON line per row, in (seed, decision) order; the same seeds
//! give the same bytes.

gx_alloc::install!();

mod metrics;
mod search;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use game::{Live, N, Tables};
use gx_core::control::Decision;
use gx_core::legal::{class, class_of};
use gx_policy::seed;
use gx_run::pair::{arm, game, search_arm, stats};
use gx_search::determinise::Redeal;
use gx_search::sim::leaf::{Leaf, POT, signals, value_with};
use gx_search::sim::walk::searched;
use gx_state::scratch::n4::Scratch;
use gx_state::zone;
use metrics::Mean;

/// The candidates of a sibling row, as the tree keeps at most.
const MAX_CANDIDATES: usize = 6;
/// Decisions a `+settle` arm answers before it scores where it is.
const SETTLE_CAP: u32 = 256;
/// The chance stream of the screen's playouts (`gx_policy::seed`'s tags are
/// eight ASCII bytes; this one is the screen's own).
const PLAYOUT: u64 = u64::from_be_bytes(*b"scrnplay");

const USAGE: &str = "\
usage: leaf_screen --seeds A..B --arms ARM[,ARM...] --commit SHA
                   [--policy NAME] [--every N] [--sib-every N] [--sib-max N] [--playouts R]
                   [--playout-cap N] [--cap N] [--lists DIR] [--standins true] [--out PATH]
                   [--signals true] [--playout-policy NAME] [--search ARM[,ARM...]]

  --arms      plain, played or w<life>.<hand>.<permanents>.<stats>.<commander>, each optionally +settle
  --policy    the policy at every seat and in every playout (hbot)
  --every     a calibration row every N decisions (25)
  --sib-every a sibling row every N searched points (12); --sib-max a game (8)
  --playouts  worlds played out from each candidate (8), capped at --playout-cap decisions (6000)
  --playout-policy  the policy that plays the playouts (--policy)
  --search    pair search arms (search-tree-25, ...) asked at each sibling point (none)";

/// One leaf formula to screen.
#[derive(Clone, Debug, PartialEq)]
struct ArmSpec {
    name: String,
    leaf: Leaf,
    settle: bool,
}

/// `plain`, `played` or `w<row>`, optionally `+settle`.
fn arm_spec(text: &str) -> Result<ArmSpec, String> {
    let (base, settle) = match text.strip_suffix("+settle") {
        Some(b) => (b, true),
        None => (text, false),
    };
    // A weight row is read by `pair`'s own arm grammar, so the two examples
    // cannot disagree about what `w1.0.3.1.2` means.
    let row = || match search_arm::spec(&format!("search-tree-1-{base}")) {
        Some(Ok((_, cfg, _))) => Some(cfg.leaf),
        _ => None,
    };
    let leaf = match base {
        "plain" => Some(Leaf::Plain),
        "played" => Some(Leaf::Played),
        _ if base.starts_with('w') => row(),
        _ => None,
    }
    .ok_or_else(|| format!("--arms {text}: plain, played or w<a>.<b>.<c>.<d>.<e>"))?;
    Ok(ArmSpec {
        name: text.to_owned(),
        leaf,
        settle,
    })
}

/// The parsed arguments.
struct Args {
    seeds: (u64, u64),
    arms: Vec<ArmSpec>,
    commit: String,
    policy: String,
    every: u64,
    sib_every: u64,
    sib_max: u32,
    playouts: u32,
    playout_cap: u64,
    cap: u64,
    lists: Option<PathBuf>,
    standins: bool,
    signals: bool,
    out: Option<PathBuf>,
    /// `--playout-policy`; `None` plays the playouts with `policy`.
    playout_policy: Option<String>,
    search: Vec<search::Spec>,
}

impl Args {
    /// The policy that plays the truth playouts.
    fn playout(&self) -> &str {
        self.playout_policy.as_deref().unwrap_or(&self.policy)
    }
}

fn count<T: std::str::FromStr>(flag: &str, value: &str) -> Result<T, String> {
    value
        .parse()
        .map_err(|_| format!("{flag} {value}: not a count"))
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut a = Args {
        seeds: (0, 0),
        arms: Vec::new(),
        commit: String::new(),
        policy: "hbot".to_owned(),
        every: 25,
        sib_every: 12,
        sib_max: 8,
        playouts: 8,
        playout_cap: 6000,
        cap: 20_000,
        lists: None,
        standins: false,
        signals: false,
        out: None,
        playout_policy: None,
        search: Vec::new(),
    };
    let mut seeds = None;
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        let value = args
            .get(i + 1)
            .ok_or_else(|| format!("{flag}: a value follows\n{USAGE}"))?;
        match flag {
            "--seeds" => {
                let (lo, hi) = value
                    .split_once("..")
                    .ok_or_else(|| format!("--seeds {value}: expected A..B"))?;
                let (lo, hi): (u64, u64) = (count(flag, lo)?, count(flag, hi)?);
                if hi < lo {
                    return Err(format!("--seeds {value}: B is before A"));
                }
                seeds = Some((lo, hi));
            }
            "--arms" => a.arms = value.split(',').map(arm_spec).collect::<Result<_, _>>()?,
            "--commit" => a.commit = value.clone(),
            "--policy" => a.policy = value.clone(),
            "--every" => a.every = count::<u64>(flag, value)?.max(1),
            "--sib-every" => a.sib_every = count::<u64>(flag, value)?.max(1),
            "--sib-max" => a.sib_max = count(flag, value)?,
            "--playouts" => a.playouts = count::<u32>(flag, value)?.max(1),
            "--playout-cap" => a.playout_cap = count(flag, value)?,
            "--cap" => a.cap = count(flag, value)?,
            "--lists" => a.lists = Some(PathBuf::from(value)),
            "--standins" => a.standins = value == "true",
            "--signals" => a.signals = value == "true",
            "--out" => a.out = Some(PathBuf::from(value)),
            "--playout-policy" => a.playout_policy = Some(value.clone()),
            "--search" => {
                a.search = value
                    .split(',')
                    .map(search::spec)
                    .collect::<Result<_, _>>()?;
            }
            other => return Err(format!("{other}: not an option\n{USAGE}")),
        }
        i += 2;
    }
    a.seeds = seeds.ok_or_else(|| format!("--seeds A..B is required\n{USAGE}"))?;
    if a.commit.is_empty() || a.arms.is_empty() {
        return Err(format!("--commit and --arms are required\n{USAGE}"));
    }
    Ok(a)
}

/// The result path: under `target/`, never a tracked file.
fn out_path(a: &Args) -> Result<PathBuf, String> {
    let path = a.out.clone().unwrap_or_else(|| {
        PathBuf::from(format!("target/screen/{}-{}.jsonl", a.seeds.0, a.seeds.1))
    });
    if !path
        .components()
        .any(|c| c.as_os_str() == std::ffi::OsStr::new("target"))
    {
        return Err(format!(
            "--out {}: a result file lives under target/ (a result is never committed)",
            path.display()
        ));
    }
    Ok(path)
}

/// Four fresh arms of policy `name`, reset for `seed`.
fn policies<'p>(
    name: &str,
    t: &'p Tables,
    seed: u64,
) -> Result<[Box<dyn arm::Arm + 'p>; N], String> {
    let policies = gx_policy::Policies::builtin();
    let mut arms = arm::table(&policies, name, name, 0, &t.book, &t.facts)?;
    for (s, p) in arms.iter_mut().enumerate() {
        p.reset(seed, s as u8);
    }
    Ok(arms)
}

/// A copy of `live`; with `settle`, fresh policies answer on the copy until
/// the stack is empty (or the game is over, stalls, or [`SETTLE_CAP`]
/// decisions pass).
fn copy_of(a: &Args, t: &Tables, seed: u64, live: &Live, settle: bool) -> Live {
    let mut copy = live.fork();
    if settle
        && !copy.over
        && let Ok(mut pols) = policies(&a.policy, t, seed)
    {
        for _ in 0..SETTLE_CAP {
            if copy.g.zone_slots(zone::stack(N)).is_empty() {
                break;
            }
            let codes = copy.codes(t);
            if codes.is_empty() {
                break;
            }
            let seat = usize::from(copy.dec.answerer);
            let i = copy.ask(t, seed, &mut *pols[seat], &codes);
            if !matches!(copy.apply(t, i), Ok(true)) {
                break;
            }
        }
    }
    copy
}

/// `spec`'s shares at `live`, as fractions of the pot; a `+settle` arm scores
/// the settled copy.
fn shares(a: &Args, t: &Tables, seed: u64, live: &Live, spec: &ArmSpec) -> [f64; N] {
    let mut copy = copy_of(a, t, seed, live, spec.settle);
    let mut x = Box::new(Scratch::ZERO);
    let v = value_with(&copy.g, &mut copy.d, &t.book, &mut x, spec.leaf);
    core::array::from_fn(|s| v[s] as f64 / POT as f64)
}

/// `--signals true`: one row of the leaf's six signals at `live` (`x`) and at
/// its settled copy (`xs`), seat by seat, with the mask of the seats that
/// left. A weight row can then be fitted to the outcomes offline; the row is
/// what `leaf::mix` reads, before any weight.
fn signal_row(a: &Args, t: &Tables, seed: u64, live: &Live, text: &mut String) {
    let _ = write!(
        text,
        "{{\"t\":\"g\",\"seed\":{seed},\"k\":{},\"left\":{},\"over\":{}",
        live.decisions,
        live.played().left,
        live.over
    );
    for (key, settle) in [("x", false), ("xs", true)] {
        let mut copy = copy_of(a, t, seed, live, settle);
        let mut x = Box::new(Scratch::ZERO);
        let g = signals(&copy.g, &mut copy.d, &t.book, &mut x);
        let _ = write!(text, ",\"{key}\":[");
        for (i, v) in [g.life, g.hand, g.permanents, g.stats, g.commander, g.stack]
            .iter()
            .enumerate()
        {
            let sep = if i > 0 { "," } else { "" };
            let _ = write!(text, "{sep}{v:?}");
        }
        text.push(']');
    }
    text.push_str("}\n");
}

/// The candidates of a sibling row: `base` first, then the other listed
/// answers in ascending code order, mana abilities left out, six at most.
fn candidates(codes: &[u32], base: u16) -> Vec<u16> {
    let mut rest: Vec<u16> = (0..codes.len() as u16)
        .filter(|&i| i != base && class_of(codes[usize::from(i)]) != class::MANA)
        .collect();
    rest.sort_by_key(|&i| codes[usize::from(i)]);
    let mut out = vec![base];
    out.extend(rest.into_iter().take(MAX_CANDIDATES - 1));
    out
}

/// The truth of each candidate at `live`: the answering seat's mean win share
/// over `--playouts` worlds. A world is the position redealt by what that seat
/// may know (`gx_search::determinise`, the search's own worlds), so the mean is
/// over the cards the seat cannot see; in each world every candidate is applied
/// to a copy and `--playout-policy` plays the copy to the end. The r-th world is the
/// same for every candidate, so two candidates are compared under the same
/// hidden cards and the same draws. A world the redeal refuses, one whose
/// legal list is not the position's, and a playout that stalls are left out;
/// a candidate's entry is `None` when it has no playout left.
fn truths(a: &Args, t: &Tables, seed: u64, live: &mut Live, cands: &[u16]) -> Vec<Option<f64>> {
    let seat = usize::from(live.dec.answerer);
    let listed = live.codes(t);
    let mut redeal = Redeal::new();
    let mut means = vec![Mean::default(); cands.len()];
    for r in 0..a.playouts {
        let ws = seed::stream(seed::child(seed, PLAYOUT), live.decisions, u64::from(r));
        let mut world = live.fork();
        let dealt = redeal.world(
            &live.g,
            &live.d,
            &mut world.g,
            &mut world.d,
            live.dec.answerer,
            ws,
        );
        if dealt.is_err() || world.codes(t) != listed {
            continue;
        }
        for (c, &i) in cands.iter().enumerate() {
            let mut game = world.fork();
            let Ok(mut pols) = policies(a.playout(), t, seed) else {
                return vec![None; cands.len()];
            };
            let mut ok = game.apply(t, i).is_ok();
            let limit = game.decisions + a.playout_cap;
            while ok && !game.over && game.decisions < limit {
                let codes = game.codes(t);
                if codes.is_empty() {
                    ok = false;
                    break;
                }
                let s = usize::from(game.dec.answerer);
                let i = game.ask(t, seed, &mut *pols[s], &codes);
                ok = game.apply(t, i).is_ok();
            }
            if ok {
                means[c].add(stats::shares(&game.played())[seat]);
            }
        }
    }
    means.iter().map(Mean::get).collect()
}

/// What one run summed, per arm.
#[derive(Clone, Debug, Default)]
struct Sums {
    brier: Mean,
    log_loss: Mean,
    top1: Mean,
    regret: Mean,
    tau: Mean,
    spread: Mean,
}

fn list(v: &[f64]) -> String {
    let parts: Vec<String> = v.iter().map(|x| format!("{x:.6}")).collect();
    format!("[{}]", parts.join(","))
}

/// A search arm's pick at a sibling row: the candidates' truths, the chosen
/// edge's truth, whether that edge is outside the candidates.
type Pick = (Vec<f64>, Option<f64>, bool);

/// One seed: its rows appended to `rows`, its sums added to `sums`. `Err` is
/// a stalled game, with its reason; its rows are dropped.
fn screen(
    a: &Args,
    t: &Tables,
    seed: u64,
    rows: &mut String,
    sums: &mut [Sums],
    arms: &mut [search::Searcher<'_>],
) -> Result<(), String> {
    let mut pols = policies(&a.policy, t, seed)?;
    let mut live = Live::begin(t, seed)?;
    let mut text = String::new();
    // Calibration rows wait for the outcome: (decision, per-arm shares).
    let mut cal: Vec<(u64, Vec<[f64; N]>)> = Vec::new();
    let mut sib: Vec<Vec<(Vec<f64>, Vec<f64>)>> = vec![Vec::new(); a.arms.len()];
    let mut picks: Vec<Vec<Pick>> = vec![Vec::new(); arms.len()];
    let mut prev: Option<Decision> = None;
    let (mut points, mut taken) = (0u64, 0u32);
    while live.decisions < a.cap {
        let codes = live.codes(t);
        if codes.is_empty() {
            return Err(format!("no legal answer at decision {}", live.decisions));
        }
        if live.decisions.is_multiple_of(a.every) {
            let per_arm = a
                .arms
                .iter()
                .map(|s| shares(a, t, seed, &live, s))
                .collect();
            cal.push((live.decisions, per_arm));
            if a.signals {
                signal_row(a, t, seed, &live, &mut text);
            }
        }
        let seat = usize::from(live.dec.answerer);
        let base = live.ask(t, seed, &mut *pols[seat], &codes);
        let last = prev.replace(live.dec);
        if searched(&live.dec, last.map(|p| (p.kind, p.answerer, p.frame))) {
            points += 1;
            let cands = candidates(&codes, base);
            if points.is_multiple_of(a.sib_every) && taken < a.sib_max && cands.len() >= 2 {
                taken += 1;
                // Each search arm's choice; one outside the candidates is
                // played out as an extra edge after them.
                let choices: Vec<u16> = arms
                    .iter_mut()
                    .map(|s| s.choose(t, seed, &live, last.as_ref(), &codes))
                    .collect();
                let (at, extra) = search::place(&cands, &choices);
                let edges: Vec<u16> = cands.iter().chain(&extra).copied().collect();
                let all = truths(a, t, seed, &mut live, &edges);
                let truths: Vec<f64> = all[..cands.len()]
                    .iter()
                    .copied()
                    .collect::<Option<_>>()
                    .unwrap_or_default();
                let mut preds: Vec<Vec<f64>> = vec![Vec::new(); a.arms.len()];
                let mut stacked = 0u32;
                for &i in &cands {
                    let mut edge = live.fork();
                    if truths.is_empty() || edge.apply(t, i).is_err() {
                        break;
                    }
                    if !edge.over && !edge.g.zone_slots(zone::stack(N)).is_empty() {
                        stacked += 1;
                    }
                    for (k, spec) in a.arms.iter().enumerate() {
                        preds[k].push(shares(a, t, seed, &edge, spec)[seat]);
                    }
                }
                if truths.len() >= 2 && preds.iter().all(|p| p.len() == truths.len()) {
                    let _ = write!(
                        text,
                        "{{\"t\":\"s\",\"seed\":{seed},\"k\":{},\"seat\":{seat},\"stacked\":{stacked},\"truth\":{}",
                        live.decisions,
                        list(&truths)
                    );
                    for (k, spec) in a.arms.iter().enumerate() {
                        let _ = write!(text, ",\"{}\":{}", spec.name, list(&preds[k]));
                        sib[k].push((preds[k].clone(), truths.clone()));
                    }
                    for (k, s) in arms.iter().enumerate() {
                        let v = all[at[k]];
                        let shown = v.map_or_else(|| "null".to_owned(), |x| format!("{x:.6}"));
                        let _ = write!(
                            text,
                            ",\"{}\":{{\"i\":{},\"v\":{shown}}}",
                            s.spec.name, at[k]
                        );
                        picks[k].push((truths.clone(), v, at[k] >= cands.len()));
                    }
                    text.push_str("}\n");
                }
            }
        }
        if !live.apply(t, base)? {
            break;
        }
    }
    let y = stats::shares(&live.played());
    let _ = writeln!(
        text,
        "{{\"t\":\"y\",\"seed\":{seed},\"decisions\":{},\"over\":{},\"y\":{}}}",
        live.decisions,
        live.over,
        list(&y)
    );
    for (k_dec, per_arm) in &cal {
        for (k, spec) in a.arms.iter().enumerate() {
            sums[k].brier.add(metrics::brier(&per_arm[k], &y));
            sums[k].log_loss.add(metrics::log_loss(&per_arm[k], &y));
            let _ = writeln!(
                text,
                "{{\"t\":\"c\",\"seed\":{seed},\"k\":{k_dec},\"arm\":\"{}\",\"p\":{}}}",
                spec.name,
                list(&per_arm[k])
            );
        }
    }
    for (k, rows_k) in sib.iter().enumerate() {
        for (pred, truth) in rows_k {
            if let Some(b) = metrics::top1(pred, truth) {
                sums[k].top1.add(if b { 1.0 } else { 0.0 });
            }
            if let Some(r) = metrics::regret(pred, truth) {
                sums[k].regret.add(r);
            }
            if let Some(x) = metrics::tau(pred, truth) {
                sums[k].tau.add(x);
            }
            let (lo, hi) = pred
                .iter()
                .fold((f64::MAX, f64::MIN), |(lo, hi), &x| (lo.min(x), hi.max(x)));
            sums[k].spread.add(hi - lo);
        }
    }
    for (s, p) in arms.iter_mut().zip(&picks) {
        for (truth, v, outside) in p {
            s.sums.add(truth, *v, *outside);
        }
    }
    rows.push_str(&text);
    Ok(())
}

fn show(m: &Mean) -> String {
    m.get()
        .map_or_else(|| "none".to_owned(), |x| format!("{x:.4}"))
}

fn run(a: &Args) -> Result<(), String> {
    let t = match &a.lists {
        Some(dir) => game::lists(Path::new(dir), a.standins)?,
        None => game::fixed()?,
    };
    let mut rows = String::new();
    let mut sums = vec![Sums::default(); a.arms.len()];
    if a.playout_policy.is_some() {
        // A name the registry lacks is refused here, not as a silent row loss.
        policies(a.playout(), &t, a.seeds.0)?;
    }
    let mut arms: Vec<search::Searcher<'_>> = a
        .search
        .iter()
        .map(|s| search::Searcher::new(s, &t))
        .collect();
    let mut stalled = 0u32;
    for seed in a.seeds.0..=a.seeds.1 {
        if let Err(why) = screen(a, &t, seed, &mut rows, &mut sums, &mut arms) {
            eprintln!("leaf_screen: seed {seed}: excluded, {why}");
            stalled += 1;
        }
    }
    // The last row says what was run; the measures are recomputed from the
    // rows by whatever merges several runs.
    let _ = write!(
        rows,
        "{{\"t\":\"summary\",\"commit\":\"{}\",\"policy\":\"{}\",\"seeds\":[{},{}],\"stalled\":{stalled}",
        a.commit, a.policy, a.seeds.0, a.seeds.1
    );
    rows.push_str(&search::summary(a.playout_policy.as_deref(), &a.search));
    rows.push_str("}\n");
    for (spec, s) in a.arms.iter().zip(&sums) {
        println!(
            "leaf_screen: {}: {} positions, brier {} (equal shares 0.75), log loss {} (ln 4 = 1.3863); {} points, top-1 {}, regret {}, tau {}, spread {}",
            spec.name,
            s.brier.count(),
            show(&s.brier),
            show(&s.log_loss),
            s.top1.count(),
            show(&s.top1),
            show(&s.regret),
            show(&s.tau),
            show(&s.spread)
        );
    }
    for s in &arms {
        println!("leaf_screen: {}: {}", s.spec.name, s.sums.line());
    }
    let path = out_path(a)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    std::fs::write(&path, rows).map_err(|e| format!("{}: {e}", path.display()))?;
    println!(
        "leaf_screen: seeds {}..{}, {stalled} stalled -> {}",
        a.seeds.0,
        a.seeds.1,
        path.display()
    );
    Ok(())
}

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let args = match parse(&argv) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("leaf_screen: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_search::sim::leaf::Weights;

    #[test]
    fn an_arm_is_a_named_leaf_or_a_weight_row() {
        assert_eq!(arm_spec("plain").unwrap().leaf, Leaf::Plain);
        let s = arm_spec("played+settle").unwrap();
        assert_eq!((s.leaf, s.settle), (Leaf::Played, true));
        let s = arm_spec("w1.0.3.1.2").unwrap();
        let want = Weights {
            hand: 0,
            ..Weights::PLAYED
        };
        assert_eq!((s.leaf, s.settle), (Leaf::Weighted(want), false));
        assert_eq!(
            arm_spec("w1.2.1.1.2").unwrap().leaf.weights(),
            Weights::PLAIN
        );
        // A sixth entry is the stack weight (LEAF-3); a seventh is refused.
        let six = arm_spec("w1.2.1.1.2.4").unwrap().leaf.weights();
        assert_eq!(
            six,
            Weights {
                stack: 4,
                ..Weights::PLAIN
            }
        );
        assert_eq!(
            arm_spec("w1.2.3.1.2.2").unwrap().leaf.weights(),
            Weights::COUNTED
        );
        // a sixth entry is the stack weight (LEAF-3, #2304); a seventh is refused
        assert!(arm_spec("w1.2.3.1.2.0").is_ok());
        for bad in [
            "",
            "leaf1",
            "w1.2.3.1",
            "w1.2.3.1.2.0.1",
            "w1.2.100.1.2",
            "w1..3.1.2",
            "plain+turn",
        ] {
            assert!(arm_spec(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn candidates_are_the_base_answer_then_ascending_codes_without_mana() {
        let mana = u32::from(class::MANA) << 24;
        let cast = u32::from(class::CAST) << 24;
        assert_eq!(class_of(mana), class::MANA, "the class is the top byte");
        // Index 3 is the base answer; index 1 is a mana ability.
        let codes = [cast | 9, mana | 1, cast | 2, 0, cast | 5];
        assert_eq!(candidates(&codes, 3), vec![3, 2, 4, 0]);
        // Six at most, the base first.
        let many: Vec<u32> = (0..10).map(|i| cast | (20 - i)).collect();
        assert_eq!(candidates(&many, 0), vec![0, 9, 8, 7, 6, 5]);
    }
}
