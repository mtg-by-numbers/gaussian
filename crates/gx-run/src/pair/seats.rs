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
//! When all four listed arms are identical (a self-play pod), rotating the arms
//! would replay the same game four times and `--rotations 1` would pin each
//! deck to one seat; instead, decks rotate across seats by
//! [`deck_shift`]`(seed, rotation)` so every deck plays every seat across both
//! rotations and seeds. Pass `--seats-self-check` to skip deck rotation and run
//! the pairing check: each seed's four games must be one game, and every arm
//! must score exactly the null with no width.

use gx_policy::Policies;

use super::game::{self, N, Played};
use super::json::{self, ArmRow, SeatsReport};
use super::pool::TableSource;
use super::stats::{self, Estimate};
use super::{Args, arm, detail, par, side, span};
use crate::pair::{record, search_arm, seq};

/// The seat of the arm listed `listed`-th in rotation `rotation`.
pub(super) fn seat_of(listed: usize, rotation: usize, seats: usize) -> usize {
    (listed + rotation) % seats
}

/// The listed arm at seat `seat` in rotation `rotation`.
#[cfg(test)]
pub(super) fn listed_at(seat: usize, rotation: usize, seats: usize) -> usize {
    (seat + seats - rotation) % seats
}

/// The cyclic deck shift for `seed` and `rotation` in an identical-arm pod:
/// deck `d` sits at seat `(d + shift) % seats`, so seat `s` receives deck
/// `(s + seats - shift) % seats`.
///
/// Varying by `seed % seats` rotates decks across seats per seed even under
/// `--rotations 1`; adding `rotation` plays all `seats` distinct seatings.
pub(super) fn deck_shift(seed: u64, rotation: usize, seats: usize) -> usize {
    ((seed % seats as u64) as usize + rotation) % seats
}

/// One game of the schedule, scored for every listed arm.
struct Game {
    seed: u64,
    rotation: usize,
    /// `None` when the game stalled.
    played: Option<Played>,
    /// The reason, when it did.
    stalled: Option<String>,
    /// Each listed arm's win share and place; 0 when the game stalled.
    share: [f64; N],
    place: [f64; N],
}

/// One seed's games, in rotation order.
fn seed_games(
    policies: &Policies,
    a: &Args,
    names: &[String],
    t: &game::Tables,
    seed: u64,
    rotate_decks: bool,
    w: &mut record::Sinks,
) -> Result<Vec<Game>, String> {
    let n = t.seats;
    let at: Vec<&str> = names.iter().take(n).map(String::as_str).collect();
    let mut arms = arm::seated_for(policies, &at, &t.book, &t.facts)?;
    let mut out = Vec::with_capacity(a.rotations);
    for rotation in 0..a.rotations {
        if rotation > 0 {
            // `listed_at(s, rotation, n) = (s + n - rotation) % n`: one right
            // rotation per step seats each arm identically without rebuilding.
            arms.rotate_right(1);
        }
        let shift = if rotate_decks {
            deck_shift(seed, rotation, n)
        } else {
            0
        };
        let (played, stalled, share, place) =
            match record::play_rotated(t, seed, rotation, shift, &mut arms, a.cap, w) {
                Ok(p) => {
                    let (sh, pl) = (stats::shares(&p), stats::places(&p));
                    let map = |v: [f64; N]| {
                        core::array::from_fn(|i| {
                            if i < n {
                                v[seat_of(i, rotation, n)]
                            } else {
                                0.0
                            }
                        })
                    };
                    (Some(p), None, map(sh), map(pl))
                }
                Err(why) => {
                    eprintln!("pair: seed {seed} rotation {rotation}: excluded, {why}");
                    (None, Some(why), [0.0; N], [0.0; N])
                }
            };
        out.push(Game {
            seed,
            rotation,
            played,
            stalled,
            share,
            place,
        });
    }
    Ok(out)
}

/// Every game of the schedule.
fn schedule(
    policies: &Policies,
    a: &Args,
    names: &[String],
    tables: &dyn TableSource,
    rotate_decks: bool,
    w: &mut record::Sinks,
) -> Result<Vec<Game>, String> {
    if a.jobs > 1 && a.seq.is_none() {
        let (batches, locals) = par::run_seeds(a.seeds, a.jobs, tables, w, |seed, t, local| {
            seed_games(policies, a, names, t, seed, rotate_decks, local)
        })?;
        for local in locals {
            w.merge(local);
        }
        return Ok(batches.into_iter().flatten().collect());
    }
    let seeds = (a.seeds.1 - a.seeds.0 + 1) as usize;
    let mut games = Vec::with_capacity(seeds * a.rotations);
    for seed in a.seeds.0..=a.seeds.1 {
        let _slot = super::slots::seed(seed == a.seeds.1);
        let t = tables.for_seed(seed)?;
        games.extend(seed_games(policies, a, names, &t, seed, rotate_decks, w)?);
        if let Some(delta) = a.seq {
            let decided = (0..t.seats).all(|i| {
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
fn by_seat(games: &[Game], i: usize, seats: usize) -> Vec<Option<f64>> {
    (0..seats)
        .map(|seat| {
            let at: Vec<f64> = games
                .iter()
                .filter(|g| g.played.is_some() && seat_of(i, g.rotation, seats) == seat)
                .map(|g| g.share[i])
                .collect();
            (!at.is_empty()).then(|| at.iter().sum::<f64>() / at.len() as f64)
        })
        .collect()
}

/// The listed arm `i`'s row of the document.
fn arm_row(games: &[Game], a: &Args, i: usize, name: String, seats: usize) -> ArmRow {
    let (win_seeds, place_seeds) = (
        series(games, a, |g| g.share[i]),
        series(games, a, |g| g.place[i]),
    );
    let (win_blocks, place_blocks) = (stats::flat(&win_seeds), stats::flat(&place_seeds));
    let (win_null, place_null) = stats::nulls(seats);
    ArmRow {
        listed: i,
        arm: name,
        win_share: stats::estimate(&win_blocks, win_null),
        place: stats::estimate(&place_blocks, place_null),
        by_seat: by_seat(games, i, seats),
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
    names: &[String],
    argv: &[String],
) -> Result<u64, String> {
    let provider = super::tables(a)?;
    let src = provider.source();
    let first = src.for_seed(a.seeds.0)?;
    // The arm's own name labels it, as in the two-arm mode.
    let mut labels = Vec::with_capacity(first.seats);
    for name in names {
        arm::check_seats(name, first.seats)?;
        labels.push(
            arm::arm(policies, name, &first.book, &first.facts)?
                .name()
                .to_owned(),
        );
    }
    let identical = labels.iter().all(|l| *l == labels[0]);
    if a.seats_self_check && !identical {
        return Err("--seats-self-check requires four identical arms".to_owned());
    }
    let rotate_decks = identical && !a.seats_self_check;
    let mut w = a.recorder(&first, labels.clone())?;
    let games = schedule(policies, a, names, src, rotate_decks, &mut w)?;
    let arms: Vec<ArmRow> = labels
        .into_iter()
        .enumerate()
        .map(|(i, name)| arm_row(&games, a, i, name, first.seats))
        .collect();
    let played = || games.iter().filter_map(|g| g.played.as_ref());
    let dropped = stats::dropped(games.iter().filter(|g| g.played.is_none()).map(|g| g.seed));
    let report = SeatsReport {
        commit: &a.commit,
        command: argv,
        rule: a.rule.as_ref(),
        seats: first.seats,
        decks: provider.decks(),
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
    if let Some(cost) = search_arm::report().filter(|_| !super::share::batch()) {
        println!("{cost}");
    }
    super::print_reports(a);
    for line in w.finish()? {
        println!("{line}");
    }
    if a.seats_self_check {
        self_check(&games, a, &names[0], &arms)?;
    }
    let stalls = games
        .iter()
        .filter_map(|g| Some((g.seed, g.rotation, g.stalled.as_deref()?)));
    Ok(super::engine_errors(src, &first.source, stalls))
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
        if four.len() != a.game_seats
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
    let (win_null, place_null) = stats::nulls(a.game_seats);
    println!(
        "pair: self-check {name} at every seat: OK, {} seeds, every arm win share {win_null} and place \
         {place_null} exactly",
        a.seeds.1 - a.seeds.0 + 1
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use gx_policy::Policies;

    use super::{N, deck_shift, game, record};

    #[test]
    fn deck_shift_covers_every_seat_across_seeds_and_rotations() {
        // For any fixed seed, four rotations visit every deck shift once.
        for seed in [0u64, 1, 2, 3, 42, u64::MAX] {
            let shifts: BTreeSet<usize> = (0..N).map(|r| deck_shift(seed, r, N)).collect();
            assert_eq!(shifts.len(), N, "seed {seed}: {shifts:?}");
        }
        // Under `--rotations 1` (rotation 0), four consecutive seeds visit every shift once.
        let shifts: BTreeSet<usize> = (1..=4).map(|s| deck_shift(s, 0, N)).collect();
        assert_eq!(shifts.len(), N, "seeds 1..=4 rot 0: {shifts:?}");
    }

    #[test]
    fn seats_self_check_flag_validation() {
        let parse = |args: &[&str]| {
            let argv: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
            crate::pair::parse(&argv)
        };
        let base = ["--seeds", "1..2", "--commit", "x"];
        let ok = parse(&[&base[..], &["--seats", "a,a,a,a", "--seats-self-check"]].concat())
            .expect("identical seats with --seats-self-check parses");
        assert!(ok.seats_self_check);
        for bad in [
            &["--candidate", "a", "--field", "a", "--seats-self-check"][..],
            &["--seats", "a,b,c,d", "--seats-self-check"],
            &[
                "--seats",
                "a,a,a,a",
                "--seats-self-check",
                "--rotations",
                "1",
            ],
        ] {
            assert!(
                parse(&[&base[..], bad].concat()).is_err(),
                "{bad:?} should fail"
            );
        }
    }

    /// Issue 4179: `pair --seats X,X,X,X --rotations 4` must rotate decks across
    /// seats so the four rotations of a seed are four distinct games rather than
    /// four replays of one game, and all four replay cleanly from the record.
    #[test]
    fn identical_seats_four_rotations_differ() {
        let dir = "target/pair-tests/seats-rotate-four";
        let out = format!("{dir}/out.json");
        let rec = format!("{dir}/out.gxgame");
        let _ = std::fs::remove_dir_all(dir);
        let argv: Vec<String> = [
            "--seats",
            "hbot,hbot,hbot,hbot",
            "--seeds",
            "1..1",
            "--rotations",
            "4",
            "--cap",
            "400",
            "--record",
            dir,
            "--commit",
            "test",
            "--out",
            &out,
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        crate::pair::run(&argv, &Policies::builtin()).expect("identical-arm pod runs");
        let bytes = std::fs::read(&rec).expect("gxgame written");
        let r = gx_log::game::read(&bytes).expect("gxgame parses");
        assert_eq!(r.games.len(), 4);
        let starts: BTreeSet<u64> = r.games.iter().map(|g| g.marks[0].hash).collect();
        assert_eq!(
            starts.len(),
            4,
            "four rotations of seed 1 must start with four distinct deck seatings, got {} unique",
            starts.len()
        );
        let ends: BTreeSet<u64> = r.games.iter().map(|g| g.hash).collect();
        assert_eq!(
            ends.len(),
            4,
            "four rotations of seed 1 must produce four distinct games, got {} unique end hashes",
            ends.len()
        );
        let t = game::fixed().expect("fixed decks");
        for g in &r.games {
            record::replay(&t, &r.header, g).expect("rotated game replays");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Issue 4179: `pair --seats X,X,X,X --rotations 1` rotates decks per seed so
    /// no deck owns a seat across seeds, and every recorded game replays cleanly.
    #[test]
    fn identical_seats_rotations_1_rotates_decks_per_seed() {
        let t = game::fixed().expect("fixed decks");
        // Verify seat 0's commander rotates through all four commanders across seeds 1..=4.
        let mut seat0_cmds = BTreeSet::new();
        for seed in 1..=4u64 {
            let live = game::Live::begin_rotated(&t, seed, deck_shift(seed, 0, N)).expect("begins");
            let cmd = live
                .g
                .slots
                .iter()
                .find(|sl| sl.owner() == 0 && sl.zone == gx_state::zone::command(N) && sl.card != 0)
                .map(|sl| sl.card)
                .expect("seat 0 commander in command zone");
            seat0_cmds.insert(cmd);
        }
        assert_eq!(
            seat0_cmds.len(),
            N,
            "seat 0 must see all four commanders across seeds 1..=4, got {seat0_cmds:?}"
        );

        // End-to-end `--rotations 1` across seeds 1..4 produces 4 replayable games.
        let dir = "target/pair-tests/seats-rotate-one";
        let out = format!("{dir}/out.json");
        let rec = format!("{dir}/out.gxgame");
        let _ = std::fs::remove_dir_all(dir);
        let argv: Vec<String> = [
            "--seats",
            "hbot,hbot,hbot,hbot",
            "--seeds",
            "1..4",
            "--rotations",
            "1",
            "--cap",
            "200",
            "--record",
            dir,
            "--commit",
            "test",
            "--out",
            &out,
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        crate::pair::run(&argv, &Policies::builtin()).expect("rotations=1 pod runs");
        let bytes = std::fs::read(&rec).expect("gxgame written");
        let r = gx_log::game::read(&bytes).expect("gxgame parses");
        assert_eq!(r.games.len(), 4);
        for g in &r.games {
            record::replay(&t, &r.header, g).expect("rotated rot-1 game replays");
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
