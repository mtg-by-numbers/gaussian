//! Parallel seed execution for `pair --jobs N`.
//!
//! Seeds are dynamically scheduled across worker threads sharing read-only
//! `&Policies` and `&Tables`, while results and `--train-record` buffers are
//! merged back in exact seed order so output JSON and `.gxtrain` files are
//! bit-for-bit identical to `--jobs 1`.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use gx_policy::Policies;

use super::game::{self, Played};
use super::pool::TableSource;
use super::{Args, arm, record, stats};

/// One game of the two-arm schedule, and what it scored.
pub(super) struct Row {
    pub seed: u64,
    pub rotation: usize,
    /// `None` when the game stalled; the reason then.
    pub played: Option<Played>,
    pub stalled: Option<String>,
    /// The candidate's win share and place, 0 when it stalled.
    pub share: f64,
    pub place: f64,
}

/// The decisions the played games took, stalled games left out.
pub(super) fn decisions(rows: &[Row]) -> u64 {
    let played = rows.iter().filter_map(|r| r.played.as_ref());
    played.map(|p| p.decisions).sum()
}

/// One seed's rotations for two-arm mode.
pub(super) fn seed_rows(
    policies: &Policies,
    a: &Args,
    t: &game::Tables,
    seed: u64,
    w: &mut record::Sinks,
) -> Result<Vec<Row>, String> {
    let (cand, fld) = match &a.self_check {
        Some(name) => (name.as_str(), name.as_str()),
        None => (a.candidate.as_str(), a.field.as_str()),
    };
    let names: Vec<&str> = (0..t.seats)
        .map(|s| if s == 0 { cand } else { fld })
        .collect();
    let mut arms = arm::seated_for(policies, &names, &t.book, &t.facts)?;
    let mut rows = Vec::with_capacity(a.rotations);
    for rotation in 0..a.rotations {
        if rotation > 0 {
            arms.swap(rotation - 1, rotation);
        }
        match record::play(t, seed, rotation, &mut arms, a.cap, w) {
            Ok(played) => {
                let share = stats::shares(&played)[rotation];
                let place = stats::places(&played)[rotation];
                rows.push(Row {
                    seed,
                    rotation,
                    played: Some(played),
                    stalled: None,
                    share,
                    place,
                });
            }
            Err(why) => {
                eprintln!("pair: seed {seed} rotation {rotation}: excluded, {why}");
                rows.push(Row {
                    seed,
                    rotation,
                    played: None,
                    stalled: Some(why),
                    share: 0.0,
                    place: 0.0,
                });
            }
        }
    }
    Ok(rows)
}

type SeedOut<T> = Result<(T, record::Sinks), String>;

/// Runs `f(seed, &tables, &mut local_sinks)` for every `seed` in
/// `seeds.0..=seeds.1` across up to `jobs` worker threads, returning each
/// seed's output and buffered [`record::Sinks`] in ascending seed order.
pub(super) fn run_seeds<T: Send>(
    seeds: (u64, u64),
    jobs: usize,
    tables: &dyn TableSource,
    sinks: &record::Sinks,
    f: impl Fn(u64, &game::Tables, &mut record::Sinks) -> Result<T, String> + Sync,
) -> Result<(Vec<T>, Vec<record::Sinks>), String> {
    let count = (seeds.1 - seeds.0 + 1) as usize;
    let workers = jobs.clamp(1, count.max(1));
    let next = AtomicUsize::new(0);
    let slots: Vec<Mutex<Option<SeedOut<T>>>> = (0..count).map(|_| Mutex::new(None)).collect();

    let live = super::live::Run::current();
    let admit = super::slots::Admit::here();
    std::thread::scope(|sc| {
        for _ in 0..workers {
            let (live, admit) = (live.clone(), admit.clone());
            let next = &next;
            let slots = &slots;
            let f = &f;
            sc.spawn(move || {
                let _slot = live.as_ref().map(|r| r.install());
                loop {
                    // A slot of the process first, then the seed: the seeds
                    // of the batch's earlier jobs start before a later job's.
                    let _slot = super::slots::take();
                    let idx = next.fetch_add(1, Ordering::Relaxed);
                    if idx + 1 >= count
                        && let Some(a) = &admit
                    {
                        a.give();
                    }
                    if idx >= count {
                        break;
                    }
                    let seed = seeds.0 + idx as u64;
                    let mut local = sinks.buffered_like();
                    let res = tables
                        .for_seed(seed)
                        .and_then(|t| f(seed, &t, &mut local))
                        .map(|v| (v, local));
                    *slots[idx].lock().unwrap_or_else(|e| e.into_inner()) = Some(res);
                }
            });
        }
    });

    let mut outs = Vec::with_capacity(count);
    let mut locals = Vec::with_capacity(count);
    for slot in slots {
        let Some(res) = slot.into_inner().unwrap_or_else(|e| e.into_inner()) else {
            return Err("pair --jobs: missing seed result".to_owned());
        };
        let (v, local) = res?;
        outs.push(v);
        locals.push(local);
    }
    Ok((outs, locals))
}
