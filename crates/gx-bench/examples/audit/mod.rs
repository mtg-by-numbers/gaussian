//! Whole-game audit of two kinds of fault no second engine is here to show (issue #5172; CR 704.5,
//! 400.1, 603.3b). Seeded Commander games of the card-data release are played by the Commander
//! policy, and:
//!
//! - (a) at every `--every`th decision that is not a priority decision and has two or more
//!   answers (at most `--answers`), each answer is taken on a copy of the position, run to the
//!   next decision, and the position's blob hash taken (canonical order when the store has no
//!   open frame, slot order when it has). All hashes equal: `SAME`, a decision whose answer does
//!   not matter. Trigger-order decisions are their own count (two identical triggers may go
//!   either way). A mana window is not sampled: its list lives in scratch a copy does not carry.
//! - (b) at every decision, the invariants of `inv.rs`: one signature `inv:<name>` per broken
//!   invariant, with the first seed and decision it was seen at.
//!
//! A report only: the exit status is 0 whatever it finds, except with `--strict`.

pub mod inv;
#[path = "../monitors.rs"]
pub mod monitors;

use std::collections::BTreeMap;

use gx_bench::transition::n4::RealWorld;
use gx_blob::StoreCodec;
use gx_blob::canon::n4::{Work, canon};
use gx_core::control::game::Options;
use gx_core::control::{Decision, DecisionKind, Outcome, Topic};
use gx_state::journal::NoJournal;
use gx_state::store::n4::Store;

/// A position's hash; the flag is canonical order.
pub type Hash = (bool, u128);

pub struct Hasher {
    work: Box<Work>,
    out: Box<Store>,
    buf: Vec<u8>,
}

impl Hasher {
    pub fn new() -> Self {
        Self {
            work: Box::new(Work::ZERO),
            out: Box::new(Store::EMPTY),
            buf: vec![0; <Store as StoreCodec>::MAX_BYTES],
        }
    }

    /// The hash of `g`: the canonical blob, or the slot-order blob when `canon` refuses it.
    pub fn of(&mut self, g: &Store) -> Result<Hash, String> {
        let dbg = |e| format!("{e:?}");
        let (canonical, n) = match canon(g, &mut self.work, &mut self.out) {
            Ok(c) => (true, c.encode(&mut self.buf).map_err(dbg)?),
            Err(_) => (false, g.encode(&mut self.buf).map_err(dbg)?),
        };
        Ok((canonical, gx_blob::codec::hash(&self.buf[..n])))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Same {
    /// Every answer ends in the same position.
    All,
    /// Two answers differ.
    Differ,
    /// An answer was an engine error (its text).
    Error(String),
}

/// Compares the positions `after(i)` gives for answers `0..n`.
pub fn same_ending(n: u16, mut after: impl FnMut(u16) -> Result<Hash, String>) -> Same {
    let mut first = None;
    for i in 0..n {
        match after(i) {
            Ok(x) if *first.get_or_insert(x) == x => {}
            Ok(_) => return Same::Differ,
            Err(e) => return Same::Error(format!("answer {i}: {e}")),
        }
    }
    Same::All
}

/// The hash of the position after answer `i` of `d`, taken on `work` (a world of the same
/// program) copied from `live`.
fn after_answer(
    live: &RealWorld,
    work: &mut RealWorld,
    h: &mut Hasher,
    d: &Decision,
    i: u16,
) -> Result<Hash, String> {
    work.copy_from(live);
    monitors::copied();
    // The answer needs the decision's legal list in the copy's own scratch.
    work.posed(d, &mut [0u32; 512]);
    work.play_at::<NoJournal>(d, i)
        .map_err(|e| format!("{e:?}"))?;
    h.of(work.position().0)
}

pub struct Seen {
    pub seed: u64,
    pub decision: u64,
    pub kind: DecisionKind,
    pub count: u64,
}

#[derive(Default)]
pub struct Report {
    pub decisions: u64,
    pub sampled: u64,
    pub too_many: u64,
    pub differ: u64,
    pub same_order: u64,
    pub errors: Vec<String>,
    /// `SAME` lines, by decision kind and topic.
    pub same: BTreeMap<String, Seen>,
    /// Invariant signatures.
    pub broken: BTreeMap<String, Seen>,
    /// What the rules monitors saw broken (`monitors.rs`).
    pub monitors: monitors::Monitors,
}

impl Report {
    fn note(map: &mut BTreeMap<String, Seen>, sig: String, at: (u64, u64), kind: DecisionKind) {
        map.entry(sig).and_modify(|s| s.count += 1).or_insert(Seen {
            seed: at.0,
            decision: at.1,
            kind,
            count: 1,
        });
    }
}

pub struct Knobs {
    pub every: u64,
    pub turns: u32,
    pub answers: u16,
}

pub fn play_game(
    seed: u64,
    k: &Knobs,
    (w, work, mut d): (&mut RealWorld, &mut RealWorld, Decision),
    h: &mut Hasher,
    r: &mut Report,
) -> Result<(), String> {
    let dbg = |e| format!("{e:?}");
    let start = inv::cards(w.position().0);
    let mut nth = 0u64;
    while w.stats.turns <= k.turns {
        let at = w.stats.decisions;
        r.decisions += 1;
        let mut buf = [0u32; 512];
        let (g, dv, prog, n) = w.posed(&d, &mut buf);
        for name in inv::broken((g, dv, prog), &d, &start) {
            Report::note(&mut r.broken, format!("inv:{name}"), (seed, at), d.kind);
        }
        if d.kind != DecisionKind::Priority && d.topic != Topic::Mana && n >= 2 {
            nth += 1;
            if nth.is_multiple_of(k.every) {
                if n > usize::from(k.answers) {
                    r.too_many += 1;
                } else {
                    r.sampled += 1;
                    let same = monitors::on_copy(|| {
                        same_ending(n as u16, |i| after_answer(w, work, h, &d, i))
                    });
                    r.monitors.drain(seed, at, "copy");
                    match same {
                        Same::Differ => r.differ += 1,
                        Same::Error(e) => r.errors.push(format!(
                            "seed={seed} decision={at} kind={:?}/{:?} list={n} count={} {e}",
                            d.kind, d.topic, d.count
                        )),
                        Same::All if d.kind == DecisionKind::TriggerOrder => r.same_order += 1,
                        Same::All => {
                            let sig = format!("{:?}/{:?}/{n}", d.kind, d.topic);
                            Report::note(&mut r.same, sig, (seed, at), d.kind);
                        }
                    }
                }
            }
        }
        let played = w.play(&d);
        r.monitors.drain(seed, at, "game");
        match played.map_err(dbg)? {
            Outcome::Decision(next) => d = next,
            _ => break,
        }
    }
    Ok(())
}

fn print(r: &Report) {
    for (sig, s) in &r.same {
        println!(
            "SAME {sig} seed={} decision={} count={}\n  replay: audit --first {} --seeds 1 --every 1",
            s.seed, s.decision, s.count, s.seed
        );
    }
    for (sig, s) in &r.broken {
        println!(
            "BROKEN {sig} seed={} decision={} kind={:?} count={}\n  replay: audit --first {} --seeds 1",
            s.seed, s.decision, s.kind, s.count, s.seed
        );
    }
    for e in &r.errors {
        println!("ERROR {e}");
    }
    println!(
        "audit: decisions={} sampled={} too_many={} differ={} same={} same_order={} broken={} errors={}",
        r.decisions,
        r.sampled,
        r.too_many,
        r.differ,
        r.same.values().map(|s| s.count).sum::<u64>(),
        r.same_order,
        r.broken.len(),
        r.errors.len()
    );
}

pub fn cli(args: &[String]) -> std::process::ExitCode {
    let get = |k: &str, d: u64| -> u64 {
        args.iter()
            .position(|a| a == k)
            .and_then(|i| args.get(i + 1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(d)
    };
    if args.iter().any(|a| a == "--monitor-mask") {
        monitors::only(get("--monitor-mask", 0) as u32);
    }
    let knobs = Knobs {
        every: get("--every", 8).max(1),
        turns: get("--turns", 6) as u32,
        answers: get("--answers", 32) as u16,
    };
    let (first, seeds) = (get("--first", 1), get("--seeds", 4));
    let mut r = Report::default();
    let mut h = Hasher::new();
    for seed in first..first + seeds {
        monitors::start();
        // Game `seed` is dealt from its hash, never the number (`docs/seeding.md`).
        let start = |n| {
            let s = gx_policy::seed::game_seed(gx_policy::seed::NUMBERED, n);
            RealWorld::commander_game(s, Options::DEFAULT)
        };
        let (a, b) = match (start(seed), start(seed)) {
            (Ok(Some(a)), Ok(Some(b))) => (a, b),
            (Ok(None), _) | (_, Ok(None)) => {
                eprintln!("audit: SKIP: {}", gx_front::ogram::ABSENT);
                return std::process::ExitCode::SUCCESS;
            }
            (Err(e), _) | (_, Err(e)) => {
                eprintln!("audit: error: {e:?}");
                return std::process::ExitCode::from(2);
            }
        };
        let ((mut w, d, _), (mut work, ..)) = (a, b);
        if let Err(e) = play_game(seed, &knobs, (&mut w, &mut work, d), &mut h, &mut r) {
            eprintln!("audit: error: seed {seed}: {e}");
            return std::process::ExitCode::from(2);
        }
    }
    print(&r);
    r.monitors.print("audit");
    let found = !(r.same.is_empty() && r.broken.is_empty() && r.errors.is_empty());
    std::process::ExitCode::from(u8::from(args.iter().any(|a| a == "--strict") && found))
}
