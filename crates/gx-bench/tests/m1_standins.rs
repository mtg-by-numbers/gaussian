//! M1 auto-sub acceptance: the four committed M1 Oracle-id lists, each card
//! the engine cannot run replaced by `standins::stand_in`, pass the Commander
//! deck check (CR 903.5a, 903.5b, 903.5c) and play four-seat games to the
//! end (CR 104) with zero stalls, zero armed allocations and deterministic
//! replay. Prints Oracle ids and counts only, never a name.
//!
//! ```sh
//! GX_ORACLE_REQUIRE=1 cargo test --release -p gx-bench --test tests m1_standins:: -- --ignored --nocapture 2>&1 | grep '^M1-standins'
//! ```

gx_alloc::install!();

use std::sync::OnceLock;

use gx_bench::real::Missing;
use gx_bench::real_cmdr::link::Pool;
use gx_bench::real_cmdr::names::{self, Line, Resolved};
use gx_bench::real_cmdr::playable::{Reporter, SeedRun, play};
use gx_bench::real_cmdr::standins::{Stock, StoodIn, stand_in};

const LISTS: [&str; 4] = ["001", "002", "004", "005"];
const TURNS: u32 = 240;
/// The lists are embedded, so the test reads no path at run time (a Bazel sandbox
/// holds only declared inputs; BUILD.bazel lists these as compile data).
const TEXTS: [&str; 4] = [
    include_str!("m1/001.ids.tsv"),
    include_str!("m1/002.ids.tsv"),
    include_str!("m1/004.ids.tsv"),
    include_str!("m1/005.ids.tsv"),
];

fn text(stem: &str) -> &'static str {
    TEXTS[LISTS.iter().position(|&s| s == stem).expect("an M1 list")]
}

/// One list's report before and after its stand-ins.
struct Table {
    stem: &'static str,
    compiled: u32,
    size: u32,
    stood: StoodIn,
    playable: bool,
    why: Vec<String>,
}

struct Data {
    pool: Pool,
    tables: Vec<Table>,
}

fn resolved(text: &str) -> Vec<Resolved> {
    names::ids_tsv(text)
        .into_iter()
        .enumerate()
        .map(|(row, (count, id, section))| Resolved {
            line: Line {
                count,
                name: String::new(),
                section,
                at: row as u32 + 1,
            },
            oracle: Some(id),
            by_name: false,
            disagree: false,
            nearest: Vec::new(),
        })
        .collect()
}

fn data() -> Option<&'static Data> {
    static DATA: OnceLock<Option<Data>> = OnceLock::new();
    DATA.get_or_init(|| {
        // `Pool::load` populates the lowered cache before `Stock::load` reads it.
        let pool = match Pool::load() {
            Ok(p) => p,
            Err(Missing::Absent) => return None,
            Err(Missing::Broken(b)) => panic!("{b}"),
        };
        let stock = match Stock::load(&pool) {
            Ok(s) => s,
            Err(Missing::Absent) => return None,
            Err(Missing::Broken(b)) => panic!("{b}"),
        };
        let tables = LISTS
            .iter()
            .map(|&stem| {
                let lines = resolved(text(stem));
                let before = Reporter::new(&pool).report(stem, &lines);
                let stood = stand_in(&lines, &pool, &stock);
                let after = Reporter::new(&pool).report(stem, &stood.lines);
                Table {
                    stem,
                    compiled: before.compiled,
                    size: before.size,
                    stood,
                    playable: after.playable(),
                    why: after.why(),
                }
            })
            .collect();
        Some(Data { pool, tables })
    })
    .as_ref()
}

fn skip() {
    println!("m1_standins: SKIP: {}", gx_front::ogram::ABSENT);
}

fn check_run(r: &SeedRun) -> Result<(), String> {
    let mut bad = Vec::new();
    // CR 104: the game ended (a draw counts as ended).
    if !r.over {
        bad.push(format!("not over (turns={})", r.turns));
    }
    if r.stalls != 0 {
        bad.push(format!("stalls={}", r.stalls));
    }
    if r.allocs != 0 {
        bad.push(format!("allocs={}", r.allocs));
    }
    if r.turns > TURNS {
        bad.push(format!("turns={} > {TURNS}", r.turns));
    }
    if bad.is_empty() {
        Ok(())
    } else {
        Err(format!("seed {}: {}", r.seed, bad.join(", ")))
    }
}

fn lists(d: &Data) -> Vec<gx_bench::real_cmdr::link::List> {
    d.tables
        .iter()
        .map(|t| names::list_of(&t.stood.lines))
        .collect()
}

fn run_seeds(d: &Data, seeds: &[u64]) -> Result<Vec<SeedRun>, String> {
    run_order(d, &LISTS, seeds)
}

/// [`run_seeds`] with the four seats' lists in `order` (a permutation of [`LISTS`]).
fn run_order(d: &Data, order: &[&str; 4], seeds: &[u64]) -> Result<Vec<SeedRun>, String> {
    let all = lists(d);
    let seated: Vec<_> = order
        .iter()
        .map(|o| all[LISTS.iter().position(|s| s == o).expect("an M1 list")].clone())
        .collect();
    let runs = play(&d.pool, &seated, seeds, TURNS)?;
    for r in &runs {
        check_run(r)?;
    }
    Ok(runs)
}

fn print_run(r: &SeedRun) {
    println!(
        "m1_standins: seed {} turns={} decisions={} casts={} commander_casts={} winners={:#06b} stalls=0 allocs=0",
        r.seed, r.turns, r.decisions, r.casts, r.commander_casts, r.winners
    );
}

#[test]
fn m1_lists_stand_in_and_pass_the_deck_check() {
    let Some(d) = data() else { return skip() };
    let Ok(stock) = Stock::load(&d.pool) else {
        return skip();
    };
    for (t, stem) in d.tables.iter().zip(LISTS) {
        assert!(t.stood.complete(), "{stem}: {:?}", t.stood.failures);
        assert!(t.playable, "{stem}: {:?}", t.why);
        // A stand-in is never counted as a compiled card, and every
        // non-compiling card has one.
        assert_eq!(
            t.compiled + t.stood.pairs.len() as u32,
            t.size,
            "{stem}: compiled + stood in != size"
        );
        let again = stand_in(&resolved(text(stem)), &d.pool, &stock);
        assert_eq!(again.pairs, t.stood.pairs, "{stem}: not deterministic");
        println!(
            "m1_standins: {} compiled={}/{} stood_in={} commander_stood_in={}",
            t.stem,
            t.compiled,
            t.size,
            t.stood.pairs.len(),
            if t.stood.commander { "yes" } else { "no" }
        );
        for p in &t.stood.pairs {
            println!(
                "m1_standins: {} stand-in {} {} {}",
                t.stem, p.blocked, p.stand_in, p.primary
            );
        }
    }
}

fn seed_plays(k: u64) {
    let Some(d) = data() else { return skip() };
    let runs = run_seeds(d, &[k]).unwrap_or_else(|e| panic!("{e}"));
    print_run(&runs[0]);
}

macro_rules! seed_tests {
    ($($name:ident: $k:expr,)*) => {
        $(
            #[test]
            fn $name() {
                seed_plays($k);
            }
        )*
    };
}

seed_tests! {
    m1_standins_seed_1_shard_a: 1,
    m1_standins_seed_2_shard_b: 2,
    m1_standins_seed_3_shard_c: 3,
    m1_standins_seed_4_shard_d: 4,
    m1_standins_seed_5_shard_e: 5,
    m1_standins_seed_6_shard_f: 6,
    m1_standins_seed_7_shard_g: 7,
    m1_standins_seed_8_shard_h: 8,
}

/// Soak classes (12-04): a fixed policy that re-picks an action the engine
/// correctly rolled back (CR 601.2h, 734.1) must still end the game, with the
/// rolled-back cast or attack declaration left alone for the rest of the turn.
fn order_plays(order: [&str; 4], seed: u64) {
    let Some(d) = data() else { return skip() };
    let runs = run_order(d, &order, &[seed]).unwrap_or_else(|e| panic!("{e}"));
    print_run(&runs[0]);
}

macro_rules! order_tests {
    ($($name:ident: $order:expr, $seed:expr,)*) => {
        $(
            #[test]
            fn $name() {
                order_plays($order, $seed);
            }
        )*
    };
}

order_tests! {
    // An escalate spell announced with several modes, too little mana, no ABANDON answer.
    m1_rollback_escalate_order_001_002_004_005_seed_11: ["001", "002", "004", "005"], 11,
    // The same class from another seat order, and a game that loops from turn 5.
    m1_rollback_escalate_order_002_004_005_001_seed_39: ["002", "004", "005", "001"], 39,
    // A cast the policy re-picked after the engine rolled it back, in one more seat order.
    m1_rollback_cast_order_004_005_001_002_seed_6: ["004", "005", "001", "002"], 6,
    // An any-colour source tapped for its first ability, the wrong colour.
    m1_rollback_any_colour_order_002_004_005_001_seed_26: ["002", "004", "005", "001"], 26,
    m1_rollback_any_colour_order_005_001_002_004_seed_14: ["005", "001", "002", "004"], 14,
    // The soak's attack-cost seed; it plays on origin/main too (the engine's own fix is SOAK-B2), a guard.
    m1_rollback_attack_cost_order_005_001_002_004_seed_32: ["005", "001", "002", "004"], 32,
}

fn verdict(d: &Data) -> Result<String, String> {
    let n: u64 = match std::env::var("GX_M1_SEEDS") {
        Ok(v) => v
            .parse()
            .unwrap_or_else(|_| panic!("GX_M1_SEEDS={v:?} is not a number")),
        Err(_) => 8,
    };
    let seeds: Vec<u64> = (1..=n).collect();
    let runs = run_seeds(d, &seeds)?;
    let replay = play(&d.pool, &lists(d), &[1], TURNS)?;
    if replay.first() != runs.first() {
        return Err("seed 1: second run differed from first run".to_owned());
    }
    let pairs: usize = d.tables.iter().map(|t| t.stood.pairs.len()).sum();
    let cmdr = d.tables.iter().filter(|t| t.stood.commander).count();
    let min = runs.iter().map(|r| r.turns).min().unwrap_or(0);
    let max = runs.iter().map(|r| r.turns).max().unwrap_or(0);
    Ok(format!(
        "games={n} finished={} stalls=0 allocs=0 standins={pairs} commander_standins={cmdr} turns={min}..{max} replay=equal",
        runs.iter().filter(|r| r.over).count()
    ))
}

#[test]
#[ignore = "M1 acceptance: run with --ignored"]
fn m1_standins_verdict() {
    let Some(d) = data() else { return skip() };
    match verdict(d) {
        Ok(line) => println!("M1-standins: PLAYS {line}"),
        Err(why) => {
            println!("M1-standins: FAILS: {why}");
            panic!("M1-standins failed: {why}");
        }
    }
}
