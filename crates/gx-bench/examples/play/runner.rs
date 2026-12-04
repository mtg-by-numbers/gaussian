//! The worker pool. Work items go out by an atomic counter; each worker owns
//! its game state and program (the program is moved into a world, so it is
//! linked once per worker and order, not shared); rows come back over a channel
//! to the calling thread, which writes them in item order through a reorder
//! buffer, so the output never depends on the worker count.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

use gx_bench::real::RealBook;
use gx_bench::real_cmdr::link::List;

use super::decks::Prepared;
use super::game::{Played, Table, link_table};
use super::rows::Row;

/// One game to play: its place in the run's canonical order, the seat order
/// (an index into the run's orders) and the seed.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub idx: usize,
    pub order: usize,
    pub seed: u64,
}

/// What every worker shares, read-only.
pub struct Shared<'a> {
    pub prep: &'a Prepared,
    pub orders: &'a [[u8; 4]],
    pub order_names: &'a [String],
    pub cap: u64,
    pub commit: &'a str,
    pub seats: &'a str,
}

/// A worker's linked table for one order; the program is out while a game runs.
struct Linked {
    order: usize,
    table: Table,
    book: Option<RealBook>,
}

fn link_order(sh: &Shared, order: usize) -> Result<Linked, String> {
    let four: Vec<List> = sh.orders[order]
        .iter()
        .map(|&k| sh.prep.lists[usize::from(k)].clone())
        .collect();
    let (table, book) = link_table(&sh.prep.pool, &four)?;
    Ok(Linked {
        order,
        table,
        book: Some(book),
    })
}

fn panic_text(p: &(dyn std::any::Any + Send)) -> String {
    p.downcast_ref::<String>()
        .cloned()
        .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap_or_else(|| "panic".to_owned())
}

fn one_game(sh: &Shared, cache: &mut Option<Linked>, it: &Item) -> Played {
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
    match catch_unwind(AssertUnwindSafe(|| l.table.play(book, it.seed, sh.cap))) {
        Ok((played, back)) => {
            l.book = back;
            played
        }
        Err(p) => Played::panic(panic_text(&*p)),
    }
}

fn row_of(sh: &Shared, it: &Item, p: Played) -> Row {
    Row {
        commit: sh.commit.to_owned(),
        order: sh.order_names[it.order].clone(),
        seed: it.seed,
        seats: sh.seats.to_owned(),
        outcome: p.outcome.to_owned(),
        winners: (0..4u8).filter(|k| p.winners & (1 << k) != 0).collect(),
        turns: p.turns,
        decisions: p.decisions,
        hash: p.hash,
        casts: p.casts,
        commander_casts: p.commander_casts,
        stalls: p.stalls,
        message: p.message,
    }
}

fn work(sh: &Shared, items: &[Item], next: &AtomicUsize, tx: &mpsc::Sender<(usize, Row)>) {
    let mut cache: Option<Linked> = None;
    loop {
        let pos = next.fetch_add(1, Ordering::Relaxed);
        let Some(it) = items.get(pos) else { break };
        let row = row_of(sh, it, one_game(sh, &mut cache, it));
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
    let mut done = Vec::with_capacity(items.len());
    let mut held: BTreeMap<usize, Row> = BTreeMap::new();
    std::thread::scope(|s| {
        let (tx, rx) = mpsc::channel();
        for _ in 0..workers.clamp(1, items.len().max(1)) {
            let tx = tx.clone();
            let next = &next;
            s.spawn(move || work(sh, items, next, &tx));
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
