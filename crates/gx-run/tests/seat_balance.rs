//! Seat balance of a bot at a four-seat Commander table (CR 103.1, 508.1,
//! 802.1): the same arm in every seat, the decks rotated through the seats, must
//! not favour a seat position. Measures, per seat, who starts, who is attacked and
//! who is targeted, from each game's decisions, played by `pair`'s own game on
//! its fixed decks.

gx_alloc::install!();

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::OnceLock;

use gx_core::control::{Decision, DecisionKind, Topic};
use gx_core::legal::operand::{Action, Ref, decode};
use gx_core::legal::{arg_of, class, class_of};
use gx_policy::{Ctx as PolCtx, Policies};
use gx_run::pair::arm::{self, Arm, Pos};
use gx_run::pair::game::{self, N};

/// The arms the balance holds for: `hbot` (#5125) and the old `hbot-v1`
/// beside `heuristic`.
const ARMS: [&str; 2] = ["heuristic", "hbot"];

/// One answered decision.
struct Line {
    seat: usize,
    kind: u8,
    topic: u8,
    chosen: u32,
    /// The seats a player target listed.
    seats: u16,
}

/// An arm that keeps what the arm it wraps answered.
struct Watch<'p> {
    inner: Box<dyn Arm + 'p>,
    lines: Rc<RefCell<Vec<Line>>>,
}

impl Arm for Watch<'_> {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn reset(&mut self, seed: u64, seat: u8) {
        self.inner.reset(seed, seat);
    }

    fn answer(&mut self, pos: &mut Pos<'_, '_>, dec: &Decision, codes: &[u32], cx: &PolCtx) -> u16 {
        let i = self.inner.answer(pos, dec, codes, cx);
        let seats = codes
            .iter()
            .filter(|&&x| class_of(x) == class::CHOOSE && arg_of(x) < 4)
            .fold(0, |m, &x| m | 1 << arg_of(x));
        self.lines.borrow_mut().push(Line {
            seat: usize::from(dec.answerer),
            kind: dec.kind as u8,
            topic: dec.topic as u8,
            chosen: codes[usize::from(i)],
            seats,
        });
        i
    }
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
    /// Player targets whose list held a seat.
    listed: u32,
}

fn tally(arm_name: &str, seeds: u64) -> Option<Tally> {
    let table = match game::fixed() {
        Ok(t) => t,
        Err(e) if e.contains("absent") => {
            println!("seatbalance: SKIP: card data absent");
            return None;
        }
        Err(e) => panic!("{e}"),
    };
    let policies = Policies::builtin();
    let mut t = Tally::default();
    for shift in 0..N {
        for seed in 1..=seeds {
            let lines = Rc::new(RefCell::new(Vec::new()));
            let mut arms: Vec<Box<dyn Arm + '_>> = (0..N)
                .map(|_| {
                    let inner = arm::arm(&policies, arm_name, &table.book, &table.facts).expect("an arm");
                    Box::new(Watch {
                        inner,
                        lines: lines.clone(),
                    }) as Box<dyn Arm + '_>
                })
                .collect();
            let p = game::play_rotated(&table, seed, shift, &mut arms, 20_000, None, None)
                .unwrap_or_else(|e| panic!("shift {shift} seed {seed}: {e}"));
            assert!(p.over, "shift {shift} seed {seed}: capped");
            t.games += 1;
            for s in 0..4 {
                t.wins[s] += u32::from(p.winners >> s & 1);
            }
            let lines = lines.borrow();
            if let Some(l) = lines.iter().find(|l| l.kind == DecisionKind::Priority as u8) {
                t.starts[l.seat] += 1;
            }
            for l in lines.iter() {
                let a = l.seat & 3;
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

/// The batch of arm `i` of [`ARMS`], played once for every test (`None`: the
/// card data is absent).
fn batch(i: usize) -> Option<&'static Tally> {
    static T: [OnceLock<Option<Tally>>; 2] = [OnceLock::new(), OnceLock::new()];
    T[i].get_or_init(|| tally(ARMS[i], SEEDS)).as_ref()
}

/// Runs `check` over every arm that has a batch.
fn each(check: impl Fn(&str, &Tally)) {
    for (i, name) in ARMS.iter().enumerate() {
        if let Some(t) = batch(i) {
            check(name, t);
        }
    }
}

/// CR 802.1, 508.1: each attacker may attack any opponent. Before the fix
/// the policy took the first listed attack, the lowest-index opponent, so of
/// 400 games seat 0 aimed 2,213 attackers at seat 1 and 6 at seat 3. Bound:
/// every opponent takes at least an eighth of a seat's attackers (a third
/// expected; the seeds are fixed, so the counts are exact, not a draw).
#[test]
fn attacks_spread_over_every_opponent() {
    each(|arm, t| {
        println!("{arm} attacks: {:?}", t.attacks);
        for (a, row) in t.attacks.iter().enumerate() {
            let n: u32 = row.iter().sum();
            assert!(
                n >= 100,
                "seat {a} declared {n} attackers only: {:?} ({arm})",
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
    });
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
    each(|arm, t| {
        println!("{arm} player targets: {:?} ({arm})", t.players);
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
    });
}

/// The policy is the same in every seat and the decks rotate, so no seat
/// position should all but never win (before the fix: 0, 4, 31 and 65 percent
/// of 400 games). Bound: every seat wins at least an eighth of the 48 games
/// (a quarter expected).
#[test]
fn every_seat_position_wins_its_share() {
    each(|arm, t| {
        println!("{arm} wins: {:?} starts: {:?} of {}", t.wins, t.starts, t.games);
        for (s, &w) in t.wins.iter().enumerate() {
            assert!(
                8 * w >= t.games,
                "seat {s} won {w} of {}: {:?}",
                t.games,
                t.wins
            );
        }
    });
}
