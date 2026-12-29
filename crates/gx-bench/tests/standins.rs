//! Real Commander lists with stand-ins (`gx_bench::real_cmdr::standins`):
//! each card the engine cannot run is replaced by a compiling card of the
//! same primary type inside the commander's identity (CR 903.5c), not
//! already in the list (903.5b); a blocked commander by a legendary
//! creature of exactly its identity (903.3, 903.4). A list built in memory
//! from the first generated deck, three cards swapped for blocked ones,
//! gets three stand-ins, reports "playable: yes" and plays a seed to a
//! winner with no stall; a commander with no exact-identity stand-in is
//! "playable: no" with the reason; the same input gives the same
//! stand-ins. With `GX_DECKS_DIR` set, lists 001 to 005 each report a
//! stand-in count and play one seed. Prints counts only. Skips, saying so,
//! when the release is absent.

gx_alloc::install!();

use std::path::PathBuf;
use std::sync::OnceLock;

use gx_bench::real::Missing;
use gx_bench::real_cmdr::link::Pool;
use gx_bench::real_cmdr::names::{self, Names, Resolved, Section, list_of};
use gx_bench::real_cmdr::playable::{Reporter, play, unfit};
use gx_bench::real_cmdr::stamp::{PICKER_VERSION, Stamp};
use gx_bench::real_cmdr::standins::{Stock, StoodIn, stand_in};
use gx_bench::real_cmdr::{self, RealCmdr};
use gx_front::ir::filter::Supertype;

const TURNS: u32 = 240;

type Data<'a> = (&'a Pool, &'a Names, &'a RealCmdr, &'a Stock);

fn or_skip(e: Missing) {
    match e {
        Missing::Absent => {}
        Missing::Broken(b) => panic!("{b}"),
    }
}

fn pool_names() -> Option<&'static (Pool, Names)> {
    static POOL_NAMES: OnceLock<Option<(Pool, Names)>> = OnceLock::new();
    POOL_NAMES
        .get_or_init(|| {
            // `Names::load` only reads `faces.jsonl.gz`; `Pool::load` owns
            // `lower::cached` so both can run concurrently without racing.
            let (pool, names) = std::thread::scope(|s| {
                let n = s.spawn(Names::load);
                let p = Pool::load();
                let n = n.join().unwrap_or_else(|e| std::panic::resume_unwind(e));
                (p, n)
            });
            Some((pool.map_err(or_skip).ok()?, names.map_err(or_skip).ok()?))
        })
        .as_ref()
}

fn stock(pool: &Pool) -> Option<&'static Stock> {
    static STOCK: OnceLock<Option<Stock>> = OnceLock::new();
    STOCK
        .get_or_init(|| Stock::load(pool).map_err(or_skip).ok())
        .as_ref()
}

fn generated() -> Option<&'static RealCmdr> {
    static GENERATED: OnceLock<Option<RealCmdr>> = OnceLock::new();
    GENERATED
        .get_or_init(|| real_cmdr::load().map_err(or_skip).ok())
        .as_ref()
}

fn data() -> Option<Data<'static>> {
    let (pool, names) = pool_names()?;
    // `Pool::load` has already populated the lowered cache, so `Stock::load`
    // and `real_cmdr::load` only read and compile in parallel.
    let (c, st) = std::thread::scope(|s| {
        let g = s.spawn(generated);
        let st = stock(pool);
        let g = g.join().unwrap_or_else(|e| std::panic::resume_unwind(e));
        (g, st)
    });
    Some((pool, names, c?, st?))
}

fn deck_data() -> Option<(&'static Pool, &'static Names, &'static Stock)> {
    let (pool, names) = pool_names()?;
    Some((pool, names, stock(pool)?))
}

fn skip() {
    println!("standins: SKIP: {}", gx_front::ogram::ABSENT);
}

/// Deck `k` of the generated decks as resolved lines.
fn lines_of(names: &Names, c: &RealCmdr, k: usize) -> Vec<Resolved> {
    let name = |id: u16| c.names[usize::from(id) - 1].clone();
    let mut t = format!("Commander:\n1 {}\n\nDeck\n", name(c.commanders[k]));
    let mut runs: Vec<(u16, u32)> = Vec::new();
    for &id in &c.decks[k] {
        match runs.last_mut() {
            Some((last, n)) if *last == id => *n += 1,
            _ => runs.push((id, 1)),
        }
    }
    for (id, n) in runs {
        t += &format!("{n} {}\n", name(id));
    }
    names.resolve_lines(&names::parse(&t), None)
}

/// A pool card the engine cannot run, of the primary type facts say `ty`
/// (an index into the stock's order), identity inside `inside`, with its
/// Oracle id: the lowest such id after `skip` ones.
fn blocked_of(pool: &Pool, stock: &Stock, ty: usize, inside: u8, skip: usize) -> Option<String> {
    pool.ids()
        .filter(|id| stock.facts(id).is_some_and(|f| f.primary == Some(ty)))
        .filter(|id| stock.facts(id).is_some_and(|f| f.identity & !inside == 0))
        .filter(|id| !pool.reasons(id).is_empty())
        .nth(skip)
        .map(str::to_owned)
}

fn swap(r: &Resolved, id: &str) -> Resolved {
    Resolved {
        oracle: Some(id.to_owned()),
        ..r.clone()
    }
}

/// The primary type index of a compiling deck card, from the release.
fn primary(stock: &Stock, r: &Resolved) -> Option<usize> {
    stock.facts(r.oracle.as_deref()?)?.primary
}

/// Lines 1 to 3 of distinct nonland types after the commander swapped for
/// blocked cards of their types; the swapped list.
fn swapped(d: Data<'_>) -> (Vec<Resolved>, Vec<(String, usize)>) {
    let (pool, names, c, stock) = d;
    let mut lines = lines_of(names, c, 0);
    let mut done: Vec<usize> = Vec::new();
    let mut swaps = Vec::new();
    for r in lines.iter_mut().filter(|r| r.line.section == Section::Main) {
        let Some(ty) = primary(stock, r).filter(|t| *t != 0 && !done.contains(t)) else {
            continue;
        };
        let Some(id) = blocked_of(pool, stock, ty, 0b11111, 0) else {
            continue;
        };
        *r = swap(r, &id);
        done.push(ty);
        swaps.push((id, ty));
        if swaps.len() == 3 {
            break;
        }
    }
    (lines, swaps)
}

/// Three blocked cards give three stand-ins of the same primary types,
/// the list is "playable: yes", and a seed plays to a winner.
#[test]
fn three_blocked_cards_get_three_stand_ins_and_play_shard_a() {
    let Some(d) = data() else { return skip() };
    let (pool, _, _, stock) = d;
    let (lines, swaps) = swapped(d);
    assert_eq!(swaps.len(), 3, "three types to swap");
    let s = stand_in(&lines, pool, stock);
    assert!(s.complete(), "{:?}", s.failures);
    assert_eq!(s.pairs.len(), 3, "{:?}", s.pairs);
    assert!(!s.commander);
    for (p, (id, ty)) in s.pairs.iter().zip(&swaps) {
        assert_eq!(&p.blocked, id);
        let got = stock.facts(&p.stand_in).and_then(|f| f.primary);
        assert_eq!(got, Some(*ty), "same primary type");
        assert!(
            pool.reasons(&p.stand_in).is_empty(),
            "the stand-in compiles"
        );
    }
    let rep = Reporter::new(pool).report("swapped", &s.lines);
    assert!(rep.playable(), "{:?}", rep.why());
    let runs = play(pool, &[list_of(&s.lines)], &[1], TURNS).expect("plays");
    let r = &runs[0];
    println!("standins: stood_in=3 turns={} stalls={}", r.turns, r.stalls);
    assert!(r.over && r.winners != 0, "a winner");
    assert_eq!(r.stalls, 0);
    assert_eq!(s.headline(), "real list, 3 stand-ins");
    assert_eq!(
        s.line(true),
        "stood in: 3 cards (commander: no); playable: yes"
    );
}

/// The same input gives the same stand-ins.
#[test]
fn stand_ins_are_deterministic_shard_b() {
    let Some(d) = data() else { return skip() };
    let (lines, _) = swapped(d);
    let a = stand_in(&lines, d.0, d.3);
    let b = stand_in(&lines, d.0, d.3);
    assert_eq!(a, b);
    // The run stamp: the count, no commander, a digest of the id pairs,
    // the same both times.
    let stamp = Stamp::of(&[Some(&a), None]);
    assert_eq!(stamp, Stamp::of(&[Some(&b), None]));
    assert_eq!(stamp.picker, PICKER_VERSION);
    assert_eq!(stamp.per_deck, [3, 0]);
    assert_eq!(stamp.commander, [false, false]);
    assert_ne!(stamp.digest, 0);
}

/// A blocked commander with no legendary creature of exactly its identity
/// is "playable: no", with the `no stand-in` reason; with one, it is stood
/// in by a legendary creature of that identity. A list that already holds
/// every one of a four-colour identity has none left (CR 903.5b), so both
/// cases are reached however many cards compile.
#[test]
fn a_commander_with_no_exact_identity_is_reported() {
    let Some(d) = data() else { return skip() };
    let (pool, names, c, stock) = d;
    let base = lines_of(names, c, 0);
    let creature = 1usize;
    let (mut yes, mut no) = (0, 0);
    for identity in 0..32u8 {
        let Some(id) = pool
            .ids()
            .filter(|id| !pool.is_lowered(id))
            .find(|id| {
                stock
                    .facts(id)
                    .is_some_and(|f| f.primary == Some(creature) && f.identity == identity)
            })
            .map(str::to_owned)
        else {
            continue;
        };
        let mut lines = base.clone();
        let cmdr = lines
            .iter_mut()
            .find(|r| r.line.section == Section::Commander)
            .expect("a commander line");
        *cmdr = swap(cmdr, &id);
        let mut s = stand_in(&lines, pool, stock);
        if s.complete() {
            yes += 1;
            assert!(s.commander);
            let p = &s.pairs[0];
            assert_eq!(stock.facts(&p.stand_in).map(|f| f.identity), Some(identity));
        }
        if identity.count_ones() == 4 {
            let main = base.iter().find(|r| r.line.section == Section::Main);
            let main = main.expect("a line of the deck");
            while s.commander {
                lines.push(swap(main, &s.pairs[0].stand_in));
                s = stand_in(&lines, pool, stock);
            }
        }
        if !s.complete() {
            no += 1;
            assert!(!s.commander);
            assert!(s.failures[0].starts_with("no stand-in: commander, identity "));
            let verdict = s.line(false);
            assert!(verdict.ends_with("playable: no"), "{verdict}");
        }
    }
    println!("standins: commander identities stood in={yes} without={no}");
    assert!(yes > 0 && no > 0, "both cases are reached: {yes} {no}");
}

/// A stand-in's identity is its whole card's, back face included, as the deck
/// check reads it (CR 903.4d, 903.5c): a commander of no colour or of one, with
/// forty blocked lands (all there are, if fewer) and colourless basics, is a legal deck once stood in.
#[test]
fn stood_in_lands_keep_both_faces_inside_the_identity() {
    let Some((pool, names, stock)) = deck_data() else {
        return skip();
    };
    let mut reports = Reporter::new(pool);
    let one = |name: &str, basics: u32| {
        let t = format!("Commander:\n1 {name}\n\nDeck\n{basics} Wastes\n");
        names.resolve_lines(&names::parse(&t), None)
    };
    let (mut decks, mut lands) = (0, 0);
    for bound in [0u8, 1, 2, 4, 8, 16] {
        let legend = pool
            .all()
            .filter(|l| {
                l.faces.is_empty()
                    && l.card.supertypes.contains(&Supertype::Legendary)
                    && stock
                        .facts(&l.oracle_id)
                        .is_some_and(|f| f.primary == Some(1) && f.identity == bound)
                    && pool.reasons(&l.oracle_id).is_empty()
            })
            .take(8)
            .find(|l| reports.report("alone", &one(&l.name, 99)).playable());
        let Some(legend) = legend else { continue };
        let blocked: Vec<String> = (0..40)
            .map_while(|k| blocked_of(pool, stock, 0, bound, k))
            .collect();
        lands += blocked.len();
        let mut lines = one(&legend.name, 99 - blocked.len() as u32);
        let basics = lines.last().expect("the basics").clone();
        for id in &blocked {
            let mut l = swap(&basics, id);
            l.line.count = 1;
            lines.push(l);
        }
        let s = stand_in(&lines, pool, stock);
        assert!(s.complete(), "{:?}", s.failures);
        let rep = reports.report("stood in", &s.lines);
        assert!(rep.playable(), "identity {bound:05b}: {:?}", rep.why());
        decks += 1;
    }
    println!("standins: {lands} blocked lands in {decks} decks");
    assert!(decks > 0 && lands > 0, "a commander compiles, and a land is blocked");
}

/// With `GX_DECKS_DIR` set, list `n`: a stand-in count and one seed played
/// (numbers only). Each list is its own sharded test so Bazel runs them in
/// parallel on separate cores.
fn real_list_plays_with_stand_ins(n: u8) {
    let Some(dir) = std::env::var_os("GX_DECKS_DIR").map(PathBuf::from) else {
        println!("standins: list {n:03} SKIP: GX_DECKS_DIR is not set");
        return;
    };
    let Some((pool, names_, stock)) = deck_data() else {
        return skip();
    };
    let f = dir.join(format!("{n:03}.txt"));
    let (stem, lines) = names::read_list(names_, &f).expect("the list reads");
    let s: StoodIn = stand_in(&lines, pool, stock);
    let rep = Reporter::new(pool).report(&stem, &s.lines);
    let ok = s.complete() && rep.playable();
    let mut line = format!(
        "standins: list {n:03} stood_in={} commander={} playable={ok}",
        s.pairs.len(),
        s.commander
    );
    if unfit(&rep, false).is_none() {
        let r = &play(pool, &[list_of(&s.lines)], &[1], TURNS).expect("plays")[0];
        line += &format!(" turns={} stalls={}", r.turns, r.stalls);
        assert_eq!(r.stalls, 0, "list {n:03}");
    }
    println!("{line}");
}

macro_rules! deck_list_tests {
    ($($name:ident: $n:expr,)*) => {
        $(
            #[test]
            fn $name() {
                real_list_plays_with_stand_ins($n);
            }
        )*
    };
}

deck_list_tests! {
    real_list_001_plays_with_stand_ins_shard_c: 1,
    real_list_002_plays_with_stand_ins_shard_d: 2,
    real_list_003_plays_with_stand_ins_shard_e: 3,
    real_list_004_plays_with_stand_ins_shard_f: 4,
    real_list_005_plays_with_stand_ins_shard_g: 5,
}
