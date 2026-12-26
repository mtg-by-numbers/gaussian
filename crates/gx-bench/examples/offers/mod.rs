//! Whole-game check that no listed cast or activation is a dead end (CR 601.2, 602.2b, 734.1;
//! 05 "no dead end", issue #4458). Seeded Commander games of the card-data release are played
//! by the Commander policy; at a sample of priority decisions every listed cast and activation
//! is taken on a copy of the position and its questions are answered depth first, within a
//! node budget, until the position is a priority decision over a changed store (the action is
//! on the stack or done). One way that gets there is enough. An action is a dead end when every
//! answer path ends at an unchanged priority decision (the cost stage failed and the cast was
//! rolled back), or at a question with `ABANDON` as its only answer. A path that spends the
//! budget is counted as over the limit, never as a pass or a failure. A report only: the exit
//! status is 0 whatever it finds, except with `--strict`. An engine error while answering is its
//! own count and line (`ERROR`), never an over-the-limit path. `--lists DIR`: the `.ids.tsv`
//! lists of DIR, four at a time (`lists.rs`), instead of the fixed decks. `--under`: the other
//! direction, an action the seat can pay for that is not listed (`under.rs`, issue #5170).
//! Every path that completes is checked for an order the rules forbid (`order.rs`, #6397): one
//! that only such paths complete is `ILLEGAL`, never a pass.

pub mod answers;
pub mod boards;
pub mod corpus;
pub mod hand;
pub mod hands;
pub mod herd;
mod lists;
#[path = "../monitors.rs"]
pub mod monitors;
pub mod order;
pub mod shadow;
pub mod taps;
mod twice;
pub mod under;
pub mod windows;

use std::collections::BTreeSet;

use gx_bench::transition::n4::RealWorld;
use gx_core::control::game::Options;
use gx_core::control::{Decision, DecisionKind, Outcome, Topic};
use gx_core::legal::{class, class_of, operand};
use gx_state::zone;

/// What the check needs of a game: copy a position, list and answer a decision.
pub trait Arena {
    /// Makes this position a copy of `from`'s.
    fn restore(&mut self, from: &Self);
    /// The legal list of `d`.
    fn list(&mut self, d: &Decision) -> Vec<u32>;
    /// The legal list of `d` over a copy of the position with a large pool of every type of
    /// mana added for `d`'s seat (`--under`); the plain list for a game without a pool.
    fn flooded(&mut self, d: &Decision) -> Vec<u32> {
        self.list(d)
    }
    /// Answers `d` with entry `i`; the error text on an engine error.
    fn answer(&mut self, d: &Decision, i: u16) -> Result<Outcome, String>;
    /// Begins the cast or activation `code` at priority decision `d` without the listing and runs
    /// to the next decision (`Hand::force`); an error for a game that cannot.
    fn force(&mut self, _: &Decision, _: u32) -> Result<Outcome, String> {
        Err("no begin without the listing".into())
    }
    /// The activated abilities, mana abilities left out, of the permanents `d`'s seat controls
    /// and the cards in its hand and graveyard, as action codes, listed or not (`--boards`,
    /// #6350), and the casts from its graveyard whose cost can take cards from there: a list over a
    /// full pool leaves one out where too few cards lie there yet (CR 601.2g, 702.138a). None for a
    /// game that cannot say.
    fn activations(&mut self, _: &Decision) -> Vec<u32> {
        vec![]
    }
    /// Whether `code`, a mana ability to activate, is one the automatic payer's rule takes
    /// itself: `{T}` and no other cost (`autopay::mechanical_admit`, rule 1; #6499). `false`
    /// for a game that cannot say.
    fn free_mana(&self, _: u32) -> bool {
        false
    }
    /// The position as one number, without what only counts answers, and its size, which grows with
    /// each open frame; `None` for a game that cannot say, whose searches then keep no positions
    /// (`--memo`).
    fn key(&mut self) -> Option<(u128, usize)> {
        None
    }
    /// Whether the two stores are equal.
    fn same(&self, other: &Self) -> bool;
    /// The card in slot `slot`.
    fn card(&self, slot: u16) -> u16;
    /// The battlefield, one line: card ids, `T` after a tapped one.
    fn board(&self) -> String;
    /// The battlefield, for the order check (`order.rs`); empty for a game that cannot say, whose
    /// paths are then never `ILLEGAL`.
    fn field(&self) -> Vec<order::Obj> {
        vec![]
    }
}

impl Arena for RealWorld {
    fn restore(&mut self, from: &Self) {
        self.copy_from(from);
        monitors::copied();
    }
    fn list(&mut self, d: &Decision) -> Vec<u32> {
        let mut buf = [0u32; 512];
        let n = self.posed(d, &mut buf).3;
        buf[..n].to_vec()
    }
    fn flooded(&mut self, d: &Decision) -> Vec<u32> {
        let (g, dv) = self.position();
        let (g, dv) = (Box::new(*g), Box::new(*dv));
        under::flood(&g, &dv, &self.real.book, d)
    }
    fn answer(&mut self, d: &Decision, i: u16) -> Result<Outcome, String> {
        self.play_at::<gx_state::journal::NoJournal>(d, i)
            .map_err(dbg)
    }
    fn same(&self, other: &Self) -> bool {
        self.position().0 == other.position().0
    }
    fn card(&self, slot: u16) -> u16 {
        self.position().0.slots[usize::from(slot)].card
    }
    fn board(&self) -> String {
        let g = self.position().0;
        let one = |&s: &u16| {
            let sl = &g.slots[usize::from(s)];
            let tapped = if sl.status & zone::status::TAPPED != 0 {
                "T"
            } else {
                ""
            };
            format!("{}{tapped}/s{}", sl.card, sl.controller())
        };
        let bf = g.zone_slots(zone::battlefield(4));
        format!(
            "battlefield {}",
            bf.iter().map(one).collect::<Vec<_>>().join(" ")
        )
    }
    fn field(&self) -> Vec<order::Obj> {
        let g = self.position().0;
        let bf = g.zone_slots(zone::battlefield(4));
        bf.iter()
            .map(|&slot| {
                let sl = &g.slots[usize::from(slot)];
                order::Obj {
                    slot,
                    incarnation: sl.incarnation,
                    tapped: sl.status & zone::status::TAPPED != 0,
                }
            })
            .collect()
    }
}

/// How one action ended.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Verdict {
    /// Some answers reach a changed priority decision (or the game's end).
    Completed,
    /// Every answer path fails.
    Failed,
    /// The budget ended the search with no way found.
    OverLimit,
    /// No way found, and an answer on some path was an engine error (the first one's text).
    Error(String),
    /// No way found, but some answers complete it in an order the rules forbid (the first one's
    /// reason, `order::illegal`): the window accepted it (#6397). Over `Error`, `OverLimit` and
    /// `Failed`, since such a path completes.
    Illegal(String),
}

/// Whether `code` is `ABANDON` (the cast's way out, never a way to finish).
fn abandon(code: u32) -> bool {
    matches!(operand::decode(code), operand::Action::Abandon)
}

/// Takes entry `path[0]` of `d0` on `work` (a copy of `live`) and answers on, depth first:
/// each node replays its path from `live`. `left` counts the nodes still allowed.
pub fn search<A: Arena>(
    live: &A,
    work: &mut A,
    d0: &Decision,
    path: &mut Vec<u16>,
    left: &mut u32,
) -> Verdict {
    search_from(live, live, work, d0, path, left)
}

/// A decision's kind and topic, and whether it was the path's first mana question (no `Mana`
/// decision before it) and whether its one entry is a free mana ability (`Arena::free_mana`):
/// what a one-option question was about.
pub type One = (DecisionKind, Topic, bool, bool);

/// The decisions along the path being walked that pose one option (`open`), and those along
/// the first path that completed (`first`).
#[derive(Default)]
struct Ones {
    open: Vec<One>,
    /// The topic of each decision above the one being walked.
    topics: Vec<Topic>,
    /// The board and the listed codes of each of them.
    above: Vec<(String, Vec<u32>)>,
    first: Option<Vec<One>>,
    /// The first capacity stall an answer on any path walked ran into (#6666).
    stall: Option<String>,
    /// `--memo`: the positions entered, at most [`KEPT`]. A second way into one adds nothing: what
    /// the first found (a full budget and an error too) is part of the search's end already.
    seen: BTreeSet<(u128, u8, u8)>,
    /// The size of the first position entered.
    size: usize,
}

impl Ones {
    /// Whether `work`, which poses `d`, was entered before or is too deep; notes it if not.
    fn again<A: Arena>(&mut self, work: &mut A, d: &Decision) -> bool {
        let Some((k, size)) = work.key() else {
            return false;
        };
        let k = (k, d.kind as u8, d.topic as u8);
        if self.size == 0 {
            self.size = size;
        }
        if size > self.size + DEEP || self.seen.contains(&k) {
            return true;
        }
        if self.seen.len() < KEPT {
            self.seen.insert(k);
        }
        false
    }
}

/// How much a position may grow over the first one: ten mana abilities open inside each other. An
/// ability that pays for itself again and again would make endless new positions. Paying for one
/// with its own mana gains nothing, so what is deeper is not looked at.
const DEEP: usize = 10 * 96;

/// The most positions a search keeps.
const KEPT: usize = 4_000_000;

/// [`search`], and with it the decisions the first completing path poses with exactly one
/// legal option (#6499; not `ABANDON` alone, a dead end), each kind and topic once. Run on a
/// game with automatic payment, a `Mana` one among them is a question the engine should have
/// answered itself (#6454); the other topics are the player's to answer.
/// With them the first capacity stall any path walked ran into, whether or not another path
/// completes: a stall is never a legal end of a play (#6666).
pub fn search_ones<A: Arena>(
    live: &A,
    work: &mut A,
    d0: &Decision,
    path: &mut Vec<u16>,
    left: &mut u32,
) -> (Verdict, Vec<One>, Option<String>) {
    let mut codes = vec![u32::MAX; path.len()];
    let mut ones = Ones::default();
    let v = walk((live, live, work), d0, (path, &mut codes, &mut ones), left);
    let mut found = ones.first.unwrap_or_default();
    found.sort_by_key(|&(k, t, f, p)| (k as u8, t as u8, f, p));
    found.dedup();
    (v, found, ones.stall)
}

/// Whether `--memo` keeps the positions a search entered.
pub static MEMO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether `--trace` prints each node `search_from` visits.
pub static TRACE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// [`search`] from the position `start` at decision `d0`: each node replays its path from
/// `start`, and a path completes when it reaches a priority decision over a store other than
/// `base`'s (`base` is `start` for a listed action, the position before the begin for one
/// begun without the listing, `boards::check`).
pub fn search_from<A: Arena>(
    base: &A,
    start: &A,
    work: &mut A,
    d0: &Decision,
    path: &mut Vec<u16>,
    left: &mut u32,
) -> Verdict {
    // The caller's answers are priority answers, whose codes the order check never reads.
    let mut codes = vec![u32::MAX; path.len()];
    walk(
        (base, start, work),
        d0,
        (path, &mut codes, &mut Ones::default()),
        left,
    )
}

/// [`search_from`], with `codes` the code of each answer of `path`.
fn walk<A: Arena>(
    (base, start, work): (&A, &A, &mut A),
    d0: &Decision,
    (path, codes, ones): (&mut Vec<u16>, &mut Vec<u32>, &mut Ones),
    left: &mut u32,
) -> Verdict {
    if *left == 0 {
        return Verdict::OverLimit;
    }
    *left -= 1;
    work.restore(start);
    let mut d = *d0;
    for &i in path.iter() {
        match work.answer(&d, i) {
            Ok(Outcome::Decision(n)) => d = n,
            Ok(_) => return order::finish(start, work, d0, path, codes),
            Err(e) => {
                // `StepError::Stall`, a full capacity: kept when another path completes.
                if e.starts_with("Stall") {
                    ones.stall.get_or_insert_with(|| e.clone());
                }
                return Verdict::Error(e);
            }
        }
    }
    let trace = TRACE.load(std::sync::atomic::Ordering::Relaxed);
    if d.kind == DecisionKind::Priority {
        let same = work.same(base);
        if trace {
            eprintln!("  {path:?} priority, unchanged {same}: {}", work.board());
        }
        return if same {
            Verdict::Failed
        } else {
            order::finish(start, work, d0, path, codes)
        };
    }
    if MEMO.load(std::sync::atomic::Ordering::Relaxed) && ones.again(work, &d) {
        return Verdict::Failed;
    }
    let listed = work.list(&d);
    if trace {
        eprintln!(
            "  {path:?} {:?} {:?} {listed:x?}: {}",
            d.kind,
            d.topic,
            work.board()
        );
    }
    // Paying now (`DONE`) first, then the listed order.
    let mut order: Vec<u16> = (0..listed.len() as u16)
        .filter(|&i| !abandon(listed[usize::from(i)]))
        .collect();
    // Back at a board and its list from further up the path: the entry tried first there led round,
    // so the next one goes first here. None is left out.
    let here = (work.board(), listed.clone());
    let round = ones.above.iter().filter(|a| **a == here).count() % order.len().max(1);
    order.rotate_left(round);
    order.sort_by_key(|&i| class_of(listed[usize::from(i)]) != class::DONE);
    ones.above.push(here);
    let (mut over, mut err, mut ill) = (false, None, None);
    let one = listed.len() == 1 && !abandon(listed[0]);
    for i in order {
        path.push(i);
        codes.push(listed[usize::from(i)]);
        if one {
            let first = !ones.topics.contains(&Topic::Mana);
            ones.open
                .push((d.kind, d.topic, first, work.free_mana(listed[0])));
        }
        ones.topics.push(d.topic);
        let v = walk((base, start, work), d0, (path, codes, ones), left);
        if v == Verdict::Completed && ones.first.is_none() {
            ones.first = Some(ones.open.clone());
        }
        ones.topics.pop();
        if one {
            ones.open.pop();
        }
        path.pop();
        codes.pop();
        match v {
            Verdict::Completed => {
                ones.above.pop();
                return v;
            }
            Verdict::Illegal(e) => ill = ill.or(Some(e)),
            Verdict::Error(e) => err = err.or(Some(e)),
            Verdict::OverLimit => over = true,
            Verdict::Failed => {}
        }
    }
    ones.above.pop();
    if let Some(e) = ill {
        Verdict::Illegal(e)
    } else if let Some(e) = err {
        Verdict::Error(e)
    } else if over {
        Verdict::OverLimit
    } else {
        Verdict::Failed
    }
}

/// An action no answer carries out.
pub struct Fault {
    pub seed: u64,
    pub decision: u64,
    pub code: u32,
    pub card: u16,
    pub board: String,
    /// The engine's error text; empty for a dead end.
    pub error: String,
    /// The `--lists` table it happened at.
    pub table: Option<usize>,
}

/// What a run tried: the coverage.
#[derive(Default)]
pub struct Report {
    pub decisions: u64,
    pub tried: u64,
    pub completed: u64,
    pub failed: u64,
    pub over_limit: u64,
    /// Actions where no way completed and an answer was an engine error.
    pub errored: u64,
    /// Actions that only paths in an order the rules forbid complete (#6397), and one line each.
    pub illegal: u64,
    pub illegals: Vec<Fault>,
    /// The different abilities tried: (class, card, ability or face, mode).
    pub abilities: BTreeSet<(u8, u16, u8, u8)>,
    pub faults: Vec<Fault>,
    /// The engine errors, one per action counted in `errored`.
    pub errors: Vec<Fault>,
    /// The `--lists` table being played, if any.
    pub table: Option<usize>,
    /// `--under`: the priority decisions to check in a game, and its counts.
    pub under_cap: Option<u64>,
    pub under: under::Under,
    /// What the rules monitors saw broken (`monitors.rs`).
    pub monitors: monitors::Monitors,
}

/// Tries every listed cast and activation of priority decision `d` of `live`.
pub fn check_decision<A: Arena>(
    live: &mut A,
    work: &mut A,
    d: &Decision,
    at: (u64, u64),
    budget: u32,
    r: &mut Report,
) {
    let codes = live.list(d);
    r.decisions += 1;
    for (i, &c) in codes.iter().enumerate() {
        let (slot, ab, mode) = match operand::decode(c) {
            operand::Action::Cast { slot, face, mode } => (slot, face, mode),
            operand::Action::Activate { slot, ability } => (slot, ability, 0),
            _ => continue,
        };
        let card = live.card(slot);
        r.tried += 1;
        r.abilities.insert((class_of(c), card, ab, mode));
        let mut left = budget;
        let table = r.table;
        let fault = |error: String| Fault {
            seed: at.0,
            decision: at.1,
            code: c,
            card,
            board: live.board(),
            error,
            table,
        };
        match search(live, work, d, &mut vec![i as u16], &mut left) {
            Verdict::Completed => r.completed += 1,
            Verdict::OverLimit => r.over_limit += 1,
            Verdict::Failed => {
                r.failed += 1;
                r.faults.push(fault(String::new()));
            }
            Verdict::Error(e) => {
                r.errored += 1;
                r.errors.push(fault(e));
            }
            Verdict::Illegal(e) => {
                r.illegal += 1;
                r.illegals.push(fault(e));
            }
        }
    }
}

/// Game number `seed` of the fixed decks, dealt from `game_seed(NUMBERED, seed)`: see
/// [`play_from`]. `Ok(false)` when the release is absent.
fn play_seed(
    seed: u64,
    knobs: (u64, u32, u32),
    only: Option<u64>,
    r: &mut Report,
) -> Result<bool, String> {
    let e = dbg;
    let n = seed;
    monitors::start();
    let seed = gx_policy::seed::game_seed(gx_policy::seed::NUMBERED, n);
    let Some((mut w, d, _)) = RealWorld::commander_game(seed, Options::DEFAULT).map_err(e)? else {
        return Ok(false);
    };
    let Some((mut work, _, _)) = RealWorld::commander_game(seed, Options::DEFAULT).map_err(e)?
    else {
        return Ok(false);
    };
    let Some((mut aux, _, _)) = RealWorld::commander_game(seed, Options::DEFAULT).map_err(e)?
    else {
        return Ok(false);
    };
    play_from(n, knobs, only, r, (&mut w, [&mut work, &mut aux], d))?;
    Ok(true)
}

/// Plays a started game: every `every`th priority decision with an offer is checked, or only
/// decision number `only`. `work` is a world of the same program.
fn play_from(
    seed: u64,
    (every, turns, budget): (u64, u32, u32),
    only: Option<u64>,
    r: &mut Report,
    (w, [work, aux], mut d): (&mut RealWorld, [&mut RealWorld; 2], Decision),
) -> Result<(), String> {
    let (mut offers, mut checked) = (0u64, 0u64);
    while w.stats.turns <= turns {
        let at = w.stats.decisions;
        if let Some(cap) = r.under_cap
            && d.kind == DecisionKind::Priority
            && only.is_none_or(|n| n == at)
        {
            // `--under`: a decision where a mana ability is listed, at most `cap` a game.
            let mana = w.list(&d).iter().any(|&c| class_of(c) == class::MANA);
            offers += u64::from(mana);
            if mana && checked < cap && (only.is_some() || offers.is_multiple_of(every)) {
                checked += 1;
                monitors::on_copy(|| {
                    under::check_decision(
                        (&mut *w, &mut *work, &mut *aux),
                        &d,
                        (seed, at),
                        budget,
                        r,
                    )
                });
                r.monitors.drain(seed, at, "forced");
            }
        } else if d.kind == DecisionKind::Priority && only.is_none_or(|n| n == at) {
            let codes = w.list(&d);
            let any = codes
                .iter()
                .any(|&c| matches!(class_of(c), class::CAST | class::ACTIVATE));
            offers += u64::from(any);
            if any && (only.is_some() || offers.is_multiple_of(every)) {
                monitors::on_copy(|| {
                    check_decision(&mut *w, &mut *work, &d, (seed, at), budget, r)
                });
                r.monitors.drain(seed, at, "copy");
            }
        }
        let played = w.play(&d);
        r.monitors.drain(seed, at, "game");
        // An error is the game's own, whatever the monitors noted of it: the caller counts it.
        match played.map_err(dbg)? {
            Outcome::Decision(n) => d = n,
            _ => break,
        }
    }
    Ok(())
}

fn dbg<E: std::fmt::Debug>(e: E) -> String {
    format!("{e:?}")
}

fn print(r: &Report, dir: Option<&str>) {
    let under = r.under_cap.is_some();
    let replay = |f: &Fault| match (f.seed, f.table, dir) {
        (u64::MAX, ..) if under => {
            "offers --hand --under [--filter|--sac|--act|--bard|--wood|--parents|--tender|--gate]"
                .to_owned()
        }
        (u64::MAX, ..) => "offers --hand".to_owned(),
        (seed, Some(t), Some(d)) => {
            format!(
                "offers --lists {d} --table {t} --seed {seed} --decision {}",
                f.decision
            )
        }
        (seed, ..) => format!("offers --seed {seed} --decision {}", f.decision),
    };
    if under {
        return under::print(r, replay);
    }
    for f in &r.faults {
        println!(
            "FAIL seed={} decision={} action={:#010x} card={} board=[{}]\n  replay: {}",
            f.seed,
            f.decision,
            f.code,
            f.card,
            f.board,
            replay(f)
        );
    }
    for (kind, faults) in [("ERROR", &r.errors), ("ILLEGAL", &r.illegals)] {
        for f in faults {
            println!(
                "{kind} seed={} decision={} action={:#010x} card={} error={} board=[{}]\n  replay: {}",
                f.seed,
                f.decision,
                f.code,
                f.card,
                f.error,
                f.board,
                replay(f)
            );
        }
    }
    println!(
        "offers: decisions={} tried={} completed={} failed={} errored={} illegal={} over_limit={} abilities={}",
        r.decisions,
        r.tried,
        r.completed,
        r.failed,
        r.errored,
        r.illegal,
        r.over_limit,
        r.abilities.len()
    );
}

/// The hand-made position, the issue's first (`seed` is `u64::MAX`, no game).
pub fn run_hand(budget: u32, r: &mut Report) {
    let (mut live, d) = hand::Hand::start();
    let (mut work, _) = hand::Hand::start();
    check_decision(&mut live, &mut work, &d, (u64::MAX, 0), budget, r);
}

/// The hand-made position of `--under`: see `hand.rs`.
pub fn run_hand_under(budget: u32, which: &str, r: &mut Report) {
    let start = |_: usize| match which {
        "filter" => hand::Hand::filter(),
        "sac" => hand::Hand::sac(),
        "act" => hand::Hand::act(),
        "wright" => hand::Hand::wright(false),
        "tap" => hand::Hand::under(),
        w => hand::Hand::real(w).expect("the card-data release and a known position"),
    };
    let ((mut live, d), (mut work, _), (mut aux, _)) = (start(0), start(1), start(2));
    under::check_decision(
        (&mut live, &mut work, &mut aux),
        &d,
        (u64::MAX, 0),
        budget,
        r,
    );
}

/// `--seeds N` games from seed `--first`.
pub fn run_games(
    first: u64,
    seeds: u64,
    knobs: (u64, u32, u32),
    r: &mut Report,
) -> Result<bool, String> {
    for seed in first..first + seeds {
        if !play_seed(seed, knobs, None, r)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Every seed on every table of `--lists` (or only table `only_table`), the tables named on stdout.
fn run_tables(
    pool: &gx_bench::real_cmdr::link::Pool,
    groups: &[Vec<(String, String)>],
    (first, seeds, only_table): (u64, u64, Option<usize>),
    knobs: (u64, u32, u32),
    only: Option<u64>,
    r: &mut Report,
) -> Result<(), String> {
    for (k, group) in groups
        .iter()
        .enumerate()
        .filter(|(k, _)| only_table.is_none_or(|t| t == *k))
    {
        let stems: Vec<&str> = group.iter().map(|(s, _)| s.as_str()).collect();
        println!("table {k}: {}", stems.join(" "));
        let mut t = match lists::table(pool, group) {
            Ok(t) => t,
            Err(e) => {
                let e: String = e.chars().take(200).collect();
                println!("table {k}: SKIP, the lists do not link: {e}");
                continue;
            }
        };
        r.table = Some(k);
        let range = if only.is_some() {
            first..first + 1
        } else {
            first..first + seeds
        };
        for seed in range {
            monitors::start();
            let d = t.start(gx_policy::seed::game_seed(gx_policy::seed::NUMBERED, seed))?;
            play_from(
                seed,
                knobs,
                only,
                r,
                (&mut t.live, [&mut t.work, &mut t.aux], d),
            )?;
        }
    }
    Ok(())
}

pub fn cli(args: &[String]) -> std::process::ExitCode {
    let get = |k: &str, d: u64| -> u64 {
        args.iter()
            .position(|a| a == k)
            .and_then(|i| args.get(i + 1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(d)
    };
    let has = |k: &str| args.iter().any(|a| a == k);
    if has("--monitor-mask") {
        monitors::only(get("--monitor-mask", 0) as u32);
    }
    let dir = args
        .iter()
        .position(|a| a == "--lists")
        .and_then(|i| args.get(i + 1))
        .map(String::as_str);
    let knobs = (
        get("--every", 16).max(1),
        get("--turns", 6) as u32,
        get("--budget", if has("--under") { 3000 } else { 300 }) as u32,
    );
    let mut r = Report::default();
    let only = has("--decision").then(|| get("--decision", 0));
    r.under_cap = has("--under").then(|| get("--decisions", 5));
    if has("--memo") {
        MEMO.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if has("--trace") {
        TRACE.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if has("--boards") || has("--board") || has("--boards-corpus") {
        return boards_cli(args, &get, knobs.2);
    }
    if has("--hand") && has("--under") {
        let which = [
            "filter", "sac", "act", "bard", "wood", "parents", "tender", "gate",
        ]
        .into_iter()
        .find(|w| has(&format!("--{w}")));
        run_hand_under(knobs.2, which.unwrap_or("tap"), &mut r);
    } else if has("--hand") {
        run_hand(knobs.2, &mut r);
    } else if let Some(dir) = dir {
        let mut go = || -> Result<bool, String> {
            let groups = lists::read(std::path::Path::new(dir))?;
            let pool = match gx_bench::real_cmdr::link::Pool::load() {
                Ok(p) => p,
                Err(gx_bench::real::Missing::Absent) => return Ok(false),
                Err(e) => return Err(format!("{e:?}")),
            };
            let table = has("--table").then(|| get("--table", 0) as usize);
            let seeds = (get("--first", 1), get("--seeds", 4), table);
            if has("--judge") {
                let mut n = shadow::Count::default();
                shadow::games(&pool, &groups, seeds, (knobs.1, knobs.2), &mut n)?;
                n.print();
                return Ok(true);
            }
            let seeds = (only.map_or(seeds.0, |_| get("--seed", 1)), seeds.1, seeds.2);
            run_tables(&pool, &groups, seeds, knobs, only, &mut r)?;
            Ok(true)
        };
        match go() {
            Ok(true) => {}
            Ok(false) => return skip(),
            Err(e) => return fail(&e),
        }
    } else if only.is_some() {
        match play_seed(get("--seed", 1), knobs, only, &mut r) {
            Ok(true) => {}
            Ok(false) => return skip(),
            Err(e) => return fail(&e),
        }
    } else {
        match run_games(get("--first", 1), get("--seeds", 4), knobs, &mut r) {
            Ok(true) => {}
            Ok(false) => return skip(),
            Err(e) => return fail(&e),
        }
    }
    print(&r, dir);
    r.monitors.print("offers");
    std::process::ExitCode::from(u8::from(
        has("--strict") && !(r.faults.is_empty() && r.errors.is_empty() && r.illegals.is_empty()),
    ))
}

/// `--boards`, `--board` and `--boards-corpus` (`boards.rs`).
fn boards_cli(
    args: &[String],
    get: &dyn Fn(&str, u64) -> u64,
    budget: u32,
) -> std::process::ExitCode {
    let pool = match gx_bench::real_cmdr::link::Pool::load() {
        Ok(p) => p,
        Err(gx_bench::real::Missing::Absent) => return skip(),
        Err(e) => return fail(&format!("{e:?}")),
    };
    let has = |k: &str| args.iter().any(|a| a == k);
    if has("--boards-corpus") {
        boards::corpus(&pool, get("--per", 3) as usize);
        return std::process::ExitCode::SUCCESS;
    }
    let mut b = boards::Boards::default();
    if let Some(text) = args
        .iter()
        .position(|a| a == "--board")
        .and_then(|i| args.get(i + 1))
    {
        let parts: Vec<&str> = text.split(';').collect();
        let ids = |k: usize| -> Vec<&'static str> {
            let p = parts.get(k).copied().unwrap_or("");
            p.split_whitespace()
                .map(|s| &*Box::leak(s.to_owned().into_boxed_str()))
                .collect()
        };
        let life = parts
            .get(3)
            .and_then(|l| l.trim().parse().ok())
            .unwrap_or(20);
        b.bare = has("--hands");
        if has("--judge") {
            let zones = ([ids(0), ids(1), ids(2)], life);
            let mut n = shadow::Count::default();
            let i = args.iter().position(|a| a == "--tapped");
            n.tapped = i.and_then(|i| args.get(i + 1)).cloned();
            let at = (0, get("--orders", 1));
            shadow::one(&pool, &zones, at, (b.bare, budget), &mut n);
            n.print();
            return std::process::ExitCode::SUCCESS;
        }
        monitors::start();
        match boards::check(&pool, &[ids(0), ids(1), ids(2)], life, budget, &mut b) {
            Some(found) => found
                .iter()
                .for_each(|f| println!("{} card={} what={:?} {}", f.kind, f.card, f.what, f.error)),
            None => println!("board: does not link or reach a main phase"),
        }
        b.monitors.drain(0, 0, "forced");
        b.monitors.print("offers --board");
        return std::process::ExitCode::SUCCESS;
    }
    let first = get("--first", 1);
    let cards = if has("--taps") {
        &taps::TAPS
    } else if has("--herd") {
        &herd::HERD
    } else if has("--hands") {
        &hands::HANDS
    } else if has("--twice-yard") {
        &twice::YARD
    } else if has("--twice-life") {
        &twice::LIFE
    } else if has("--twice-fed") {
        &twice::FED
    } else if has("--twice-tap") {
        &twice::TAP
    } else if has("--twice-eased") {
        &twice::EASED
    } else {
        &corpus::CORPUS
    };
    if has("--judge") {
        let seeds = first..first + get("--seeds", 64);
        let mut n = shadow::Count::default();
        shadow::run(&pool, cards, seeds, (get("--orders", 1), budget), &mut n);
        n.print();
        return std::process::ExitCode::SUCCESS;
    }
    if has("--answers") {
        answers::run(&pool, cards, first..first + get("--seeds", 64));
        return std::process::ExitCode::SUCCESS;
    }
    if has("--windows") {
        let seeds = first..first + get("--seeds", 64);
        windows::run(&pool, cards, seeds, budget, has("--judged"));
        return std::process::ExitCode::SUCCESS;
    }
    boards::run(
        &pool,
        cards,
        first..first + get("--seeds", 64),
        budget,
        &mut b,
    );
    boards::print(&pool, cards, &b, has("--min").then_some(budget));
    b.monitors.print("offers --boards");
    std::process::ExitCode::from(u8::from(has("--strict") && !b.found.is_empty()))
}

fn skip() -> std::process::ExitCode {
    eprintln!("offers: SKIP: {}", gx_front::ogram::ABSENT);
    std::process::ExitCode::SUCCESS
}

fn fail(e: &str) -> std::process::ExitCode {
    eprintln!("offers: error: {e}");
    std::process::ExitCode::from(2)
}
