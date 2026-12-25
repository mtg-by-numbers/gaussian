//! Whole games watched for actions the engine takes back and for one action
//! repeated without progress (CR 732.2a, 104.4b, 734.1; #6734, #6577, #6578).
//!
//! Two decks hold what makes a payment go wrong: mana creatures, sources that
//! tap other permanents, sacrifice outlets, convoke and delve
//! (`watched_decks.tsv`). A fixed set of two-player games between bots is
//! played under automatic payment, and every finding must be one of [`KNOWN`],
//! which may only shrink. `GX_WATCH_GAMES=N` plays N games of each table
//! instead, by hand, and prints every kind of finding without judging them.

gx_alloc::install!();

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use gx_bench::real_cmdr::link::{self, List};
use gx_bench::real_cmdr::stamp::Stamp;
use gx_encode::facts::CardFacts;
use gx_policy::Policies;
use gx_policy::watch::Counts;
use gx_prog::format::FormatId;
use gx_run::pair::arm;
use gx_run::pair::game::{Source, Tables};
use gx_run::watched::{self, Finding};
use gx_state::mutant::trial as place;

const DECKS: &str = include_str!("watched_decks.tsv");

/// The seats of each table: who sits where, and how many games it plays.
const TABLES: [([&str; 2], u64); 4] = [
    (["random", "random"], 20),
    (["hbot", "hbot"], 60),
    (["coverage", "heuristic"], 40),
    (["search-tree-8", "hbot"], 10),
];

/// By hand, what the payment questions of the games met (`gx_state::mutant::trial`): how many, those
/// with plain mana alone, those with a step only the rules code can make, those with too much for a table.
static MET: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// Adds what this thread's games met.
fn met() {
    let seen = place::take_held();
    let of = [place::QUESTIONS, place::PLAIN, place::OPEN, place::FULL];
    for (all, at) in MET.iter().zip(of) {
        all.fetch_add(seen[at], Ordering::Relaxed);
    }
}

fn say_met() {
    let n = MET.each_ref().map(|n| n.load(Ordering::Relaxed));
    eprintln!("watched_games: payment questions {}, with plain mana alone {}, with an open step {}, with too much {}", n[0], n[1], n[2], n[3]);
}

/// Decisions after which a game counts as capped.
const CAP: u64 = 6_000;
const THREADS: usize = 4;

/// The known findings: the kind, its cause (an undone action) or the card's
/// Oracle id or the decision's kind and topic, the issue, and the most times it
/// may happen here. The list may only shrink: a finding that is not here fails
/// the test, one that happens more often fails it, and one that is down to half
/// or less fails until its number is lowered, or its line deleted at none.
const KNOWN: &[(&str, &str, u32, usize)] = &[];

/// The two decks linked into one program, seated at a two-player table.
fn tables() -> (Tables, Vec<String>) {
    let pool = link::Pool::load().expect("the pinned card release is present");
    let mut lists = [List::default(), List::default()];
    for line in DECKS.lines().filter(|l| !l.starts_with('#')) {
        let mut f = line.split('\t');
        let mut next = || f.next().expect("three fields");
        let (deck, count, id) = (next(), next(), next());
        let deck: usize = deck.parse().expect("a deck");
        lists[deck].main.push((id.to_owned(), count.parse().expect("a count")));
    }
    let l = link::link(&pool, &lists).unwrap_or_else(|r| panic!("the decks do not link: {:?}", r.cards));
    let cards = u16::try_from(l.book.len()).expect("a few cards");
    let t = Tables {
        facts: CardFacts::build(&l.book, cards),
        book: l.book,
        decks: core::array::from_fn(|k| l.decks[k.min(1)].clone()),
        commanders: [0; 4],
        seats: 2,
        // Twenty life and no commander; the lists are never checked for it.
        format: FormatId::Pauper,
        source: Source::Lists(vec!["taps".into(), "sacrifices".into()]),
        standins: Stamp::none(2),
        max_turns: u32::MAX,
        count_allocs: false,
    };
    (t, l.oracle_ids)
}

/// Plays game `n` of table `at`; a table's games are numbered apart.
fn game(t: &Tables, ids: &[String], at: usize, n: u64) -> watched::Run {
    let names = TABLES[at].0;
    let mut arms = arm::seated_for(&Policies::builtin(), &names, &t.book, &t.facts).expect("arms");
    watched::play(t, ids, at as u64 * 1_000_000 + n, &mut arms, CAP).expect("the game starts")
}

/// Every game of every table on [`THREADS`] threads: per table its counts and
/// decisions, and every finding.
fn play_all(t: &Tables, ids: &[String], games: impl Fn(u64) -> u64) -> (Vec<(Counts, u64)>, Vec<Finding>) {
    let list: Vec<(usize, u64)> = TABLES
        .iter()
        .enumerate()
        .flat_map(|(at, (_, n))| (1..=games(*n)).map(move |g| (at, g)))
        .collect();
    let next = AtomicU64::new(0);
    let out = Mutex::new((vec![(Counts::default(), 0); TABLES.len()], Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..THREADS {
            s.spawn(|| {
                place::counting(Some(std::env::var_os("GX_WATCH_GAMES").is_some()));
                while let Some(&(at, n)) = list.get(next.fetch_add(1, Ordering::Relaxed) as usize) {
                    let r = game(t, ids, at, n);
                    let mut o = out.lock().expect("no game panicked");
                    o.0[at].0.add(&r.counts);
                    o.0[at].1 += r.decisions;
                    o.1.extend(r.found);
                }
                met();
            });
        }
    });
    let (counts, mut found) = out.into_inner().expect("no game panicked");
    found.sort_by_key(|f| (f.game, f.decision));
    (counts, found)
}

#[test]
fn no_action_is_taken_back_or_repeated_without_progress() {
    let (t, ids) = tables();
    let by_hand: Option<u64> = std::env::var("GX_WATCH_GAMES").ok().and_then(|v| v.parse().ok());
    let (counts, found) = play_all(&t, &ids, |n| by_hand.unwrap_or(n));
    for ((names, _), (c, decisions)) in TABLES.iter().zip(&counts) {
        eprintln!("watched_games: {}: {decisions} decisions, {c}", names.join(" and "));
        assert!(c.actions > 100, "{names:?} played too little: {c}");
    }
    let mut by: BTreeMap<(&str, &str), Vec<&Finding>> = BTreeMap::new();
    for f in &found {
        by.entry((f.kind, &f.on)).or_default().push(f);
    }
    let mut bad = String::new();
    for ((kind, on), all) in &by {
        let known = KNOWN.iter().find(|k| (k.0, k.1) == (*kind, *on));
        let most = known.map_or(0, |k| k.3);
        eprintln!("watched_games: {kind}, {on}: {} times, at most {most}", all.len());
        let shown = if by_hand.is_some() { all.len() } else { 3 };
        if by_hand.is_some() || all.len() > most {
            bad += &format!("{kind}, {on}: {} times, at most {most} allowed\n", all.len());
            for f in all.iter().take(shown) {
                bad += &format!("game {} decision {}:\n{}\n", f.game, f.decision, f.text);
            }
        }
    }
    if by_hand.is_some() {
        say_met();
        return eprintln!("{bad}");
    }
    for k in KNOWN {
        let n = by.get(&(k.0, k.1)).map_or(0, Vec::len);
        if n * 2 <= k.3 {
            bad += &format!("{}, {} (#{}): {n} times, {} allowed: lower it, or delete the line\n", k.0, k.1, k.2, k.3);
        }
    }
    assert!(bad.is_empty(), "\n{bad}");
}

/// By hand, `GX_STEP_DECKS=DIR` with a folder of `.ids.tsv` commander decks: 80 four-seat games, half
/// of them of the heuristic bot, and what their payment questions met.
#[test]
fn payment_questions_of_real_decks() {
    use gx_run::pair::pool::{DeckPool, DeckSchedule, DeckSplit, PoolConfig};
    let Some(dir) = std::env::var_os("GX_STEP_DECKS") else { return };
    let pool = DeckPool::load(PoolConfig {
        dir: dir.into(),
        standins: true,
        schedule: DeckSchedule::RoundRobin,
        split: DeckSplit::All,
        holdout: 0.15,
        base_seed: 1,
        seeds_per_pod: 1,
        turns: None,
        count_allocs: false,
        seats: 4,
        format: FormatId::Commander,
    })
    .expect("the decks load");
    eprintln!("watched_games: {} decks, {} left out", pool.len(), pool.skipped());
    let next = AtomicU64::new(1);
    std::thread::scope(|s| {
        for _ in 0..2 * THREADS {
            s.spawn(|| {
                place::counting(Some(true));
                loop {
                    let seed = next.fetch_add(1, Ordering::Relaxed);
                    if seed > 80 {
                        break;
                    }
                    let t = pool.for_seed(seed).expect("a pod");
                    let names = [if seed.is_multiple_of(2) { "hbot" } else { "random" }; 4];
                    let mut arms = arm::seated_for(&Policies::builtin(), &names, &t.book, &t.facts).expect("arms");
                    let r = gx_run::pair::game::play(&t, seed, &mut arms, CAP);
                    eprintln!("watched_games: game {seed}: {:?}", r.map(|p| p.decisions));
                }
                met();
            });
        }
    });
    say_met();
}
