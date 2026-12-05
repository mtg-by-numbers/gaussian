//! Seat balance of the Commander policy (CR 103.1, 508.1, 802.1): the same
//! policy in every seat, the decks rotated through the seats, must not favour a
//! seat position. Measures, per seat, who starts, who is attacked and who is
//! targeted, from each game's decision trace.

gx_alloc::install!();

#[path = "../examples/play/mod.rs"]
mod play;

use std::path::Path;
use std::sync::OnceLock;

use gx_core::control::{DecisionKind, Topic};
use gx_core::legal::operand::{Action, Ref, decode};
use gx_core::legal::{arg_of, class, class_of};
use play::runfile::order_name;
use play::runner::{Item, Shared, one_game};
use play::trace::Trace;
use play::{PrepError, RunFile, prepare};

const IDS: [(&str, &str); 4] = [
    ("001", include_str!("m1/001.ids.tsv")),
    ("002", include_str!("m1/002.ids.tsv")),
    ("004", include_str!("m1/004.ids.tsv")),
    ("005", include_str!("m1/005.ids.tsv")),
];

const RUN: &str = "[run]\nname = \"balance\"\ndecks = [\"001\", \"002\", \"004\", \"005\"]\nlists = \"ids\"\nstandins = true\norders = \"cyclic\"\nseeds = [1, SEEDS]\ncap = 20000\nout = \"unused.jsonl\"\n\n[[seat]]\npolicy = \"commander\"\n";

fn ids(stem: &str) -> Result<String, String> {
    IDS.iter()
        .find(|(s, _)| *s == stem)
        .map(|(_, t)| (*t).to_owned())
        .ok_or_else(|| format!("no list {stem}"))
}

/// Per seat position, over a batch of games.
#[derive(Debug, Default)]
struct Tally {
    games: u32,
    wins: [u32; 4],
    starts: [u32; 4],
    /// `attacks[a][t]`: attackers seat `a` declared at seat `t`.
    attacks: [[u32; 4]; 4],
    /// `players[c][t]`: player targets seat `c` chose naming seat `t`.
    players: [[u32; 4]; 4],
    /// Player targets seat `c` chose naming itself while an opponent was
    /// listed.
    own_beside_opponent: [u32; 4],
    /// Player targets whose trace line recorded the seats listed.
    listed: u32,
}

fn tally(seeds: u64) -> Option<Tally> {
    let rf = RunFile::parse(
        Path::new("runs/balance.toml"),
        &RUN.replace("SEEDS", &seeds.to_string()),
        play::policies(),
    )
    .expect("a valid run file");
    let prep = match prepare(&rf.run, &ids) {
        Ok(p) => p,
        Err(PrepError::Absent) => {
            println!("seat_balance: SKIP: card data absent");
            return None;
        }
        Err(PrepError::Bad(m)) => panic!("{m}"),
    };
    let orders = rf.run.orders.list();
    let names: Vec<String> = orders.iter().map(order_name).collect();
    let sh = Shared {
        prep: &prep,
        orders: &orders,
        order_names: &names,
        cap: rf.run.cap,
        setup: Default::default(),
        policies: play::policies(),
        commit: "",
        seats: "",
        swap: None,
        stop: None,
        fault: None,
    };
    let mut t = Tally::default();
    for order in 0..orders.len() {
        let mut cache = None;
        for seed in 1..=seeds {
            let it = Item {
                idx: 0,
                order,
                seed,
            };
            let mut tr = Trace::default();
            let p = one_game(&sh, &mut cache, &it, Some(&mut tr));
            assert_eq!(
                p.outcome, "ended",
                "order {order} seed {seed}: {:?}",
                p.message
            );
            t.games += 1;
            for s in 0..4 {
                t.wins[s] += u32::from(p.winners >> s & 1);
            }
            if let Some(l) = tr
                .lines
                .iter()
                .find(|l| l.kind == DecisionKind::Priority as u8)
            {
                t.starts[usize::from(l.seat)] += 1;
            }
            for l in &tr.lines {
                let a = usize::from(l.seat) & 3;
                if l.kind == DecisionKind::DeclareAttackers as u8
                    && let Action::Attack {
                        target: Ref::Seat(s),
                        ..
                    } = decode(l.chosen)
                {
                    t.attacks[a][usize::from(s) & 3] += 1;
                }
                if l.kind == DecisionKind::Choose as u8
                    && l.topic == Topic::Target as u8
                    && class_of(l.chosen) == class::CHOOSE
                    && arg_of(l.chosen) < 4
                {
                    let n = arg_of(l.chosen) as usize;
                    t.players[a][n] += 1;
                    t.listed += u32::from(l.seats != 0);
                    if n == a && l.seats & !(1 << a) & 0xf != 0 {
                        t.own_beside_opponent[a] += 1;
                    }
                }
            }
        }
    }
    Some(t)
}

/// Games per seat order: 4 orders x 12 seeds = 48 games.
const SEEDS: u64 = 12;

/// The batch, played once for every test (`None`: the card data is absent).
fn batch() -> Option<&'static Tally> {
    static T: OnceLock<Option<Tally>> = OnceLock::new();
    T.get_or_init(|| tally(SEEDS)).as_ref()
}

/// CR 802.1, 508.1: each attacker may attack any opponent. Before the fix
/// the policy took the first listed attack, the lowest-index opponent, so of
/// 400 games seat 0 aimed 2,213 attackers at seat 1 and 6 at seat 3. Bound:
/// every opponent takes at least an eighth of a seat's attackers (a third
/// expected; the seeds are fixed, so the counts are exact, not a draw).
#[test]
fn attacks_spread_over_every_opponent() {
    let Some(t) = batch() else { return };
    println!("attacks: {:?}", t.attacks);
    for (a, row) in t.attacks.iter().enumerate() {
        let n: u32 = row.iter().sum();
        assert!(
            n >= 100,
            "seat {a} declared {n} attackers only: {:?}",
            t.attacks
        );
        for (d, &k) in row.iter().enumerate() {
            if d == a {
                assert_eq!(k, 0, "seat {a} never attacks itself");
            } else {
                assert!(
                    8 * k >= n,
                    "seat {a} -> seat {d}: {k} of {n}: {:?}",
                    t.attacks
                );
            }
        }
    }
}

/// CR 601.2c, 115.1: a target names any legal player. Before the fix the
/// policy took the first listed, seat 0, whoever chose (seat 0 named itself 31
/// times in 400 games). Bound: no seat names itself while an opponent is
/// listed, and seat 0 takes no more than half of the player targets the other
/// seats choose. A list may hold the chooser alone: an opponent with
/// hexproof is not listed (CR 702.11d; Metropolis Reformer's "You have
/// hexproof" leaves a Sign in Blood only its caster once the other seats
/// are out), and naming itself is then the one legal answer.
#[test]
fn player_targets_name_an_opponent() {
    let Some(t) = batch() else { return };
    println!("player targets: {:?}", t.players);
    let all: u32 = t.players.iter().flatten().sum();
    assert_eq!(
        t.listed, all,
        "every player target records the seats it listed"
    );
    for (c, &n) in t.own_beside_opponent.iter().enumerate() {
        assert_eq!(
            n, 0,
            "seat {c} targeted itself beside a listed opponent: {:?}",
            t.players
        );
    }
    let others: u32 = t.players[1..].iter().flatten().sum();
    let zero: u32 = t.players[1..].iter().map(|r| r[0]).sum();
    assert!(
        2 * zero <= others,
        "seat 0 took {zero} of {others}: {:?}",
        t.players
    );
}

/// The policy is the same in every seat and the decks rotate, so no seat
/// position should all but never win (before the fix: 0, 4, 31 and 65 percent
/// of 400 games). Bound: every seat wins at least an eighth of the 48 games
/// (a quarter expected).
#[test]
fn every_seat_position_wins_its_share() {
    let Some(t) = batch() else { return };
    println!("wins: {:?} starts: {:?} of {}", t.wins, t.starts, t.games);
    for (s, &w) in t.wins.iter().enumerate() {
        assert!(
            8 * w >= t.games,
            "seat {s} won {w} of {}: {:?}",
            t.games,
            t.wins
        );
    }
}
