//! The `hbot` target, trigger-order and other-choice stages (HB7): every rule
//! is checked on real decisions found by scanning games, with the expectation
//! computed here from the seat view and the printed card facts, apart from the
//! policy. The census is printed (`--nocapture`), and a rule the games never
//! posed fails the test by name.
//!
//! The allocator is armed around every answer by the harness's `play`, so a
//! stage that allocates fails here; the same seed twice gives the same
//! answers.
//!
//! Rules cited: R1, R2, R2', R3, R4, R7 (CR 601.2c), the trigger order
//! (CR 603.3b), an optional trigger (CR 608.2d), a commander's return
//! (CR 903.9a) and a mode (CR 700.2).

gx_alloc::install!();

#[path = "hbot/harness.rs"]
mod harness;

use gx_compile::layout::types::CREATURE;
use gx_core::control::{DecisionKind, Topic};
use gx_core::legal::arg_of;
use gx_encode::view::{Named, Object, Operand, Place};
use gx_encode::{Pending, SeatView};
use gx_policy::{Hbot, Policy};
use gx_state::zone::status;
use gx_view::chars::kw;
use harness::{N, Table, compare_with_heuristic, link_fixture, play};

const FIXED_DECKS: &str = include_str!("fixtures/game_decks.tsv");

/// R2''s tier offsets, as the stage documents them.
const TIER_THREAT: i32 = 1_000_000;
const TIER_FACE_LETHAL: i32 = 800_000;
const TIER_VALUE: i32 = 600_000;

/// The most `ORDER` codes the stage's fill holds (its `TRIGGERS`).
const TRIGGERS: usize = 16;

/// Which rule decided a target choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rule {
    /// Every option is the seat's own, and its best creature won.
    AllOwn,
    /// R2: an opposing creature beat an opposing face.
    BoardOverFace,
    /// R2': the readable damage set the choice.
    DamageTier,
    /// R3: the winner is not the highest-power creature, but the highest
    /// threat.
    ThreatNotPower,
    /// R7: nothing distinguished the top options, so the lowest index won.
    Index,
    /// R2 and R3 agree: the best threat is also the highest power.
    Plain,
}

impl Rule {
    /// The rule's name, for a failure line.
    const fn name(self) -> &'static str {
        match self {
            Rule::AllOwn => "every option is the seat's own",
            Rule::BoardOverFace => "R2 board over face",
            Rule::DamageTier => "R2' damage tier",
            Rule::ThreatNotPower => "R3 threat, not power",
            Rule::Index => "R7 lowest index",
            Rule::Plain => "R2 and R3 agree",
        }
    }

    /// A bit, so the census can print what it saw in one hex number.
    const fn bit(self) -> u8 {
        match self {
            Rule::AllOwn => 2,
            Rule::BoardOverFace => 4,
            Rule::DamageTier => 8,
            Rule::ThreatNotPower => 16,
            Rule::Index => 32,
            Rule::Plain => 64,
        }
    }
}

/// How many decisions each rule decided.
#[derive(Default)]
struct Census {
    opposing_over_own: u32,
    all_own: u32,
    board_over_face: u32,
    damage_tier: u32,
    threat_not_power: u32,
    index: u32,
    plain: u32,
    /// `ORDER` lists whose top source was not the first listed.
    ranked_order: u32,
    /// Commander returns answered with the command zone.
    commander_return: u32,
    /// Optional triggers answered yes.
    optional_yes: u32,
    /// Modes and shares answered with the first listed number.
    first_mode: u32,
    /// `ORDER` lists seen at all.
    orders: u32,
    /// Target decisions where the stack named a damage amount (R2').
    damage_seen: u32,
}

impl Census {
    fn see(&mut self, r: Rule) {
        match r {
            Rule::AllOwn => self.all_own += 1,
            Rule::BoardOverFace => self.board_over_face += 1,
            Rule::DamageTier => self.damage_tier += 1,
            Rule::ThreatNotPower => self.threat_not_power += 1,
            Rule::Index => self.index += 1,
            Rule::Plain => self.plain += 1,
        }
    }
}

/// One listed target's ranking, computed here.
struct Cand {
    i: usize,
    score: i32,
    ours: bool,
    power: i32,
    creature: bool,
    face: bool,
    /// The seat's place in turn order after the chooser, for a player.
    rel: Option<u8>,
}

/// R3's threat: power and remaining toughness, an untapped bonus, and one per
/// evasion keyword.
fn threat(o: &Object) -> i32 {
    let mut v = i32::from(o.power) * 3 + (i32::from(o.toughness) - i32::from(o.damage)) * 2;
    if o.status & status::TAPPED == 0 {
        v += 6;
    }
    for (bit, w) in [
        (kw::FLYING, 16),
        (kw::DEATHTOUCH, 12),
        (kw::FIRST_STRIKE | kw::DOUBLE_STRIKE, 8),
        (kw::VIGILANCE, 6),
        (kw::REACH, 4),
    ] {
        if o.keywords & bit != 0 {
            v += w;
        }
    }
    v
}

/// The constant damage the stack names (R2').
fn damage(v: &SeatView<'_>, p: &Pending<'_>) -> i32 {
    let mut most = 0;
    for o in v.objects() {
        if o.place == Place::Stack
            && let Some(f) = v.facts_of(&o, p)
        {
            most = most.max(i32::from(f.face_damage));
        }
    }
    most
}

/// Every listed target's rank, one per `CHOOSE` option.
fn ranks(v: &SeatView<'_>, p: &Pending<'_>) -> Vec<Cand> {
    let dmg = damage(v, p);
    let life = v.seat_facts(0).life;
    let mut out = Vec::new();
    let Ok(o) = v.options(p) else {
        return out;
    };
    for (i, a) in o.iter().enumerate() {
        let mut c = Cand {
            i,
            score: 0,
            ours: false,
            power: 0,
            creature: false,
            face: false,
            rel: None,
        };
        match a.target {
            Named::Seat(r) => {
                c.ours = r == 0;
                c.rel = Some(r);
                if !c.ours {
                    c.face = true;
                    if dmg > 0 && v.seat_facts(r).life <= dmg {
                        c.score = TIER_FACE_LETHAL;
                    }
                }
            }
            Named::Object(at) => {
                let Some(ob) = v.objects().nth(usize::from(at)) else {
                    out.push(c);
                    continue;
                };
                c.ours = ob.controller == 0;
                c.power = i32::from(ob.power);
                c.creature = ob.place == Place::Battlefield && ob.types & CREATURE != 0;
                if c.ours {
                    c.score = if c.creature { threat(&ob) } else { 0 };
                } else if c.creature {
                    let remaining = i32::from(ob.toughness) - i32::from(ob.damage);
                    c.score = threat(&ob);
                    if dmg > 0 && remaining <= dmg {
                        c.score = if ob.power > 0
                            && ob.status & status::TAPPED == 0
                            && i32::from(ob.power) >= life
                        {
                            TIER_THREAT + threat(&ob)
                        } else {
                            TIER_VALUE + threat(&ob)
                        };
                    }
                }
            }
            _ => {}
        }
        out.push(c);
    }
    out
}

/// The target the rules pick, the rule that decided it, and whether R1 held
/// (an own option was listed and the pick is not one of them).
fn expect_target(v: &SeatView<'_>, p: &Pending<'_>) -> Option<(usize, Rule, bool)> {
    let all = ranks(v, p);
    let top = |ours: bool| {
        all.iter()
            .filter(|c| c.ours == ours)
            .fold(None::<&Cand>, |best, c| match best {
                // R7: a tie keeps the first listed, but of two players the
                // one next in turn order.
                Some(b) if b.score > c.score => Some(b),
                Some(b) if b.score == c.score && !c.rel.is_some_and(|r| b.rel.is_some_and(|x| r < x)) => {
                    Some(b)
                }
                _ => Some(c),
            })
            .map(|c| c.i)
    };
    let foreign = top(false);
    let own = top(true);
    let (want, ours) = match (foreign, own) {
        // R1: an opposing option is never passed over while one is listed.
        (Some(f), _) => (f, false),
        (None, Some(o)) => (o, true),
        (None, None) => return None,
    };
    let pick = all.iter().find(|c| c.i == want)?;
    let any_own = all.iter().any(|c| c.ours);
    let any_face = all.iter().any(|c| c.face);
    let best_power = all
        .iter()
        .filter(|c| c.creature && c.ours == ours)
        .map(|c| c.power)
        .max()
        .unwrap_or(i32::MIN);
    let tied = all
        .iter()
        .filter(|c| c.ours == ours && c.score == pick.score)
        .count();
    // R1: an own option is never the answer while an opposing one is listed.
    let r1 = any_own && !ours;
    let rule = if pick.score >= TIER_VALUE {
        Rule::DamageTier
    } else if ours {
        Rule::AllOwn
    } else if pick.creature && any_face {
        Rule::BoardOverFace
    } else if pick.creature && pick.power < best_power {
        Rule::ThreatNotPower
    } else if tied > 1 {
        Rule::Index
    } else {
        Rule::Plain
    };
    Some((want, rule, r1))
}

/// The `ORDER` code the trigger order picks and whether the order ranked (its
/// top source outranked the second), computed from the view.
fn expect_order(v: &SeatView<'_>, p: &Pending<'_>) -> Option<(usize, bool)> {
    if p.codes.len() > TRIGGERS {
        return None;
    }
    let Ok(o) = v.options(p) else {
        return None;
    };
    let mut best: Option<(i32, usize)> = None;
    let mut second = i32::MIN;
    for (i, a) in o.iter().enumerate() {
        let Named::Object(at) = a.subject else {
            continue;
        };
        let worth = match v.objects().nth(usize::from(at)) {
            Some(ob) if ob.types & CREATURE != 0 => {
                let power = if ob.place == Place::Battlefield {
                    i32::from(ob.power)
                } else {
                    v.facts_of(&ob, p).map_or(0, |f| i32::from(f.power))
                };
                30 + 4 * power
            }
            Some(ob) => i32::from(ob.mana_value),
            None => 0,
        };
        match best {
            Some((w, _)) if worth <= w => second = second.max(worth),
            Some((w, _)) => {
                second = second.max(w);
                best = Some((worth, i));
            }
            None => best = Some((worth, i)),
        }
    }
    best.map(|(w, i)| (i, w > second))
}

/// The most mismatches a scan keeps (a broken stage fails every decision).
const REPORTED: usize = 8;

/// One wrong answer, named by the rule it breaks.
struct Wrong {
    rule: &'static str,
    at: String,
}

/// The other-choice decisions the port answers itself, checked one rule at a
/// time. Returns the census and every wrong answer (the first [`REPORTED`]).
fn scan(c: &impl Table, seeds: core::ops::RangeInclusive<u64>) -> (Census, Vec<Wrong>) {
    let mut census = Census::default();
    let mut wrong: Vec<Wrong> = Vec::new();
    let mut check = |rule: &'static str, seed: u64, seat: u8, want: Option<usize>, got: u16| {
        let Some(want) = want else {
            return;
        };
        if usize::from(got) != want && wrong.len() < REPORTED {
            wrong.push(Wrong {
                rule,
                at: format!("seed {seed} seat {seat}: wanted index {want}, got {got}"),
            });
        }
    };
    for seed in seeds {
        let mut pols: [Hbot; N] = core::array::from_fn(|_| Hbot::new());
        play(c, seed, true, &mut pols, &mut |v, p, i| {
            if p.kind == DecisionKind::TriggerOrder {
                census.orders += 1;
                if let Some((want, ranked)) = expect_order(v, p) {
                    check("trigger order", seed, v.seat(), Some(want), i);
                    if ranked {
                        census.ranked_order += 1;
                    }
                }
                return;
            }
            if p.kind != DecisionKind::Choose {
                return;
            }
            match p.topic {
                Topic::Target => {
                    if damage(v, p) > 0 {
                        census.damage_seen += 1;
                    }
                    if let Some((want, rule, r1)) = expect_target(v, p) {
                        check(rule.name(), seed, v.seat(), Some(want), i);
                        if r1 {
                            census.opposing_over_own += 1;
                        }
                        census.see(rule);
                    }
                }
                Topic::YesNo => {
                    // `CHOOSE | 0` is no and `CHOOSE | 1` is yes.
                    let want = p.codes.iter().position(|&c| arg_of(c) == 1);
                    check("optional trigger", seed, v.seat(), want, i);
                    if want.is_some() {
                        census.optional_yes += 1;
                    }
                }
                Topic::StateBased => {
                    let number = v
                        .options(p)
                        .map(|o| o.operand() == Operand::Number)
                        .unwrap_or(false);
                    // CR 903.9a: the command zone, not the graveyard.
                    // CR 704.5j: the legend rule keeps the first listed.
                    let want = if number {
                        p.codes.iter().position(|&c| arg_of(c) == 1)
                    } else {
                        Some(0)
                    };
                    let rule = if number {
                        "commander's return"
                    } else {
                        "legend rule"
                    };
                    check(rule, seed, v.seat(), want, i);
                    if number && want.is_some() {
                        census.commander_return += 1;
                    }
                }
                Topic::Announce => {
                    // CR 700.2: the first of the offered modes, as gorge does.
                    check("announcement", seed, v.seat(), Some(0), i);
                    census.first_mode += 1;
                }
                _ => {}
            }
        });
    }
    (census, wrong)
}

#[test]
fn every_hbot_rule_holds_on_real_decisions() {
    let c = link_fixture(FIXED_DECKS);
    let (n, wrong) = scan(&c, 1..=20);
    println!(
        "hbot census over seeds 1-20: R1 opposing-over-own {}, all-own {}, R2 board-over-face {}, \
         R3 threat-not-power {}, R2' damage tier {} (of {} decisions with a readable amount), \
         R7 index {}, R2/R3 agreeing {}, trigger orders {} ({} ranked), commander returns {}, \
         optional yeses {}, first modes {} (bits {:#04x})",
        n.opposing_over_own,
        n.all_own,
        n.board_over_face,
        n.threat_not_power,
        n.damage_tier,
        n.damage_seen,
        n.index,
        n.plain,
        n.orders,
        n.ranked_order,
        n.commander_return,
        n.optional_yes,
        n.first_mode,
        Rule::AllOwn.bit()
            | Rule::BoardOverFace.bit()
            | Rule::DamageTier.bit()
            | Rule::ThreatNotPower.bit()
            | Rule::Index.bit()
            | Rule::Plain.bit()
    );
    for w in &wrong {
        println!("{}: {}", w.rule, w.at);
    }
    assert!(wrong.is_empty(), "{} rule(s) answered wrong", wrong.len());
    assert!(n.opposing_over_own > 0, "never saw R1 (opposing over own)");
    assert!(n.board_over_face > 0, "never saw R2 (creature over face)");
    assert!(n.threat_not_power > 0, "never saw R3 (threat not power)");
    assert!(n.ranked_order > 0, "never saw a ranked trigger order");
    assert!(n.commander_return > 0, "never saw a commander's return");
    println!(
        "R2' (the damage tier): {} decision(s) with a readable damage amount{}",
        n.damage_seen,
        if n.damage_tier > 0 {
            ", the tier decided"
        } else {
            " (no fixed-deck spell names one that decides a target)"
        }
    );
}

#[test]
fn the_same_seed_gives_the_same_answers_and_nothing_allocates() {
    // `play` arms the allocator around every answer.
    let c = link_fixture(FIXED_DECKS);
    let mut pols: [Hbot; N] = core::array::from_fn(|_| Hbot::new());
    let a = play(&c, 5, true, &mut pols, &mut |_, _, _| {});
    let b = play(&c, 5, true, &mut pols, &mut |_, _, _| {});
    let d = play(
        &c,
        5,
        true,
        &mut core::array::from_fn(|_| Hbot::new()),
        &mut |_, _, _| {},
    );
    assert_eq!(a, b, "reset clears the memory");
    assert_eq!(a, d, "same seed, same answers");
}

#[test]
fn the_unported_choices_still_answer_as_heuristic() {
    // CR 117.3d: every choice the port leaves alone answers as
    // `heuristic-v0` does, which is what the frame's fallback is for.
    let c = link_fixture(FIXED_DECKS);
    let mut n = 0;
    for seed in 1..=10u64 {
        n += compare_with_heuristic(&c, seed, |p| {
            p.kind == DecisionKind::Choose
                && matches!(
                    p.topic,
                    Topic::Hand
                        | Topic::Permanent
                        | Topic::Library
                        | Topic::Replacement
                        | Topic::Plain
                )
        });
    }
    println!("compared {n} unported choice decisions over seeds 1-10");
    assert!(n > 0, "no unported choice decision in 10 seeds");
}

#[test]
fn the_registry_names_it() {
    assert!(gx_policy::names().contains(&"hbot"));
    let i = gx_policy::info("hbot").expect("registered");
    assert!(i.memory_bytes > 0);
    let b = gx_policy::baseline("hbot").expect("registered");
    assert!(matches!(b, gx_policy::Baseline::Hbot(_)));
    assert!(std::ptr::eq(b.info(), i));
}
