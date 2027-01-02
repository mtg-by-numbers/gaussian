//! The permanent payment check: what the engine offers against a program that tries every order
//! of making mana (docs/hld/16-scenarios.md, "The payment check").
//!
//! A play that can be paid for has to be offered (CR 601.2g, 601.3, 602.2b), and one that no
//! order pays for must not be. `truth.rs` answers that from the rules and shares no code with the
//! engine; `cards.txt` is read by hand from the printed cards. The boards are the smallest ones of
//! the payment bugs so far (`fixed.txt`) and boards dealt from a fixed seed (`deal.rs`).
//!
//! Where a play can be paid for, automatic payment is let loose on it too (`auto.rs`): it must not
//! lose the play, and not ask for mana that a tap makes. And the first payment window of the
//! play has to list what leads to a finished payment. `truth.rs` can also leave out every source that
//! costs more than its own tap, for the game option "taps only".
//!
//! `known.txt` lists the boards that the engine still gets wrong, each with its open issue. The
//! check fails when a board outside the list is wrong, and when a listed board comes out right:
//! then its line goes, in the change that cured it. A line also says what is wrong, so one mistake
//! cannot take the place of another.
//!
//! A pull request plays the fixed boards, the listed ones and the first of each deal, in two targets
//! (`_shard_e` in a test's name, `pr_shards` in BUILD.bazel). The deals in full
//! (`deal_shard_*`) run every two hours on main (`manual` there).

gx_alloc::install!();

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use gx_scenario::ledger::{self, Pin};
use gx_scenario::run::engine::{CoreEngine, Mutation};
use gx_scenario::run::{self, Failure, Outcome};
use gx_scenario::dsl;

#[path = "payment_truth/auto.rs"]
mod auto;
#[path = "payment_truth/board.rs"]
mod board;
#[path = "payment_truth/cards.rs"]
mod cards;
#[path = "payment_truth/deal.rs"]
mod deal;
#[path = "payment_truth/search.rs"]
mod search;
#[path = "payment_truth/truth.rs"]
mod truth;

use board::{Board, How};
use cards::Cards;

/// Boards of each deal that a pull request plays.
const FIRST: u32 = 1_500;
/// Those that are begun there, too: automatic payment takes several games for each.
const FIRST_BEGUN: u32 = 500;
/// How many of each the packed search is asked about, and one in how many of the listed ones.
const FIRST_SEARCHED: u32 = 150;
const KNOWN_SEARCHED: usize = 8;
/// Boards of each deal.
const FULL: u32 = 6_000;
/// Shards of the full deal, one test function each.
const SHARDS: u32 = 4;

fn file(name: &str) -> String {
    let own = Path::new("crates/gx-scenario/tests/payment_truth").join(name);
    let cargo = option_env!("CARGO_MANIFEST_DIR")
        .map(|m| Path::new(m).join("tests/payment_truth").join(name));
    let at: Vec<PathBuf> = [Some(own), cargo].into_iter().flatten().collect();
    let p = at.iter().find(|p| p.is_file());
    let p = p.unwrap_or_else(|| panic!("no {name} at {at:?}"));
    std::fs::read_to_string(p).expect("a readable list")
}

/// The lines of a list without comments.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
}

struct Check {
    cards: Cards,
    pin: Pin,
    /// The wrong boards of open issues: the issue, and what is wrong.
    known: BTreeMap<Board, (String, Came)>,
    /// Whether the engine compares its counts with the searches they save (`mutant::compared`).
    compare: bool,
    /// The wrong engine that is asked what it offers; `None` for the real one.
    engine: Mutation,
}

/// What came of one board.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Came {
    Right,
    /// The play can be paid for and is not offered.
    Hidden,
    /// No order of mana abilities pays for it, and it is offered.
    Unpayable,
    /// The payment ends in another place than the rules say.
    PaidWrong,
    /// The engine panicked.
    Stopped,
    /// Automatic payment ends in an error.
    AutoError,
    /// Automatic payment takes the play back, or gets to where no answer pays for it any more.
    AutoUndone,
    /// Automatic payment asks for mana that sources make which do nothing but tap for it.
    AutoAsks,
    /// The payment window lists nothing that leads to a finished payment.
    WindowStuck,
    /// The window leaves out a mana ability that can be used now and leads there.
    WindowHides,
    /// The window lists one that leads nowhere, where the design promises not to.
    WindowDeadEnd,
}

impl Came {
    fn word(self) -> &'static str {
        match self {
            Came::Right => "right",
            Came::Hidden => "payable but hidden",
            Came::Unpayable => "offered but not payable",
            Came::PaidWrong => "paid wrongly",
            Came::Stopped => "the engine stops",
            Came::AutoError => "automatic payment ends in an error",
            Came::AutoUndone => "automatic payment undoes the play",
            Came::AutoAsks => "automatic payment asks for mana that a tap makes",
            Came::WindowStuck => "the window lists nothing that pays",
            Came::WindowHides => "the window hides a way to pay",
            Came::WindowDeadEnd => "the window lists a dead end",
        }
    }

    /// The word of a line of known.txt.
    fn tagged(tag: &str) -> Came {
        match tag {
            "hidden" => Came::Hidden,
            "unpayable" => Came::Unpayable,
            "paid-wrong" => Came::PaidWrong,
            "stops" => Came::Stopped,
            "auto-error" => Came::AutoError,
            "auto-undone" => Came::AutoUndone,
            "auto-asks" => Came::AutoAsks,
            "window-stuck" => Came::WindowStuck,
            "window-hides" => Came::WindowHides,
            "window-dead-end" => Came::WindowDeadEnd,
            _ => panic!("known.txt: no such kind: {tag}"),
        }
    }
}

/// How a scenario ran.
enum Ran {
    Holds,
    Differs,
    /// The engine did not take a step.
    Refused,
    Stopped,
}

struct Got {
    board: Board,
    came: Came,
}

impl Check {
    /// `None` without the card release: there is nothing to play.
    fn new() -> Option<Check> {
        if gx_front::ogram::default_dir().is_none() {
            println!("payment check: skipped, no card release (tools/cards/fetch.sh)");
            return None;
        }
        let root = ledger::root().expect("the repository root");
        let ids = std::fs::read_to_string(root.join("tools/spike/cr-ids.txt")).expect("the pin");
        let mut known = BTreeMap::new();
        for l in lines(&file("known.txt")) {
            let mut w = l.splitn(3, ' ');
            let (issue, tag) = (w.next().expect("ISSUE"), w.next().expect("KIND"));
            let b = Board::parse(w.next().expect("a board"));
            let old = known.insert(b, (issue.to_string(), Came::tagged(tag)));
            assert!(old.is_none(), "known.txt has this board twice: {l}");
        }
        Some(Check {
            cards: Cards::parse(&file("cards.txt")),
            pin: Pin::parse(&ids),
            known,
            compare: false,
            engine: Mutation::None,
        })
    }

    fn run(&self, b: &Board, text: &str) -> Ran {
        let sc = dsl::parse(text).unwrap_or_else(|e| panic!("{b}: {e:?}\n{text}"));
        let run = || run::run_traced(&sc, &self.pin, &mut CoreEngine::mutant(self.engine));
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)) {
            Ok((Outcome::Pass, _)) => Ran::Holds,
            Ok((Outcome::Fail(_), Some(Failure::Expectation))) => Ran::Differs,
            Ok((Outcome::Fail(_), Some(Failure::Refused))) if b.dear || b.how == How::ByHand => Ran::Refused,
            Ok((out, why)) => panic!("{b} was not played: {why:?} {out:?}\n{text}"),
            Err(_) => Ran::Stopped,
        }
    }

    /// `None`: too many orders to try, or not a board for a payment.
    fn one(&self, b: &Board) -> Option<Came> {
        match b.how {
            How::Auto => return self.auto(b),
            How::Window => return self.window(b),
            How::Offered | How::ByHand => {}
        }
        let ask = b.how(How::Offered);
        let payable = truth::payable(&self.cards, &ask)?;
        let offered = match self.run(&ask, &ask.scenario(&self.cards, None)) {
            Ran::Holds => true,
            Ran::Differs => false,
            // Aimed: the cast itself. It has another target, which costs no more.
            Ran::Refused => {
                let plain = Board { dear: false, ..ask };
                return Some(match truth::payable(&self.cards, &plain)? {
                    true => Came::Hidden,
                    false => Came::Right,
                });
            }
            Ran::Stopped => return Some(Came::Stopped),
        };
        if b.how == How::ByHand {
            let paid = truth::paid(&self.cards, b)?;
            // What is not offered cannot be paid; `ask` is the board that says whether it should be.
            if !offered {
                return Some(Came::Right);
            }
            return Some(match self.run(b, &b.scenario(&self.cards, Some(&paid))) {
                Ran::Holds => Came::Right,
                // Each step is one that the rules allow, so a refused one is wrong too.
                Ran::Differs | Ran::Refused => Came::PaidWrong,
                Ran::Stopped => Came::Stopped,
            });
        }
        Some(match (payable, offered) {
            (true, false) => Came::Hidden,
            (false, true) => Came::Unpayable,
            _ => Came::Right,
        })
    }

    /// Automatic payment has to pay for what can be paid for: with no question, or so that some
    /// answers to its questions pay (CR 601.2g, 601.2h). `None`: too many answers to try.
    fn auto(&self, b: &Board) -> Option<Came> {
        let ask = b.how(How::Offered);
        // A play that is hidden, or offered and not payable, is the matter of `ask` itself.
        if !truth::payable(&self.cards, &ask)? || self.one(&ask)? != Came::Right {
            return Some(Came::Right);
        }
        let end = || auto::pay(b, &b.scenario(&self.cards, None));
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(end)) {
            // What only taps for mana is not the player's to choose, unless a pip leaves them a choice.
            Ok(auto::End::PaidByHand) if truth::one_way(&self.cards, &ask) => {
                let plain = truth::payable_from(&self.cards, &ask, truth::Sources::Plain)?;
                Some(if plain { Came::AutoAsks } else { Came::Right })
            }
            Ok(auto::End::Paid | auto::End::PaidByHand) => Some(Came::Right),
            Ok(auto::End::Error) => Some(Came::AutoError),
            Ok(auto::End::Undone) => Some(Came::AutoUndone),
            Ok(auto::End::TooMany) => None,
            Ok(auto::End::NotPlayed(why)) => panic!("{b} was not played: {why}"),
            Err(_) => Some(Came::Stopped),
        }
    }

    /// The first payment window lists what leads to a finished payment (CR 601.2g, 605.3a).
    fn window(&self, b: &Board) -> Option<Came> {
        let ask = b.how(How::Offered);
        if !truth::payable(&self.cards, &ask)? || self.one(&ask)? != Came::Right {
            return Some(Came::Right);
        }
        let entries = truth::window(&self.cards, b)?;
        let name = |e: &truth::Entry| (e.of.map_or("h".into(), |i| format!("k{i}")), e.index);
        let names: Vec<(String, usize)> = entries.iter().map(name).collect();
        if names.is_empty() {
            return Some(Came::Right);
        }
        let read = || auto::window(&b.scenario(&self.cards, None), &names);
        let listed = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)) {
            Ok(Ok(Some(listed))) => listed,
            Ok(Ok(None)) => return Some(Came::Right),
            Ok(Err(why)) => panic!("{b} was not played: {why}"),
            Err(_) => return Some(Came::Stopped),
        };
        let all = || entries.iter().zip(&listed);
        for ((e, l), (n, i)) in all().zip(&names) {
            if *l != e.leads && (e.leads || e.promised) {
                let what = if *l { "listed, leads nowhere" } else { "leads there, not listed" };
                println!("{b}: @{n} ability {i}: {what}");
            }
        }
        Some(if !all().any(|(e, l)| *l && e.leads) {
            Came::WindowStuck
        } else if all().any(|(e, l)| !*l && e.leads) {
            Came::WindowHides
        } else if all().any(|(e, l)| *l && e.promised && !e.leads) {
            Came::WindowDeadEnd
        } else {
            Came::Right
        })
    }

    /// Plays the boards; a board with too many orders to try is left out.
    fn play(&self, boards: &[Board]) -> Vec<Got> {
        let one = |b: &Board| match self.compare {
            true => gx_state::mutant::compared(|| self.one(b)),
            false => self.one(b),
        };
        let all = run::par_map(boards, run::threads(), |b| (b.clone(), one(b)));
        let left_out = all.iter().filter(|g| g.1.is_none()).count();
        println!(
            "{} boards, {left_out} of them with too many orders",
            all.len()
        );
        assert!(left_out * 100 <= all.len(), "too many boards left out");
        all.into_iter()
            .filter_map(|(board, came)| came.map(|came| Got { board, came }))
            .collect()
    }

    /// The scenario that shows the board's answer.
    fn text(&self, b: &Board) -> String {
        let paid = (b.how == How::ByHand).then(|| truth::paid(&self.cards, b)).flatten();
        b.scenario(&self.cards, paid.as_ref())
    }

    /// The board without every permanent and setting that the same mistake does not need.
    fn smallest(&self, g: &Got) -> Board {
        let same = |b: &Board| self.one(b) == Some(g.came);
        let mut best = g.board.clone();
        let mut again = true;
        while again {
            again = false;
            let mut less: Vec<Board> = (0..best.perms.len())
                .map(|i| {
                    let mut b = best.clone();
                    b.perms.remove(i);
                    b
                })
                .collect();
            less.push(Board {
                seats: 2,
                ..best.clone()
            });
            less.push(Board {
                life_mod: None,
                ..best.clone()
            });
            less.push(Board {
                pool: String::new(),
                ..best.clone()
            });
            if let Some(b) = less.into_iter().find(|b| *b != best && same(b)) {
                best = b;
                again = true;
            }
        }
        best
    }

    /// Fails on a wrong board that is not listed, or listed for another mistake, and on a listed
    /// one that is right.
    fn hold(&self, all: &[Got]) {
        let mut said = String::new();
        let new: Vec<&Got> = all
            .iter()
            .filter(|g| g.came != Came::Right)
            .filter(|g| self.known.get(&g.board).is_none_or(|k| k.1 != g.came))
            .collect();
        for (i, g) in new.iter().enumerate() {
            said += &format!("{}: {}\n", g.came.word(), g.board);
            if let Some((issue, was)) = self.known.get(&g.board) {
                said += &format!("  listed under {issue} as: {}\n", was.word());
            }
            if i < 5 {
                let b = self.smallest(g);
                said += &format!("  smallest: {b}\n");
                if i == 0 {
                    said += &format!("  as a scenario:\n{}\n", self.text(&b));
                }
            }
        }
        let cured = all.iter().filter(|g| g.came == Came::Right);
        let mut lines = 0;
        for g in cured {
            if let Some((issue, _)) = self.known.get(&g.board) {
                lines += 1;
                said += &format!("cured, remove from known.txt: {issue} {}\n", g.board);
            }
        }
        let wrong = all.iter().filter(|g| g.came != Came::Right).count();
        println!("{} played, {wrong} wrong", all.len());
        assert!(
            said.is_empty(),
            "{} boards newly wrong, {lines} listed boards right\n{said}",
            new.len()
        );
    }

    fn dealt(&self, take: impl Fn(u32) -> bool, n: u32) -> Vec<Board> {
        // A pull request plays fewer of the newest deal, to stay in its time.
        let most = |d| match d {
            deal::Deal::Counters if n < FULL => (n / 5).max(FIRST_SEARCHED),
            _ => n,
        };
        let all: BTreeSet<Board> = deal::DEALS
            .into_iter()
            .flat_map(|d| (0..most(d)).map(move |i| (d, i)))
            .filter(|&(_, i)| take(i))
            .map(|(d, i)| deal::board(&self.cards, d, i))
            .collect();
        all.into_iter().collect()
    }
}

impl Check {
    /// The boards whose play can be paid for, for automatic payment to pay and to read the payment
    /// window of.
    fn begun(&self, boards: &[Board]) -> Vec<Board> {
        let offered = boards.iter().filter(|b| b.how == How::Offered);
        let payable = offered.filter(|b| truth::payable(&self.cards, b) == Some(true));
        payable
            .flat_map(|b| [b.how(How::Auto), b.how(How::Window)])
            .collect()
    }
}

/// A card that stops compiling would take its boards out of the check: it fails here by its id.
#[test]
fn every_card_of_the_table_can_be_played_shard_e() {
    let Some(c) = Check::new() else { return };
    let ids = (c.cards.perms.iter().map(|p| &p.id))
        .chain(c.cards.spells.iter().map(|s| &s.id))
        .chain(c.cards.hosts.iter().map(|h| &h.perm.id))
        .chain(c.cards.mods.iter().map(|m| &m.0.id));
    let ids: Vec<&String> = ids.collect();
    let fails = run::par_map(&ids, run::threads(), |id| {
        let text = format!(
            "scenario one-card\ncites 601.2g\nsource cr-rule 601.2g\nseats 2\nformat duel\ntag cast \
             mana oracle\ndef \"Card\" oracle {id}\n\n[setup]\nlife p1 7\ncard p1 hand \"Card\" as \
             @c\nturn p1 main1\npriority p1\n\n[expect]\nlife p1 7\n"
        );
        let sc = dsl::parse(&text).expect("a scenario");
        let out = run::run(&sc, &c.pin, &mut CoreEngine::new());
        (out != Outcome::Pass).then(|| format!("{id}: {out:?}"))
    });
    let fails: Vec<String> = fails.into_iter().flatten().collect();
    assert!(fails.is_empty(), "{}", fails.join("\n"));
}

/// `fixed.txt`: the boards of the payment bugs so far. Each has the answer that its issue gives
/// from the rules, so the program that tries every order is itself checked here. The engine compares
/// each count of a payment window with the search that it saves, here and in no other test.
#[test]
fn the_boards_of_the_payment_bugs_shard_e() {
    let Some(mut c) = Check::new() else { return };
    c.compare = true;
    let (mut boards, mut alone) = (Vec::new(), Vec::new());
    for l in lines(&file("fixed.txt")) {
        let mut w = l.splitn(3, ' ');
        let (issue, says) = (w.next().expect("ISSUE"), w.next().expect("yes, no or alone"));
        let b = Board::parse(w.next().expect("a board"));
        let t = truth::payable(&c.cards, &b.how(How::Offered));
        assert_eq!(t, Some(says != "no"), "payable, says {issue}: {b}");
        if says == "alone" {
            alone.push(b.clone());
        }
        boards.push(b);
    }
    boards.extend(c.begun(&boards));
    c.hold(&c.play(&boards));
    let asks = |b: &Board| !matches!(auto::pay(b, &b.scenario(&c.cards, None)), auto::End::Paid);
    let asks: Vec<String> = alone.iter().filter(|b| asks(b)).map(Board::to_string).collect();
    assert!(asks.is_empty(), "automatic payment asks for mana:\n{}", asks.join("\n"));
}

#[test]
fn the_known_wrong_boards_are_still_wrong() {
    let Some(c) = Check::new() else { return };
    let boards: Vec<Board> = c.known.keys().cloned().collect();
    if !boards.is_empty() {
        c.hold(&c.play(&boards));
    }
}

#[test]
fn the_first_dealt_boards_shard_e() {
    let Some(c) = Check::new() else { return };
    c.hold(&c.play(&c.dealt(|_| true, FIRST)));
}

/// The deal of counters has the boards that find an engine which gives one counter to the cost and to the mana
/// (CR 118.3, 601.2h).
#[test]
fn the_deal_of_counters_finds_what_counts_them_twice_shard_e() {
    let Some(mut c) = Check::new().filter(|_| gx_state::mutant::LIVE) else { return };
    let boards: Vec<Board> = (0..FIRST_SEARCHED).map(|i| deal::board(&c.cards, deal::Deal::Counters, i)).collect();
    for name in ["CountersSumReadOnce", "CounterPartNotAsked"] {
        c.engine = Mutation::by_name(name).expect("a wrong engine");
        let found = c.play(&boards).iter().filter(|g| g.came == Came::Unpayable).count();
        println!("{name}: {found} of {} boards offered and not payable", boards.len());
        assert!(found != 0, "{name}");
    }
}

#[test]
fn the_first_dealt_boards_are_begun_shard_e() {
    let Some(c) = Check::new() else { return };
    c.hold(&c.play(&c.begun(&c.dealt(|_| true, FIRST_BEGUN))));
}

/// Whether part `n` of the full deal plays the boards with number `i`, where the part itself runs as
/// `of` processes and this is number `at` of them.
fn plays(i: u32, n: u32, (at, of): (u32, u32)) -> bool {
    i % SHARDS == n && i / SHARDS % of == at
}

/// Which process of how many this is, from the variables Bazel sets for a target with a `shard_count`;
/// without them, the only one. Bazel wants the file touched: that says the test takes its share.
fn process() -> (u32, u32) {
    let number = |name| {
        let v = std::env::var(name).ok()?;
        Some(v.parse::<u32>().expect("a number"))
    };
    let Some(of) = number("TEST_TOTAL_SHARDS") else {
        return (0, 1);
    };
    let at = number("TEST_SHARD_INDEX").expect("the number of this process");
    assert!(at < of, "process {at} of {of}");
    if let Some(p) = std::env::var_os("TEST_SHARD_STATUS_FILE") {
        std::fs::write(p, "").expect("the file that says so");
    }
    (at, of)
}

/// However many processes a part runs as, each number is played by one of them, and together they
/// play the whole deal.
#[test]
fn the_parts_together_play_each_number_once() {
    for of in 1..=5 {
        let all = || (0..SHARDS).flat_map(move |n| (0..of).map(move |at| (n, (at, of))));
        for i in 0..FULL {
            let who = all().filter(|&(n, p)| plays(i, n, p)).count();
            assert_eq!(who, 1, "number {i}, {of} processes a part");
        }
    }
    let Some(c) = Check::new() else { return };
    let whole: BTreeSet<Board> = c.dealt(|_| true, FULL).into_iter().collect();
    println!("{} different boards in the full deal", whole.len());
    let parts = (0..SHARDS).flat_map(|n| (0..3).map(move |at| (n, (at, 3))));
    let parts = parts.flat_map(|(n, p)| c.dealt(|i| plays(i, n, p), FULL));
    assert_eq!(parts.collect::<BTreeSet<Board>>(), whole);
}

fn shard(n: u32) {
    let me = process();
    let Some(c) = Check::new() else { return };
    let mut boards = c.dealt(|i| plays(i, n, me), FULL);
    boards.extend(c.begun(&boards));
    c.hold(&c.play(&boards));
}

#[test]
#[ignore = "the full deal: every two hours on main"]
fn deal_shard_a() {
    shard(0);
}

#[test]
#[ignore = "the full deal: every two hours on main"]
fn deal_shard_b() {
    shard(1);
}

#[test]
#[ignore = "the full deal: every two hours on main"]
fn deal_shard_c() {
    shard(2);
}

#[test]
#[ignore = "the full deal: every two hours on main"]
fn deal_shard_d() {
    shard(3);
}

impl Check {
    /// Holds what the packed search says of `boards` against every order: no answer may be wrong, and
    /// few may be missing. Where the game does not come to the payment nothing is asked.
    fn hold_search(&self, boards: &[Board]) {
        let plays: BTreeSet<Board> = boards.iter().map(|b| b.how(How::Offered)).collect();
        let plays: Vec<Board> = plays.into_iter().collect();
        let all = run::par_map(&plays, run::threads(), |b| self.searched(b));
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        let (mut wrong, mut none) = (Vec::new(), 0);
        for s in all.iter().flatten() {
            *counts.entry(s.word()).or_default() += 1;
            none += usize::from(s.answer.is_none() && s.asked);
            if s.answer.is_none() && std::env::var_os("GX_ASKED_LIMITS").is_some() {
                println!("none {}: {}", s.board, s.word());
            }
            if s.wrong() {
                wrong.push(format!("{}: {}: {}", s.board, s.word(), s.why));
            }
        }
        for (word, n) in &counts {
            println!("{n:6} {word}");
        }
        assert!(wrong.is_empty(), "{} wrong\n{}", wrong.len(), wrong.join("\n"));
        let most = plays.len().max(200) / 20;
        assert!(none <= most, "{none} of {} without an answer", plays.len());
    }
}

/// The packed search is right about the boards of the bugs, some of the listed ones and the first of
/// each deal.
#[test]
fn the_packed_search_says_what_every_order_says() {
    let Some(c) = Check::new().filter(|_| cfg!(debug_assertions)) else { return };
    let fixed = file("fixed.txt");
    let mut boards = c.dealt(|_| true, FIRST_SEARCHED);
    boards.extend(lines(&fixed).filter_map(|l| l.splitn(3, ' ').last()).map(Board::parse));
    boards.extend(c.known.keys().step_by(KNOWN_SEARCHED).cloned());
    c.hold_search(&boards);
}

/// The same for the full deal and every listed board, or for the boards of the file `GX_PAYMENT_BOARDS` names.
#[test]
#[ignore = "the full deal: a tool, not a check"]
fn the_packed_search_on_the_full_deal() {
    let Some(c) = Check::new().filter(|_| cfg!(debug_assertions)) else { return };
    let boards: Vec<Board> = match std::env::var("GX_PAYMENT_BOARDS") {
        Ok(p) => lines(&std::fs::read_to_string(p).expect("the file"))
            .map(Board::parse)
            .collect(),
        Err(_) => {
            let mut all = c.dealt(|_| true, FULL);
            all.extend(c.known.keys().cloned());
            all
        }
    };
    c.hold_search(&boards);
}

/// The game option "taps only" leaves sources out, so it can only make fewer plays payable.
#[test]
fn taps_only_pays_for_no_more() {
    let cards = Cards::parse(&file("cards.txt"));
    let from = |b: &str, s| truth::payable_from(&cards, &Board::parse(b), s);
    let (all, taps) = (truth::Sources::All, truth::Sources::TapsOnly);
    // A source that is given up is left out; one that only taps is not, and its life still counts.
    for (b, by_all, by_taps) in [
        ("cast 04be1e69 life 20 : 32e5339e", true, false),
        ("cast 04be1e69 life 20 : b34bb2dc", true, true),
    ] {
        assert_eq!(from(b, all), Some(by_all), "{b}");
        assert_eq!(from(b, taps), Some(by_taps), "{b}");
    }
    for d in deal::DEALS {
        for i in 0..FIRST {
            let b = deal::board(&cards, d, i).how(How::Offered);
            let few = truth::payable_from(&cards, &b, taps);
            assert!(few == Some(false) || truth::payable(&cards, &b) != Some(false), "{b}");
        }
    }
}

/// Plays the boards of the file `GX_PAYMENT_BOARDS` names, one a line, or the full deal without
/// it, and prints each answer, and the smallest board of each wrong one. For whoever works on
/// a payment bug: `cargo test -p gx-scenario --test tests -- --ignored --nocapture play_a_file`.
#[test]
#[ignore = "a tool, not a check"]
fn play_a_file() {
    let Some(c) = Check::new() else { return };
    let boards: Vec<Board> = match std::env::var("GX_PAYMENT_BOARDS") {
        Ok(p) => lines(&std::fs::read_to_string(p).expect("the file"))
            .map(Board::parse)
            .collect(),
        Err(_) => {
            let mut all = c.dealt(|_| true, FULL);
            all.extend(c.begun(&all));
            all
        }
    };
    let all = c.play(&boards);
    let small = |g: &Got| {
        let s = (g.came != Came::Right).then(|| c.smallest(g).to_string());
        s.unwrap_or_else(|| "-".into())
    };
    let small = run::par_map(&all, run::threads(), small);
    for (g, s) in all.iter().zip(small) {
        println!("@ {}\t{}\t{s}", g.came.word(), g.board);
    }
}
