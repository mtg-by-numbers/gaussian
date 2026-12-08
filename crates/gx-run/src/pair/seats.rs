//! `pair --seats W,X,Y,Z`: four arms at one table, each scored as the
//! two-arm mode scores its candidate.
//!
//! For each seed and each rotation `r` in 0..4, the arm listed `i`-th sits at
//! seat `(i + r) % 4`: over a seed's four games every arm takes every seat on
//! the same deal and the same shuffles, so the seed is again the block. Each
//! arm's win share and place, their 1.96 and t intervals and, with `--seq`,
//! the sequential read are the two-arm mode's (`stats.rs`, `seq.rs`), against
//! the same nulls (0.25 and 2.5): a game's four shares sum to 1 and its four
//! places to 10.
//!
//! `--seq` stops after the first seed at which every arm has a verdict; a
//! verdict reads completed seeds only, so the stop is the same on every run.
//!
//! One name four times is the pairing check: each seed's four games must be
//! one game, and every arm must score exactly the null with no width.

use gx_policy::Policies;

use super::game::{self, N, Played};
use super::json::{self, ArmRow, Decks, SeatsReport};
use super::stats::{self, Estimate};
use super::{Args, ROTATIONS, arm, detail, par, side, span};
use crate::pair::{record, search_arm, seq};

/// The seat of the arm listed `listed`-th in rotation `rotation`.
pub(super) fn seat_of(listed: usize, rotation: usize) -> usize {
    (listed + rotation) % N
}

/// The listed arm at seat `seat` in rotation `rotation`.
pub(super) fn listed_at(seat: usize, rotation: usize) -> usize {
    (seat + N - rotation) % N
}

/// One game of the schedule, scored for every listed arm.
struct Game {
    seed: u64,
    rotation: usize,
    /// `None` when the game stalled.
    played: Option<Played>,
    /// Each listed arm's win share and place; 0 when the game stalled.
    share: [f64; N],
    place: [f64; N],
}

/// One seed's four games, in rotation order.
fn seed_games(
    policies: &Policies,
    a: &Args,
    names: &[String; N],
    t: &game::Tables,
    seed: u64,
    out: &mut Vec<Game>,
    w: &mut record::Sinks,
) -> Result<(), String> {
    for rotation in 0..a.rotations {
        let at: [&str; N] = core::array::from_fn(|s| names[listed_at(s, rotation)].as_str());
        let mut arms = arm::seated(policies, at, &t.book, &t.facts)?;
        let (played, share, place) = match record::play(t, seed, rotation, &mut arms, a.cap, w) {
            Ok(p) => {
                let (sh, pl) = (stats::shares(&p), stats::places(&p));
                let share = core::array::from_fn(|i| sh[seat_of(i, rotation)]);
                let place = core::array::from_fn(|i| pl[seat_of(i, rotation)]);
                (Some(p), share, place)
            }
            Err(why) => {
                eprintln!("pair: seed {seed} rotation {rotation}: excluded, {why}");
                (None, [0.0; N], [0.0; N])
            }
        };
        out.push(Game {
            seed,
            rotation,
            played,
            share,
            place,
        });
    }
    Ok(())
}

/// Every game of the schedule.
fn schedule(
    policies: &Policies,
    a: &Args,
    names: &[String; N],
    t: &game::Tables,
    w: &mut record::Sinks,
) -> Result<Vec<Game>, String> {
    if a.jobs > 1 && a.seq.is_none() && w.game.is_none() {
        let (batches, trainers) =
            par::run_seeds(a.seeds, a.jobs, w.train.as_ref(), |seed, local| {
                let mut batch = Vec::with_capacity(a.rotations);
                seed_games(policies, a, names, t, seed, &mut batch, local)?;
                Ok(batch)
            })?;
        if let Some(parent) = w.train.as_mut() {
            for tr in trainers.into_iter().flatten() {
                parent.merge(tr);
            }
        }
        return Ok(batches.into_iter().flatten().collect());
    }
    let seeds = (a.seeds.1 - a.seeds.0 + 1) as usize;
    let mut games = Vec::with_capacity(seeds * a.rotations);
    for seed in a.seeds.0..=a.seeds.1 {
        seed_games(policies, a, names, t, seed, &mut games, w)?;
        if let Some(delta) = a.seq {
            let decided = (0..N).all(|i| {
                let (win, place) = (
                    series(&games, a, |g| g.share[i]),
                    series(&games, a, |g| g.place[i]),
                );
                a.bounds.done(&win, &place, delta)
            });
            if decided {
                break;
            }
        }
    }
    Ok(games)
}

/// The block means of one score, one per seed played, over the rotations
/// that did not stall; `None` for a seed the stall policy drops, every
/// arm's block of it ([`stats::block_of`]).
fn series(games: &[Game], a: &Args, score: impl Fn(&Game) -> f64) -> Vec<Option<f64>> {
    (a.seeds.0..=a.seeds.1)
        .filter_map(|seed| {
            let g: Vec<Option<f64>> = games
                .iter()
                .filter(|g| g.seed == seed)
                .map(|g| g.played.is_some().then(|| score(g)))
                .collect();
            (!g.is_empty()).then(|| stats::block_of(&g, a.bounds.drop_seed))
        })
        .collect()
}

/// The listed arm `i`'s mean win share at each seat.
fn by_seat(games: &[Game], i: usize) -> [Option<f64>; N] {
    core::array::from_fn(|seat| {
        let at: Vec<f64> = games
            .iter()
            .filter(|g| g.played.is_some() && seat_of(i, g.rotation) == seat)
            .map(|g| g.share[i])
            .collect();
        (!at.is_empty()).then(|| at.iter().sum::<f64>() / at.len() as f64)
    })
}

/// The listed arm `i`'s row of the document.
fn arm_row(games: &[Game], a: &Args, i: usize, name: String) -> ArmRow {
    let (win_seeds, place_seeds) = (
        series(games, a, |g| g.share[i]),
        series(games, a, |g| g.place[i]),
    );
    let (win_blocks, place_blocks) = (stats::flat(&win_seeds), stats::flat(&place_seeds));
    ArmRow {
        listed: i,
        arm: name,
        win_share: stats::estimate(&win_blocks, 0.25),
        place: stats::estimate(&place_blocks, 2.5),
        by_seat: by_seat(games, i),
        seq: a
            .seq
            .map(|d| seq::read(&win_seeds, &place_seeds, d, &a.bounds)),
        win_blocks,
        place_blocks,
    }
}

/// `pair --seats`'s run: the schedule, each arm's statistics, the document
/// and the summary.
pub(super) fn execute(
    policies: &Policies,
    a: &Args,
    names: &[String; N],
    argv: &[String],
) -> Result<(), String> {
    let t = super::table(a)?;
    // The arm's own name labels it, as in the two-arm mode.
    let mut labels = Vec::with_capacity(N);
    for name in names {
        labels.push(
            arm::arm(policies, name, &t.book, &t.facts)?
                .name()
                .to_owned(),
        );
    }
    let listed: [String; N] = core::array::from_fn(|i| labels[i].clone());
    let mut w = a.recorder(&t, listed)?;
    let games = schedule(policies, a, names, &t, &mut w)?;
    let arms: Vec<ArmRow> = labels
        .into_iter()
        .enumerate()
        .map(|(i, name)| arm_row(&games, a, i, name))
        .collect();
    let played = || games.iter().filter_map(|g| g.played.as_ref());
    let dropped = stats::dropped(games.iter().filter(|g| g.played.is_none()).map(|g| g.seed));
    let report = SeatsReport {
        commit: &a.commit,
        command: argv,
        rule: a.rule.as_ref(),
        seats: N,
        decks: match &t.source {
            game::Source::Fixed => Decks::Fixed(&t.standins),
            game::Source::Lists(stems) => Decks::Lists(stems, &t.standins),
        },
        seeds: a.seeds,
        cap: a.cap,
        games: games.len() as u64,
        capped: played().filter(|p| p.capped).count() as u64,
        stalled: games.iter().filter(|g| g.played.is_none()).count() as u64,
        dropped: a.bounds.drop_seed.then_some(&dropped),
        decisions: played().map(|p| p.decisions).sum(),
        arms: &arms,
    };
    let path = a.out_path()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    std::fs::write(&path, json::render_seats(&report))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    summary(&report, a, &path, games.last().map(|g| g.seed));
    if let Some(cost) = search_arm::report() {
        println!("{cost}");
    }
    if a.qgap {
        println!("{}", search_arm::qgap::report());
    }
    for line in w.finish()? {
        println!("{line}");
    }
    if a.rotations == ROTATIONS && names.iter().all(|n| *n == names[0]) {
        self_check(&games, a, &names[0], &arms)?;
    }
    Ok(())
}

/// The run's line (with the stop note when `--seq` stopped it after seed
/// `last`), then two lines per arm: its scores, and the two-arm
/// mode's second line (block spread, t interval, detectable, `--seq`).
fn summary(r: &SeatsReport<'_>, a: &Args, path: &std::path::Path, last: Option<u64>) {
    let names: Vec<&str> = r.arms.iter().map(|x| x.arm.as_str()).collect();
    println!(
        "pair: seats {}, seeds {}..{}{}, {} games ({} capped, {} stalled, {} decisions) -> {}",
        names.join(","),
        a.seeds.0,
        a.seeds.1,
        super::stop_note(a, last),
        r.games,
        r.capped,
        r.stalled,
        r.decisions,
        path.display()
    );
    for x in r.arms {
        let who = format!("pair: [{}] {}", x.listed, x.arm);
        println!(
            "{who}: win share {} (null {}) {}; place {} (null {}) {}",
            span(x.win_share),
            x.win_share.null,
            side(x.win_share),
            span(x.place),
            x.place.null,
            side(x.place)
        );
        let more = detail(x.win_share, x.seq);
        println!("{who}: {}", more.strip_prefix("pair: ").unwrap_or(&more));
    }
}

/// One name at every seat: each seed's four games are one game, and every
/// arm scores exactly the null with no width.
fn self_check(games: &[Game], a: &Args, name: &str, arms: &[ArmRow]) -> Result<(), String> {
    for seed in a.seeds.0..=a.seeds.1 {
        let four: Vec<&Game> = games.iter().filter(|g| g.seed == seed).collect();
        if four.is_empty() && a.seq.is_some() {
            // `--seq` stopped the run before this seed.
            break;
        }
        let first = four.first().and_then(|g| g.played.as_ref());
        if four.len() != ROTATIONS
            || first.is_none()
            || four.iter().any(|g| g.played.as_ref() != first)
        {
            return Err(format!(
                "self-check {name} at every seat: seed {seed}'s {} games are not one game",
                four.len()
            ));
        }
    }
    let exact =
        |e: Estimate| e.mean == Some(e.null) && e.lo == Some(e.null) && e.hi == Some(e.null);
    for x in arms {
        if !exact(x.win_share) || !exact(x.place) {
            return Err(format!(
                "self-check {name} at every seat: arm {} scores win share {}, place {}, not \
                 exactly the null",
                x.listed,
                span(x.win_share),
                span(x.place)
            ));
        }
    }
    println!(
        "pair: self-check {name} at every seat: OK, {} seeds, every arm win share 0.25 and place \
         2.5 exactly",
        a.seeds.1 - a.seeds.0 + 1
    );
    Ok(())
}
