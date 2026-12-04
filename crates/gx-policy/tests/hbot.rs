//! The `hbot` baseline's land drop (HB2): every rule L1 to L4 is checked on
//! real decisions found by scanning games, with the expectation computed here
//! from the seat view and the printed card facts, apart from the policy. The
//! same seed gives the same answers, `answer_with_facts` allocates nothing,
//! and the registry names `hbot`. The land rule census is printed
//! (`--nocapture`).

gx_alloc::install!();

#[path = "hbot/harness.rs"]
mod harness;

use gx_core::legal::operand::{Action, decode};
use gx_encode::facts::{self, produce};
use gx_encode::view::{Named, Place};
use gx_encode::{Pending, SeatView};
use gx_policy::{Baseline, Hbot, Policy, Tier, baseline, info, names};
use harness::{N, Table, link_fixture, play};

/// The four fixed land-census decks beside the test: a white/black spell mix
/// and four land kinds (a Plains, a Swamp, a white/black dual and a
/// black/green/white triome), so rules L1 to L4 each decide real drops.
const FIXED_DECKS: &str = include_str!("fixtures/land_decks.tsv");

/// The most play-land options one decision ranks (a hand of lands).
const CANDIDATES: usize = 16;

/// Which rule picked the land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rule {
    /// L1: the best colour coverage, strictly greater than the runner-up.
    Cover,
    /// L2: coverage tied, a basic beat a nonbasic.
    Basic,
    /// L3: coverage and basicness tied, fewer colours won.
    Few,
    /// L4: nothing distinguished them, the lowest index won.
    Index,
}

impl Rule {
    fn bit(self) -> u8 {
        match self {
            Rule::Cover => 1,
            Rule::Basic => 2,
            Rule::Few => 4,
            Rule::Index => 8,
        }
    }
}

/// How many decisions each rule decided.
#[derive(Debug, Default)]
struct Census {
    cover: u32,
    basic: u32,
    few: u32,
    index: u32,
}

impl Census {
    fn see(&mut self, r: Rule) {
        match r {
            Rule::Cover => self.cover += 1,
            Rule::Basic => self.basic += 1,
            Rule::Few => self.few += 1,
            Rule::Index => self.index += 1,
        }
    }
}

/// One candidate's ranking key, computed from the view and the facts.
#[derive(Clone, Copy)]
struct Key {
    i: usize,
    cover: i32,
    basic: bool,
    flex: u8,
}

impl Key {
    fn better(self, other: Key) -> bool {
        self.cover > other.cover
            || (self.cover == other.cover && self.basic && !other.basic)
            || (self.cover == other.cover && self.basic == other.basic && self.flex < other.flex)
    }
}

/// The land the rules pick and the rule that decided it, or `None` when the
/// decision lists no play-land.
fn expect(v: &SeatView<'_>, p: &Pending<'_>) -> Option<(usize, Rule)> {
    let f = v.seat_facts(0);
    let mut need = [0i32; 5];
    let mut avail: [i32; 5] = core::array::from_fn(|k| i32::from(f.mana[k]));
    for o in v.objects() {
        let Some(ff) = v.facts_of(&o, p) else {
            continue;
        };
        if o.place == Place::Hand && ff.mv > 0 {
            for (k, &n) in ff.pips.iter().enumerate() {
                need[k] += i32::from(n);
            }
        }
        if o.place == Place::Battlefield {
            for (k, a) in avail.iter_mut().enumerate() {
                if ff.produces_any || ff.produces & (1 << k) != 0 {
                    *a += 1;
                }
            }
        }
    }
    let unmet: [i32; 5] = core::array::from_fn(|k| (need[k] - avail[k]).max(0));
    let o = v.options(p).ok()?;
    let mut keys: [Option<Key>; CANDIDATES] = [None; CANDIDATES];
    let mut n = 0usize;
    for (i, a) in o.iter().enumerate() {
        if !matches!(
            decode(p.codes.get(i).copied().unwrap_or(0)),
            Action::PlayLand { .. }
        ) {
            continue;
        }
        let Named::Object(at) = a.subject else {
            continue;
        };
        let ff = v
            .objects()
            .nth(usize::from(at))
            .and_then(|ob| v.facts_of(&ob, p).copied())
            .unwrap_or(facts::FaceFacts::NONE);
        let mut cover = 0i32;
        for (k, &gap) in unmet.iter().enumerate() {
            if gap > 0 && (ff.produces_any || ff.produces & (1 << k) != 0) {
                cover += 1;
            }
        }
        let flex = if ff.produces_any {
            5
        } else {
            u8::try_from((ff.produces & produce::COLOURS).count_ones()).unwrap_or(5)
        };
        if let Some(cell) = keys.get_mut(n) {
            *cell = Some(Key {
                i,
                cover,
                basic: ff.kind & facts::kind::BASIC != 0,
                flex,
            });
            n += 1;
        }
    }
    let all: Vec<Key> = keys.iter().flatten().copied().collect();
    let mut best = *all.first()?;
    for &k in &all[1..] {
        if k.better(best) {
            best = k;
        }
    }
    // The rule that decided: compare the winner against the group it beat.
    let cover_tied: Vec<Key> = all
        .iter()
        .copied()
        .filter(|k| k.cover == best.cover)
        .collect();
    let rule = if all.len() > 1 && cover_tied.len() == 1 {
        Rule::Cover
    } else if cover_tied.len() <= 1 {
        Rule::Index
    } else if cover_tied.iter().any(|k| k.basic != best.basic) {
        Rule::Basic
    } else {
        let flex_tied: Vec<Key> = cover_tied
            .iter()
            .copied()
            .filter(|k| k.basic == best.basic)
            .collect();
        if flex_tied.iter().any(|k| k.flex != best.flex) {
            Rule::Few
        } else {
            Rule::Index
        }
    };
    Some((best.i, rule))
}

/// The land decisions `Hbot` answered as the rules say, and the census.
fn scan(c: &impl Table, seeds: core::ops::RangeInclusive<u64>) -> Census {
    let mut census = Census::default();
    for seed in seeds {
        let mut pols: [Hbot; N] = core::array::from_fn(|_| Hbot::new());
        play(c, seed, true, &mut pols, &mut |v, p, i| {
            let Some((want, rule)) = expect(v, p) else {
                return;
            };
            assert_eq!(
                usize::from(i),
                want,
                "seed {seed} seat {}: land rule {:?} wanted index {want}, got {i}",
                v.seat(),
                rule
            );
            census.see(rule);
        });
    }
    census
}

#[test]
fn every_land_rule_holds_on_real_decisions() {
    let c = link_fixture(FIXED_DECKS);
    let census = scan(&c, 1..=20);
    println!(
        "land rule census over seeds 1-20: L1 cover {}, L2 basic {}, L3 fewer colours {}, \
         L4 index {} (bits {:#04x})",
        census.cover,
        census.basic,
        census.few,
        census.index,
        Rule::Cover.bit() | Rule::Basic.bit() | Rule::Few.bit() | Rule::Index.bit()
    );
    assert!(census.cover > 0, "never saw L1");
    assert!(census.basic > 0, "never saw L2");
    assert!(census.few > 0, "never saw L3");
    assert!(census.index > 0, "never saw L4");
}

#[test]
fn the_same_seed_gives_the_same_answers_and_nothing_allocates() {
    // `play` arms the allocator around every answer.
    let c = link_fixture(FIXED_DECKS);
    let mut pols: [Hbot; N] = core::array::from_fn(|_| Hbot::new());
    let a = play(&c, 5, true, &mut pols, &mut |_, _, _| {});
    let b = play(&c, 5, true, &mut pols, &mut |_, _, _| {});
    let d = play(
        &c,
        5,
        true,
        &mut core::array::from_fn(|_| Hbot::new()),
        &mut |_, _, _| {},
    );
    assert_eq!(a, b, "reset clears the memory");
    assert_eq!(a, d, "same seed, same answers");
}

#[test]
fn the_registry_names_it() {
    assert!(names().contains(&"hbot"));
    let i = info("hbot").expect("registered");
    assert_eq!(i.name, "hbot");
    assert_eq!(i.tier, Tier::Experimental);
    assert!(i.needs_autopay && i.needs_chars);
    assert!(i.memory_bytes > 0);
    let b = baseline("hbot").expect("registered");
    assert!(matches!(b, Baseline::Hbot(_)));
    assert!(std::ptr::eq(b.info(), i));
    println!("hbot memory: {} bytes", i.memory_bytes);
}
