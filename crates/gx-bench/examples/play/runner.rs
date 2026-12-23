//! The worker pool. Work items go out by an atomic counter; each worker owns
//! its game state and program (the program is moved into a world, so it is
//! linked once per worker and order, not shared); rows come back over a channel
//! to the calling thread, which writes them in item order through a reorder
//! buffer, so the output never depends on the worker count.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;

use gx_bench::real::RealBook;
use gx_bench::real_cmdr::link::List;
use gx_policy::Policies;

use super::decks::Prepared;
use super::game::{Extras, Played, Setup, Table, link_table};
use super::ledger;
use super::live;
use super::policy_seat::PolicySeat;
use super::rows::Row;
use super::search::{Strategy, Walk};
use super::trace::Trace;
use super::watched;

/// One game to play: its place in the run's canonical order, the seat order
/// (an index into the run's orders) and the seed.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub idx: usize,
    pub order: usize,
    pub seed: u64,
}

/// A `seat_swap` run: which orders are the second game of a pair (the same
/// deal, the policies of seat positions 0 and 1 exchanged), and their row label.
pub struct Swap<'a> {
    /// Per order: whether its games are the swapped ones.
    pub legs: &'a [bool],
    /// The row `seats` label of a swapped game.
    pub seats: &'a str,
}

impl Swap<'_> {
    fn is(&self, order: usize) -> bool {
        self.legs.get(order).copied().unwrap_or(false)
    }
}

/// What every worker shares, read-only.
pub struct Shared<'a> {
    pub prep: &'a Prepared,
    pub orders: &'a [[u8; 4]],
    pub order_names: &'a [String],
    pub cap: u64,
    /// The run file's `[game]` (and, for search seats, `[seat.search]`).
    pub setup: Setup,
    /// The registry a policy seat's bot is made from.
    pub policies: &'a Policies,
    pub commit: &'a str,
    pub seats: &'a str,
    /// `seat_swap`: the orders that play the policies swapped.
    pub swap: Option<Swap<'a>>,
    /// Set to stop taking games: each worker finishes the one it plays.
    pub stop: Option<&'a AtomicBool>,
    /// Tests only: panic at this decision of every game.
    pub fault: Option<u64>,
    /// The soak's card ledger: every clean untraced game folds into it.
    pub ledger: Option<&'a ledger::Shared>,
}

/// A worker's linked table for one order; the program is out while a game runs.
pub struct Linked {
    order: usize,
    table: Table,
    book: Option<RealBook>,
}

/// An empty worker cache.
pub type Cache = Option<Linked>;

fn link_order(sh: &Shared, order: usize) -> Result<Linked, String> {
    let four: Vec<List> = sh.orders[order]
        .iter()
        .map(|&k| sh.prep.lists[usize::from(k)].clone())
        .collect();
    let (table, book) = link_table(
        &sh.prep.pool,
        &four,
        sh.setup.policy,
        // Card facts: a policy seat reads them, and so does a tree seat that walks with hbot.
        sh.setup.bots.iter().any(Option::is_some)
            || sh
                .setup
                .search
                .iter()
                .flatten()
                .any(|s| s.strategy == Strategy::Tree && s.walk == Walk::Hbot),
    )?;
    Ok(Linked {
        order,
        table,
        book: Some(book),
    })
}

/// The setup `order`'s games play: the run's, or with the two policies swapped.
fn setup_of(sh: &Shared, order: usize) -> Setup {
    match &sh.swap {
        Some(s) if s.is(order) => sh.setup.swapped(),
        _ => sh.setup,
    }
}

fn panic_text(p: &(dyn std::any::Any + Send)) -> String {
    p.downcast_ref::<String>()
        .cloned()
        .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap_or_else(|| "panic".to_owned())
}

/// Plays one item on this thread's cached table. With `trace`, the game is
/// recorded and a panic is caught inside the game, its site in the trace.
pub fn one_game(sh: &Shared, cache: &mut Cache, it: &Item, trace: Option<&mut Trace>) -> Played {
    let mut x = Extras {
        panic_at: sh.fault,
        ledger: sh
            .ledger
            .filter(|_| trace.is_none())
            .map(|_| Default::default()),
        trace,
        metrics: None,
        peaks: None,
        bots: Default::default(),
    };
    one_game_x(sh, cache, it, &mut x)
}

/// [`one_game`] with `x`: a trace to fill, metrics to add to.
pub fn one_game_x(sh: &Shared, cache: &mut Cache, it: &Item, x: &mut Extras) -> Played {
    if cache
        .as_ref()
        .is_none_or(|c| c.order != it.order || c.book.is_none())
    {
        match link_order(sh, it.order) {
            Ok(l) => *cache = Some(l),
            Err(e) => {
                *cache = None;
                return Played::error(e);
            }
        }
    }
    let Some(l) = cache.as_mut() else {
        return Played::error("no table".into());
    };
    let Some(book) = l.book.take() else {
        return Played::error("no program".into());
    };
    let setup = setup_of(sh, it.order);
    for (k, name) in setup.bots.iter().enumerate() {
        x.bots[k] = name.and_then(|n| PolicySeat::new(sh.policies, n));
    }
    live::begin(it.order, it.seed, sh.cap);
    let played = match catch_unwind(AssertUnwindSafe(|| {
        l.table.play_ex(book, it.seed, sh.cap, &setup, x)
    })) {
        Ok((played, back)) => {
            l.book = back;
            if let (Some(t), Some(g)) = (sh.ledger, x.ledger.take())
                && played.outcome == "ended"
            {
                l.table.ledger_add(t, &g, setup.seats);
            }
            played
        }
        Err(p) => Played::panic(panic_text(&*p)),
    };
    live::game_over(
        played.stalls > 0,
        matches!(played.outcome, "deccap" | "turncap"),
    );
    played
}

fn row_of(sh: &Shared, it: &Item, p: Played) -> Row {
    Row {
        commit: sh.commit.to_owned(),
        order: sh.order_names[it.order].clone(),
        seed: it.seed,
        seats: match &sh.swap {
            Some(s) if s.is(it.order) => s.seats,
            _ => sh.seats,
        }
        .to_owned(),
        outcome: p.outcome.to_owned(),
        winners: (0..4u8).filter(|k| p.winners & (1 << k) != 0).collect(),
        turns: p.turns,
        decisions: p.decisions,
        hash: p.hash,
        casts: p.casts,
        commander_casts: p.commander_casts,
        stalls: p.stalls,
        allocs: p.allocs,
        message: p.message,
    }
}

fn work(sh: &Shared, items: &[Item], next: &AtomicUsize, tx: &mpsc::Sender<(usize, Row)>) {
    let mut cache: Option<Linked> = None;
    loop {
        let pos = next.fetch_add(1, Ordering::Relaxed);
        if sh.stop.is_some_and(|s| s.load(Ordering::Relaxed)) {
            break;
        }
        let Some(it) = items.get(pos) else { break };
        let played = one_game(sh, &mut cache, it, None);
        watched::add(&played.watched);
        let row = row_of(sh, it, played);
        if tx.send((pos, row)).is_err() {
            break;
        }
    }
}

/// Plays `items` on `workers` threads. `sink` sees every row in item order as
/// soon as all rows before it are in; the rows come back in item order.
pub fn play_items(
    sh: &Shared,
    items: &[Item],
    workers: usize,
    sink: &mut dyn FnMut(&Row),
) -> Vec<Row> {
    let next = AtomicUsize::new(0);
    let run = live::Run::current();
    let mut done = Vec::with_capacity(items.len());
    let mut held: BTreeMap<usize, Row> = BTreeMap::new();
    std::thread::scope(|s| {
        let (tx, rx) = mpsc::channel();
        for _ in 0..workers.clamp(1, items.len().max(1)) {
            let tx = tx.clone();
            let next = &next;
            let run = run.clone();
            s.spawn(move || {
                if let Some(r) = &run {
                    r.attach();
                }
                work(sh, items, next, &tx);
            });
        }
        drop(tx);
        for (pos, row) in rx {
            held.insert(pos, row);
            while let Some(r) = held.remove(&done.len()) {
                sink(&r);
                done.push(r);
            }
        }
    });
    done
}
