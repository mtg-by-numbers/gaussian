//! `offers --judge`: the payment judge beside the listing (CR 601.2g, 601.2h, 602.2b, 605.3a,
//! 118.3; #6704). Nothing in a game reads it.
//!
//! At a priority decision, each cast and activation the engine lists, and each it leaves out for
//! its cost alone, is asked of the judge, and the answers are counted against the listing. On
//! `--boards` every play is also played out ([`super::search`]), listed or not; in games only one
//! where the two differ. `--orders K` looks at each board in K orders of its permanents: as dealt,
//! turned round, then mixed.
//!
//! One `PLAY` line a play that differs, is not listed though it finishes, never finishes, or that
//! automatic payment undoes; then `COUNT` lines.

use std::collections::BTreeMap;

use gx_bench::real_cmdr::link::Pool;
use gx_core::control::question::{Asked, Skip, left};
use gx_core::control::{Decision, Outcome};
use gx_core::judge::{Answer, How, Plan, Why};
use gx_core::legal::{class, class_of};

use super::boards::{Board, Corpus, board, next, show, start};
use super::hand::Hand;
use super::{Arena, Verdict, search, search_from};

/// What the judge says of one play.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Says {
    Yes,
    No,
    /// Why, and what the question left out ([`left`]).
    Unknown(Why, u8),
    Skip(Skip),
}

#[derive(Default)]
pub struct Count {
    /// By table and row: how often.
    said: BTreeMap<(&'static str, String), u64>,
    pub places: u64,
    pub skipped: u64,
    asked: u64,
    worst: u16,
    /// Prints a line for each differing play.
    lines: u64,
    /// `--tapped ID`: the card on the board that begins tapped.
    pub tapped: Option<String>,
}

/// One play asked: the answer over its ways to pay, the question of the way that gave it, the
/// matcher's calls.
struct Ask {
    says: Says,
    q: Option<(Asked, Plan)>,
    leaves: u16,
}

/// What kind of question it is, for a cheap check before it: `trade` when paying takes something
/// that could be needed twice (the play's own cost, a source's other cost, life, help from
/// permanents, cards to exile), `choice` when a source only has more than one mana ability,
/// `plain` for the rest.
fn kind(a: &Asked) -> &'static str {
    let q = a.question();
    let takes = |u: &gx_core::judge::Use| {
        u.life != 0 || u.late || u.leaves || u.takes.iter().any(|t| t.n != 0)
    };
    if !q.own.is_empty() || q.delve != 0 || q.uses.iter().any(takes) {
        "trade"
    } else if q.uses.windows(2).any(|w| w[0].obj == w[1].obj) {
        "choice"
    } else {
        "plain"
    }
}

/// Whether everything together, each ability used as often as it can be, adds up to fewer units
/// than the total has: what a sum over the sources says without a search.
fn short(a: &Asked) -> bool {
    use gx_core::judge::{Use, Yield};
    let q = a.question();
    let words = |w: &[u32]| w.iter().map(|w| w >> 16).sum::<u32>();
    let units = |y: &Yield| words(&y.words) + u32::from(y.n) + u32::from(y.generic);
    let all = |u: &Use| units(&u.add) * u32::from(u.most);
    let of = |o: &[Use]| {
        let taps = o.iter().filter(|u| u.tap).map(all).max();
        let free = o.iter().filter(|u| !u.tap).map(all).sum::<u32>();
        taps.unwrap_or(0) + free
    };
    let made = q.uses.chunk_by(|a, b| a.obj == b.obj).map(of).sum::<u32>();
    let total = q.total.iter().map(|&n| u32::from(n)).sum::<u32>();
    words(&q.pool) + made + q.delve.count_ones() < total
}

fn parts(l: u8) -> String {
    let names = [
        (left::COSTS_MANA, "costs-mana"),
        (left::TRIGGER, "trigger"),
        (left::LEG, "leg"),
        (left::AMOUNT, "amount"),
        (left::OFF, "off"),
        (left::WAY, "way"),
        (left::TARGET, "target"),
        (left::FED, "fed"),
    ];
    let v: Vec<&str> = names.iter().filter(|p| l & p.0 != 0).map(|p| p.1).collect();
    v.join("+")
}

fn say(s: Says) -> String {
    match s {
        Says::Yes => "yes".into(),
        Says::No => "no".into(),
        Says::Unknown(Why::More, l) => format!("unknown:{}", parts(l)),
        Says::Unknown(w, _) => format!("unknown:{w:?}"),
        Says::Skip(s) => format!("skip:{s:?}"),
    }
}

fn played(v: &Verdict) -> &'static str {
    match v {
        Verdict::Completed => "finishes",
        Verdict::Failed => "never",
        Verdict::Error(_) => "error",
        Verdict::Illegal(_) => "forbidden-order",
        Verdict::OverLimit => "over-limit",
    }
}

/// The shape of a question: what the play takes, and what its sources take.
fn shape(a: &Asked) -> String {
    let q = a.question();
    let how = |h: How| match h {
        How::Tap => "tap",
        How::Leave => "leave",
        How::Exile => "exile",
        How::Yard => "yard",
    };
    let mut v: Vec<String> = q
        .own
        .iter()
        .map(|t| format!("own-{}", how(t.how)))
        .collect();
    for u in q.uses {
        v.extend(
            (u.takes.iter())
                .filter(|t| t.n != 0)
                .map(|t| format!("src-{}{}", how(t.how), t.n)),
        );
        for (on, w) in [(u.late, "helps"), (u.leaves, "gone"), (u.life != 0, "life")] {
            if on {
                v.push(w.into());
            }
        }
    }
    if q.delve != 0 {
        v.push("delve".into());
    }
    v.sort();
    v.dedup();
    v.join(" ")
}

impl Count {
    fn add(&mut self, table: &'static str, row: String) {
        *self.said.entry((table, row)).or_default() += 1;
    }

    fn one(&mut self, h: &mut Hand, d: &Decision, c: u32, way: u8) -> Ask {
        let a = h.ask(d, c, way);
        let a = match a {
            Ok(a) => a,
            Err(e) => {
                return Ask {
                    says: Says::Skip(e),
                    q: None,
                    leaves: 0,
                };
            }
        };
        let mut plan = Plan::NONE;
        let got = a.ask(&mut plan);
        self.asked += 1;
        self.worst = self.worst.max(plan.leaves);
        let says = match got {
            Answer::Yes => Says::Yes,
            Answer::No => Says::No,
            Answer::Unknown(w) => Says::Unknown(w, a.left),
        };
        Ask {
            says,
            leaves: plan.leaves,
            q: Some((a, plan)),
        }
    }

    /// The answer over both ways of a cost choice: a yes, else not known, else no.
    fn ask(&mut self, h: &mut Hand, d: &Decision, c: u32) -> Ask {
        let a = self.one(h, d, c, 0);
        if a.says == Says::Yes || class_of(c) != class::CAST {
            return a;
        }
        let b = self.one(h, d, c, 1);
        match (a.says, b.says) {
            (_, Says::Skip(_)) => a,
            (Says::No, _) | (_, Says::Yes) => b,
            _ => a,
        }
    }

    /// Notes one play; `listed`, and how it ended when played out by hand and by the payer.
    fn note(&mut self, a: &Ask, listed: bool, ends: (Option<&str>, Option<&str>)) {
        let l = if listed { "listed" } else { "not-listed" };
        let hot = match &a.q {
            Some((q, _)) => kind(q),
            None => "unread",
        };
        let says = say(a.says);
        self.add("plays", format!("{l}\t{hot}\t{says}"));
        if let Some((q, _)) = &a.q {
            let s = if short(q) { "short" } else { "enough" };
            let says = says.split(':').next().unwrap_or("");
            self.add("units", format!("{l}\t{hot}\t{s}\t{says}"));
        }
        if let (Some(by), pay) = ends {
            self.add(
                "ends",
                format!("{l}\t{says}\thand={by}\tpayer={}", pay.unwrap_or("-")),
            );
        }
        let size = match a.leaves {
            0 => "0",
            1 => "1",
            2..=4 => "2-4",
            5..=16 => "5-16",
            17..=64 => "17-64",
            65..=255 => "65-255",
            _ => "256",
        };
        if a.q.is_some() {
            self.add("searches", format!("{l}\t{hot}\tmatcher-calls={size}"));
        }
    }

    pub fn print(&self) {
        for ((t, row), n) in &self.said {
            println!("COUNT\t{t}\t{row}\t{n}");
        }
        println!(
            "offers --judge: places={} skipped={} asked={} worst={} lines={}",
            self.places, self.skipped, self.asked, self.worst, self.lines
        );
    }
}

/// Four copies of a position: the one asked, the copies plays run on, and one with automatic
/// payment.
struct Games {
    live: Hand,
    work: Hand,
    here: Hand,
    auto: Hand,
}

/// How `c` ends when it is begun at `d` of `base` and played on, `budget` nodes at most; `None`
/// when it cannot be begun, whatever it costs.
fn end(
    (base, here, work): (&mut Hand, &mut Hand, &mut Hand),
    d: &Decision,
    c: u32,
    budget: u32,
) -> Option<Verdict> {
    here.restore(base);
    let n = match here.force(d, c) {
        Ok(Outcome::Decision(n)) => n,
        r => {
            if super::TRACE.load(std::sync::atomic::Ordering::Relaxed) {
                eprintln!("{c:x} cannot be begun: {r:?}");
            }
            return None;
        }
    };
    let mut left = budget;
    Some(search_from(base, here, work, &n, &mut vec![], &mut left))
}

/// Every play at the decision `d` the games stand at. `all` plays each out, not only those where
/// the judge and the listing differ. `id` names a card, `at` the place.
fn check(
    g: &mut Games,
    d: &Decision,
    (all, budget): (bool, u32),
    (at, id): (&str, &dyn Fn(u16) -> String),
    n: &mut Count,
) {
    let is_play = |c: &u32| matches!(class_of(*c), class::CAST | class::ACTIVATE);
    let plain = g.live.list(d);
    let mut hot = 0;
    let mut plays: Vec<u32> = plain.iter().copied().filter(is_play).collect();
    let listed = plays.len();
    let mut more = g.live.flooded(d);
    if all {
        more.extend(g.live.activations(d));
    }
    for c in more.into_iter().filter(is_play) {
        if !plays.contains(&c) {
            plays.push(c);
        }
    }
    for (k, c) in plays.into_iter().enumerate() {
        let listed = k < listed;
        let a = n.ask(&mut g.live, d, c);
        hot += u32::from(!listed && a.q.as_ref().is_some_and(|q| kind(&q.0) == "trade"));
        let differ = matches!((listed, a.says), (true, Says::No) | (false, Says::Yes));
        if !all && !differ {
            n.note(&a, listed, (None, None));
            continue;
        }
        // Where it matters whether it can be paid at all, ten times the nodes.
        let most = if differ { budget * 10 } else { budget };
        let by = if listed {
            let i = plain.iter().position(|&x| x == c).unwrap_or(0) as u16;
            let mut left = most;
            Some(search(&g.live, &mut g.work, d, &mut vec![i], &mut left))
        } else {
            end((&mut g.live, &mut g.here, &mut g.work), d, c, most)
        };
        // One that something else than its cost keeps out is no play.
        let Some(by) = by else { continue };
        let paid = by == Verdict::Completed;
        let pay = if paid && listed {
            // As the sweep does: the answer to the list, not a begin without it.
            let i = g.auto.list(d).iter().position(|&x| x == c);
            let mut left = most;
            i.map(|i| search(&g.auto, &mut g.work, d, &mut vec![i as u16], &mut left))
        } else if paid && differ {
            end((&mut g.auto, &mut g.here, &mut g.work), d, c, most)
        } else {
            None
        };
        // CR 601.2c: the way asked about has no target, or none for the X it takes.
        if a.says == Says::Yes
            && by == Verdict::Failed
            && !listed
            && let Some((q, _)) = &a.q
            && !g.live.with_total(d, c, &q.question().total)
        {
            n.add("plays", "not-listed\tkept out by more than its cost".into());
            continue;
        }
        let (by, pay) = (played(&by), pay.as_ref().map(played));
        n.note(&a, listed, (Some(by), pay));
        let undone = paid && listed && pay != Some("finishes") && pay != Some("over-limit");
        let unfinished = listed && matches!(by, "never" | "over-limit");
        if differ || (paid && !listed) || unfinished || undone || by == "error" {
            n.lines += 1;
            line(g, (at, id), (c, listed), &a, (by, pay));
        }
    }
    n.add(
        "decisions",
        format!("not-listed trade questions={}", hot.min(9)),
    );
}

/// Prints one play: how it is listed, what the judge says and how it ends by hand and by
/// automatic payment.
fn line(
    g: &Games,
    (at, id): (&str, &dyn Fn(u16) -> String),
    (c, listed): (u32, bool),
    a: &Ask,
    (by, pay): (&str, Option<&str>),
) {
    use gx_core::legal::operand::{Action, decode};
    let (slot, what) = match decode(c) {
        Action::Cast { slot, face, mode } => (slot, format!("cast.{face}.{mode}")),
        Action::Activate { slot, ability } => (slot, format!("ability.{ability}")),
        _ => (0, String::new()),
    };
    let card = id(g.live.card(slot));
    let shape = a.q.as_ref().map(|q| shape(&q.0)).unwrap_or_default();
    println!(
        "PLAY\t{at}\t{}\tcode={c:x}\t{what}\tcard={card}\tjudge={}\thand={by}\tpayer={}\tmatcher-calls={}\t{shape}",
        if listed { "listed" } else { "not-listed" },
        say(a.says),
        pay.unwrap_or("-"),
        a.leaves,
    );
}

/// `b` with its permanents in order number `k`: as dealt, turned round, then mixed.
fn order(b: &Board, k: u64, seed: u64) -> Board {
    let mut b = b.clone();
    if k == 1 {
        b.0[0].reverse();
    } else if k > 1 {
        let mut s = seed ^ k << 40;
        for i in (1..b.0[0].len()).rev() {
            let j = (next(&mut s) % (i as u64 + 1)) as usize;
            b.0[0].swap(i, j);
        }
    }
    b
}

/// One board in `orders` orders.
pub fn one(
    pool: &Pool,
    b: &Board,
    (seed, orders): (u64, u64),
    (bare, budget): (bool, u32),
    n: &mut Count,
) {
    for k in 0..orders {
        let b = order(b, k, seed);
        let games =
            start(pool, &b.0, b.1, (false, bare), 3).zip(start(pool, &b.0, b.1, (true, bare), 1));
        let Some((three, mut auto)) = games else {
            n.skipped += 1;
            continue;
        };
        let mut it = three.into_iter();
        let (Some((live, d)), Some((work, _)), Some((here, _)), Some((auto, _))) =
            (it.next(), it.next(), it.next(), auto.pop())
        else {
            continue;
        };
        n.places += 1;
        let mut g = Games {
            live,
            work,
            here,
            auto,
        };
        let mut ids: Vec<&str> = b.0.iter().flatten().copied().collect();
        ids.push(super::boards::BASIC);
        ids.sort_unstable();
        ids.dedup();
        if let Some(i) = ids.iter().position(|s| n.tapped.as_deref() == Some(*s)) {
            for h in [&mut g.live, &mut g.work, &mut g.here, &mut g.auto] {
                h.tap(i as u16 + 1);
            }
        }
        let id = |c: u16| {
            let i = usize::from(c).wrapping_sub(1);
            ids.get(i).map_or("?".into(), |s| s[..8].to_owned())
        };
        let at = format!("seed={seed} order={k}");
        let was = n.lines;
        check(&mut g, &d, (true, budget), (&at, &id), n);
        if n.lines != was {
            println!("BOARD\t{at}\t{}", show(&b));
        }
    }
}

/// The boards of `seeds`.
pub fn run(
    pool: &Pool,
    c: &Corpus,
    seeds: impl IntoIterator<Item = u64>,
    (orders, budget): (u64, u32),
    n: &mut Count,
) {
    for seed in seeds {
        one(pool, &board(seed, c), (seed, orders), (c.bare, budget), n);
    }
}

/// `seeds` games on each table of `groups`, `turns` turns each: every priority decision asked.
pub fn games(
    pool: &Pool,
    groups: &[Vec<(String, String)>],
    (first, seeds, only): (u64, u64, Option<usize>),
    (turns, budget): (u32, u32),
    n: &mut Count,
) -> Result<(), String> {
    use gx_core::control::DecisionKind;
    for (k, group) in groups.iter().enumerate() {
        if only.is_some_and(|t| t != k) {
            continue;
        }
        let mut t = match super::lists::table(pool, group) {
            Ok(t) => t,
            Err(e) => {
                println!(
                    "table {k}: SKIP: {}",
                    e.chars().take(200).collect::<String>()
                );
                n.skipped += 1;
                continue;
            }
        };
        let (book, names) = super::lists::book(pool, group)?;
        let book: &'static gx_bench::real::RealBook = Box::leak(Box::new(book));
        let hand = |t: &super::lists::Table| Hand::at(Box::new(book), t.live.position());
        for seed in first..first + seeds {
            let mut d = t.start(gx_policy::seed::game_seed(gx_policy::seed::NUMBERED, seed))?;
            let mut g = Games {
                live: hand(&t),
                work: hand(&t),
                here: hand(&t),
                auto: hand(&t),
            };
            while t.live.stats.turns <= turns {
                if d.kind == DecisionKind::Priority {
                    g.live.take(t.live.position());
                    g.auto.take(t.live.position());
                    g.auto.autopay();
                    n.places += 1;
                    let at = format!("table={k} seed={seed} decision={}", t.live.stats.decisions);
                    let id = |c: u16| {
                        let i = usize::from(c).wrapping_sub(1);
                        names.get(i).cloned().unwrap_or_default()
                    };
                    check(&mut g, &d, (false, budget), (&at, &id), n);
                }
                match t.live.play(&d) {
                    Ok(Outcome::Decision(x)) => d = x,
                    Ok(_) => break,
                    Err(e) => {
                        println!("table {k} seed {seed}: the game stopped: {e:?}");
                        break;
                    }
                }
            }
        }
    }
    Ok(())
}
