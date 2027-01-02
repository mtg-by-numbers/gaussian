//! The `heuristic` baseline over real four-seat Commander games: each rule is
//! checked on real decisions found by scanning games (the expectation is read
//! from the seat view and the legal list, apart from the policy), two
//! `Heuristic` seats beat two `Fixed` seats over 40 seeded games of four fixed
//! deck lists kept beside the test, `answer` allocates nothing, and one seed
//! gives one answer list. The real decks must be present: a missing release
//! fails the test.

gx_alloc::install!();

#[path = "heuristic/harness.rs"]
mod harness;

use gx_compile::layout::types::{CREATURE, INSTANT, LAND, SORCERY};
use gx_core::control::step::id as stepid;
use gx_core::control::{DecisionKind, Topic};
use gx_core::legal::operand::{Action, decode};
use gx_core::legal::{class, class_of};
use gx_encode::view::{Act, Named, Object, Place};
use gx_encode::{Pending, SeatView};
use gx_policy::{Baseline, Fixed, Heuristic, Policy, Tier, baseline, info, names};
use gx_state::zone::status;
use harness::{N, link_fixture, load, play};

/// How many times each rule was seen applied to a real decision.
#[derive(Debug, Default)]
struct Seen {
    keep: u32,
    mulligan: u32,
    land: u32,
    cast_sorcery: u32,
    cast_postcombat: u32,
    cast_instant: u32,
    pass: u32,
    attack: u32,
    attack_lethal: u32,
    attack_done: u32,
    attack_owed: u32,
    block_kill: u32,
    block_kill_with_larger: u32,
    block_chump: u32,
    block_done: u32,
    abandon: u32,
    target_seat: u32,
    target_removal: u32,
    target_own: u32,
    other_first: u32,
}

/// A rule's ranking of a listed target.
type Key<'a> = &'a dyn Fn(&Act) -> Option<i64>;

/// The scan's own record of each seat: what the rules say next.
#[derive(Default)]
struct Scan {
    seen: Seen,
    mulled: [bool; N],
    no_cast: [Option<u32>; N],
    blocked: [u64; N],
    blocked_atk: [u64; N],
}

fn pw(o: &Object) -> i32 {
    i32::from(o.power)
}

/// The damage a creature deals: printed power, never below 0 (CR 510.1a).
fn apw(o: &Object) -> i32 {
    pw(o).max(0)
}

fn obj(v: &SeatView<'_>, n: Named) -> Option<Object> {
    match n {
        Named::Object(at) => v.objects().nth(usize::from(at)),
        _ => None,
    }
}

/// The rules' safe attacker (CR 509.1, 510.1a, 704.5g): it deals damage, and
/// no untapped creature of `t` blocks it and survives or blocks it and kills
/// it (marked damage on the attacker counts).
fn safe(v: &SeatView<'_>, a: &Object, t: u8) -> bool {
    let p = apw(a);
    if p == 0 {
        return false;
    }
    let live = |b: &Object| {
        b.place == Place::Battlefield
            && b.controller == t
            && b.types & CREATURE != 0
            && b.status & (status::TAPPED | status::PHASED_OUT) == 0
    };
    let any = |f: &dyn Fn(&Object) -> bool| v.objects().any(|b| live(&b) && f(&b));
    let left = i32::from(a.toughness).saturating_sub(i32::from(a.damage));
    !any(&|b| i32::from(b.toughness) > p) || !any(&|b| apw(b) > 0 && apw(b) >= left)
}

impl Scan {
    fn decision(&mut self, v: &SeatView<'_>, p: &Pending<'_>, i: u16) {
        let i = usize::from(i);
        let s = usize::from(v.seat());
        // CR 500.8: the block memory is the combat's, so leaving the block
        // decision empties it.
        if p.kind != DecisionKind::DeclareBlockers {
            self.blocked[s] = 0;
            self.blocked_atk[s] = 0;
        }
        let code = p.codes.get(i).copied();
        let cls = code.map(class_of);
        match p.kind {
            DecisionKind::Mulligan => self.mulligan(v, s, cls),
            DecisionKind::Priority => self.priority(v, p, s, i),
            DecisionKind::DeclareAttackers => self.attack(v, p, i),
            DecisionKind::DeclareBlockers => self.block(v, p, s, i),
            DecisionKind::Choose if p.topic == Topic::Mana => {
                if p.codes.iter().any(|&c| decode(c) == Action::Done) {
                    assert_eq!(cls, Some(class::DONE), "a mana window: done when listed");
                } else if let Some(a) = p.codes.iter().position(|&c| decode(c) == Action::Abandon) {
                    assert_eq!(i, a, "a mana window: abandon when listed");
                    self.no_cast[s] = Some(v.turn());
                    self.seen.abandon += 1;
                } else {
                    assert_eq!(i, 0);
                }
            }
            DecisionKind::Choose if p.topic == Topic::Target => self.target(v, p, i),
            DecisionKind::Choose if p.topic == Topic::YesNo => {
                let want = p.codes.iter().position(|&c| class_of(c) == class::CHOOSE);
                assert_eq!(Some(i), want, "Choose/YesNo: first choose");
                self.seen.other_first += 1;
            }
            _ => {
                assert_eq!(i, 0, "{:?}/{:?}: first listed", p.kind, p.topic);
                self.seen.other_first += 1;
            }
        }
    }

    /// CR 103.5: 2 to 5 lands keep, else one mulligan.
    fn mulligan(&mut self, v: &SeatView<'_>, s: usize, cls: Option<u8>) {
        let lands = v
            .objects()
            .filter(|o| o.place == Place::Hand && o.types & LAND != 0)
            .count();
        if self.mulled[s] || (2..=5).contains(&lands) {
            assert_eq!(cls, Some(class::KEEP), "{lands} lands keep");
            self.seen.keep += 1;
        } else {
            assert_eq!(cls, Some(class::MULLIGAN), "{lands} lands mulligan");
            self.mulled[s] = true;
            self.seen.mulligan += 1;
        }
    }

    /// The best listed cast among cards `want` accepts: the highest mana value,
    /// the first listed on a tie.
    fn best(v: &SeatView<'_>, p: &Pending<'_>, want: impl Fn(&Object) -> bool) -> Option<usize> {
        let o = v.options(p).expect("the answerer's list");
        let mut best: Option<(u8, usize)> = None;
        for (i, a) in o.iter().enumerate() {
            let card = obj(v, a.subject);
            if let Some(c) = card.filter(|c| a.class == class::CAST && want(c))
                && best.is_none_or(|(m, _)| c.mana_value > m)
            {
                best = Some((c.mana_value, i));
            }
        }
        best.map(|(_, i)| i)
    }

    fn priority(&mut self, v: &SeatView<'_>, p: &Pending<'_>, s: usize, i: usize) {
        let cls = p.codes.get(i).map(|&c| class_of(c));
        let turn = v.turn();
        let step = v.step();
        let stuck = self.no_cast[s] == Some(turn);
        if v.stack_len() != 0 {
            assert_eq!(cls, Some(class::PASS), "a busy stack: pass");
            self.seen.pass += 1;
            return;
        }
        let main = step == stepid::MAIN1 || step == stepid::MAIN2;
        let land = p
            .codes
            .iter()
            .position(|&c| matches!(decode(c), Action::PlayLand { .. }));
        let want = if v.active() != 0 {
            (step == stepid::END && !stuck)
                .then(|| Self::best(v, p, |o| o.types & INSTANT != 0))
                .flatten()
        } else if !main {
            None
        } else if land.is_some() {
            land
        } else if stuck {
            None
        } else if step == stepid::MAIN1 {
            Self::best(v, p, |o| o.types & SORCERY != 0 && o.types & INSTANT == 0)
        } else {
            Self::best(v, p, |o| o.types & INSTANT == 0)
        };
        match want {
            Some(w) => {
                assert_eq!(i, w, "turn {turn} step {step}");
                let n = &mut self.seen;
                if v.active() != 0 {
                    n.cast_instant += 1;
                } else if land == Some(w) {
                    n.land += 1;
                } else if step == stepid::MAIN1 {
                    n.cast_sorcery += 1;
                } else {
                    n.cast_postcombat += 1;
                }
            }
            None => {
                assert_eq!(cls, Some(class::PASS), "nothing to do: pass");
                self.seen.pass += 1;
            }
        }
    }

    fn attack(&mut self, v: &SeatView<'_>, p: &Pending<'_>, i: usize) {
        let o = v.options(p).expect("list");
        let acts: Vec<Act> = o.iter().collect();
        let low = (1..v.seats() as u8)
            .filter(|&r| {
                !v.seat_facts(r).left
                    && acts
                        .iter()
                        .any(|a| a.class == class::ATTACK && a.target == Named::Seat(r))
            })
            .map(|r| (v.seat_facts(r).life, r))
            .collect::<Vec<_>>();
        let min = low.iter().map(|x| x.0).min();
        let lows: Vec<u8> = low
            .iter()
            .filter(|x| Some(x.0) == min)
            .map(|x| x.1)
            .collect();
        // Whether `t` has a listed attacker the rules send.
        let go = |t: u8| {
            let declared: i32 = v
                .objects()
                .filter(|b| {
                    b.place == Place::Battlefield
                        && b.controller == 0
                        && b.types & CREATURE != 0
                        && b.status & status::ATTACKING != 0
                })
                .map(|b| apw(&b))
                .sum();
            let at: Vec<&Act> = acts
                .iter()
                .filter(|a| a.class == class::ATTACK && a.target == Named::Seat(t))
                .collect();
            let listed: i32 = at
                .iter()
                .map(|a| obj(v, a.subject).map_or(0, |b| apw(&b)))
                .sum();
            let lethal = declared + listed >= v.seat_facts(t).life;
            let ok = at
                .iter()
                .any(|a| lethal || obj(v, a.subject).is_some_and(|b| safe(v, &b, t)));
            (ok, lethal)
        };
        match acts.get(i) {
            Some(a) if a.class == class::ATTACK => {
                let Named::Seat(t) = a.target else {
                    panic!("an attack at a seat")
                };
                let (_, lethal) = go(t);
                let at = obj(v, a.subject).expect("an attacker");
                if !(lows.contains(&t) && (lethal || safe(v, &at, t))) {
                    // Off the rules, which only a declaration the engine owes
                    // does (CR 508.1d: a creature attacks each combat if able,
                    // so `done` is not listed and [`Heuristic`] has no rule for
                    // it): the first listed, as for an owed block below.
                    assert!(first_done_missing(p), "an owed attack");
                    assert!(
                        lows.iter().any(|&r| !go(r).0),
                        "an owed attack only when nothing at the lowest life is safe or lethal"
                    );
                    assert_eq!(i, 0, "an owed attack: the first listed");
                    self.seen.attack_owed += 1;
                    return;
                }
                assert!(lows.contains(&t), "the lowest-life opponent");
                assert!(lethal || safe(v, &at, t), "a safe or lethal attack");
                self.seen.attack += 1;
                self.seen.attack_lethal += u32::from(lethal);
            }
            _ => {
                assert!(
                    lows.iter().any(|&t| !go(t).0),
                    "done only when no attack is safe or lethal"
                );
                self.seen.attack_done += 1;
            }
        }
    }

    fn block(&mut self, v: &SeatView<'_>, p: &Pending<'_>, s: usize, i: usize) {
        let o = v.options(p).expect("list");
        let acts: Vec<Act> = o.iter().collect();
        let row = |a: &Act| u32::try_from(a.value).ok().filter(|&r| r < 64);
        let free = |a: &Act| {
            a.class == class::BLOCK && row(a).is_some_and(|r| self.blocked[s] >> r & 1 == 0)
        };
        let at = |a: &Act| match a.attacker {
            Named::Object(at) => Some(at),
            _ => None,
        };
        let done = |at: u16| {
            self.blocked_atk[s]
                .checked_shr(u32::from(at))
                .is_some_and(|x| x & 1 == 1)
        };
        // CR 509.1: the unblocked force is one power per distinct attacker
        // the open rows name, minus the ones this seat has already blocked.
        let mut seen: Vec<u16> = Vec::new();
        let mut unblocked = 0i32;
        for a in acts.iter().filter(|a| free(a)) {
            let Some(at) = at(a).filter(|&at| !done(at)) else {
                continue;
            };
            if seen.contains(&at) {
                continue;
            }
            seen.push(at);
            unblocked += obj(v, a.attacker).map_or(0, |b| apw(&b));
        }
        let left = |b: &Object| i32::from(b.toughness).saturating_sub(i32::from(b.damage));
        let attacking = |x: &Object| {
            x.place == Place::Battlefield && x.controller != 0 && x.status & status::ATTACKING != 0
        };
        let kills = |a: &Act| {
            let (Some(b), Some(atk)) = (obj(v, a.subject), obj(v, a.attacker)) else {
                return false;
            };
            apw(&atk) < left(&b) && apw(&b) > 0 && apw(&b) >= left(&atk)
        };
        let atk_pw = |a: &Act| obj(v, a.attacker).map_or(0, |b| apw(&b));
        let blk_pw = |a: &Act| obj(v, a.subject).map_or(0, |b| apw(&b));
        match acts.get(i) {
            Some(a) if a.class == class::BLOCK => {
                let forced = first_done_missing(p);
                if forced {
                    // No `done` listed (a block is owed): the first listed.
                    assert_eq!(i, 0, "an owed block: the first listed");
                    self.seen.block_done += 1;
                    return;
                }
                assert!(free(a), "a row not blocked yet");
                if kills(a) {
                    self.seen.block_kill += 1;
                    if let Some(b) = obj(v, a.subject)
                        && v.objects().filter(|x| attacking(x)).any(|x| {
                            apw(&x) >= i32::from(b.toughness) || i32::from(x.toughness) > apw(&b)
                        })
                    {
                        self.seen.block_kill_with_larger += 1;
                    }
                } else {
                    // A chump: the damage still unblocked is at least lethal,
                    // against the biggest open attacker with the weakest blocker for it.
                    assert!(
                        unblocked >= v.seat_facts(0).life,
                        "a chump block only for lethal"
                    );
                    let top_atk = acts
                        .iter()
                        .filter(|act| free(act))
                        .map(atk_pw)
                        .max()
                        .unwrap_or(0);
                    assert_eq!(
                        atk_pw(a),
                        top_atk,
                        "a chump block goes against the biggest open attacker"
                    );
                    let min_blk = acts
                        .iter()
                        .filter(|act| free(act) && act.value == a.value)
                        .map(blk_pw)
                        .min()
                        .unwrap_or(0);
                    assert_eq!(
                        blk_pw(a),
                        min_blk,
                        "a chump block uses the weakest blocker for that attacker"
                    );
                    self.seen.block_chump += 1;
                }
                self.blocked[s] |= 1 << row(a).expect("row");
                if let Some(at) = at(a)
                    && let Some(bit) = 1u64.checked_shl(u32::from(at))
                {
                    self.blocked_atk[s] |= bit;
                }
            }
            _ => {
                assert!(
                    !acts.iter().any(|a| free(a) && kills(a)),
                    "done while a block that kills and survives its own attacker is listed"
                );
                self.seen.block_done += 1;
            }
        }
    }

    fn target(&mut self, v: &SeatView<'_>, p: &Pending<'_>, i: usize) {
        let o = v.options(p).expect("list");
        let acts: Vec<Act> = o.iter().collect();
        let seat = |a: &Act| match a.target {
            Named::Seat(r) if r != 0 && !v.seat_facts(r).left => {
                Some(i64::from(-v.seat_facts(r).life))
            }
            _ => None,
        };
        let theirs = |a: &Act| {
            obj(v, a.target)
                .filter(|b| b.controller != 0)
                .map(|b| i64::from(b.power))
        };
        let mine = |a: &Act| {
            obj(v, a.target)
                .filter(|b| b.controller == 0)
                .map(|b| i64::from(b.power))
        };
        let a = acts.get(i).expect("a listed target");
        let rules: [(Key<'_>, &mut u32); 3] = [
            (&seat, &mut self.seen.target_seat),
            (&theirs, &mut self.seen.target_removal),
            (&mine, &mut self.seen.target_own),
        ];
        for (key, count) in rules {
            if let Some(top) = acts.iter().filter_map(key).max() {
                assert_eq!(key(a), Some(top), "the best listed target");
                *count += 1;
                return;
            }
        }
        assert_eq!(i, 0, "no usable target: first listed");
        self.seen.other_first += 1;
    }
}

/// Whether the list has no `done` (the engine owes a declaration).
fn first_done_missing(p: &Pending<'_>) -> bool {
    !p.codes.iter().any(|&c| class_of(c) == class::DONE)
}

fn team(h: [bool; N]) -> [Baseline; N] {
    core::array::from_fn(|s| {
        if h[s] {
            Baseline::Heuristic(Heuristic::new())
        } else {
            Baseline::Fixed(Fixed::plain())
        }
    })
}

#[test]
fn each_rule_holds_on_real_decisions() {
    let c = load();
    let mut scan = Scan::default();
    // The decks follow the compiled cards, so a batch of cards moves the games: enough of them to meet every rule.
    for seed in 1..=24u64 {
        scan.mulled = [false; N];
        scan.no_cast = [None; N];
        scan.blocked = [0; N];
        scan.blocked_atk = [0; N];
        play(&c, seed, true, &mut team([true; N]), &mut |v, p, i| {
            scan.decision(v, p, i)
        });
    }
    println!("{:#?}", scan.seen);
    let n = &scan.seen;
    for (what, k) in [
        ("keep", n.keep),
        ("land", n.land),
        ("cast at the postcombat main", n.cast_postcombat),
        ("pass", n.pass),
        ("attack", n.attack),
        ("attack done", n.attack_done),
        (
            "block kill with a larger attacker",
            n.block_kill_with_larger,
        ),
        ("block chump", n.block_chump),
        ("other first", n.other_first),
    ] {
        assert!(k > 0, "never saw: {what}");
    }
}

/// The four deck lists the deck picker chose at the merge base the comparison
/// was calibrated on (`gx_bench::real_cmdr::picked_lists`'s own lines, Oracle
/// ids only), so a compiler change that moves the picker's choice cannot move
/// this test.
const FIXED_DECKS: &str = include_str!("fixtures/policy_decks.tsv");

/// Seats `r` and `r + 1` (mod 4) are the heuristic's: seeds rotate them.
fn seats(seed: u64) -> [bool; N] {
    let r = (seed % N as u64) as usize;
    core::array::from_fn(|s| s == r || s == (r + 1) % N)
}

/// Plays `seeds` of two `Heuristic` against two `Fixed` seats over the fixed
/// deck lists; the wins of each policy and the decided games.
fn match_up(seeds: core::ops::RangeInclusive<u64>) -> (u32, u32, u32) {
    let c = link_fixture(FIXED_DECKS);
    let (mut h, mut f, mut other) = (0, 0, 0);
    for seed in seeds {
        let mask = seats(seed);
        let p = play(&c, seed, true, &mut team(mask), &mut |_, _, _| {});
        let w: Vec<usize> = (0..N).filter(|&s| p.winners >> s & 1 == 1).collect();
        match (
            p.capped,
            w.iter().all(|&s| mask[s]),
            w.iter().all(|&s| !mask[s]),
        ) {
            (false, true, _) if !w.is_empty() => h += 1,
            (false, _, true) if !w.is_empty() => f += 1,
            _ => other += 1,
        }
    }
    (h, f, other)
}

/// Two matches of 20 seeds (together seeds 1 to 40), each inside the test
/// budget; the heuristic seats must win more than half the decided games.
/// The game is the fixed lists beside the test, never the picker's current
/// choice (D-POL1): the same 40 seeds, the same bar.
#[test]
fn two_heuristic_seats_beat_two_fixed_seats_over_40_games() {
    let (h1, f1, o1) = match_up(1..=20);
    let (h2, f2, o2) = match_up(21..=40);
    let (h, f, o) = (h1 + h2, f1 + f2, o1 + o2);
    println!("seeds 1-40: heuristic wins {h}, fixed wins {f}, undecided {o}");
    assert!(h > f, "the heuristic seats win more than half: {h} vs {f}");
}

#[test]
fn the_same_seed_gives_the_same_answers_and_nothing_allocates() {
    // `play` arms the allocator around every `answer`.
    let c = load();
    let mask = seats(5);
    let mut pols = team(mask);
    let a = play(&c, 5, true, &mut pols, &mut |_, _, _| {});
    // The same policies again (reset between games) and a fresh team agree.
    let b = play(&c, 5, true, &mut pols, &mut |_, _, _| {});
    let d = play(&c, 5, true, &mut team(mask), &mut |_, _, _| {});
    assert_eq!(a, b, "reset clears the memory");
    assert_eq!(a, d, "same seed, same answers");
}

#[test]
fn the_registry_names_it() {
    assert!(names().contains(&"heuristic"));
    let i = info("heuristic").expect("registered");
    assert_eq!(i.name, "heuristic");
    assert_eq!(i.tier, Tier::Baseline);
    assert!(i.needs_autopay && i.needs_chars);
    assert!(i.memory_bytes > 0);
    let b = baseline("heuristic").expect("registered");
    assert!(matches!(b, Baseline::Heuristic(_)));
    assert!(std::ptr::eq(b.info(), i));
    println!("heuristic memory: {} bytes", i.memory_bytes);
}
