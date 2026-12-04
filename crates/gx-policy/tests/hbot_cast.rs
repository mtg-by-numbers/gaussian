//! The `hbot` cast stage (HB3): gorge's cast ranking, checked on every cast
//! decision of 20 seeds of the four fixed policy decks, and on a second deck
//! set kept beside the test for the one rule those decks cannot decide. The
//! expectation is computed here from the seat view and the printed card facts,
//! apart from the policy: the same arithmetic, written against the view, with
//! each rule counted the turn it decides an answer.
//!
//! A decision the test judges is a priority decision that lists a cast and no
//! play-land (the land stage ranks first, and its own test checks it). Every
//! rule must be seen at least once, or the test names the one it never saw.

gx_alloc::install!();

#[path = "hbot/harness.rs"]
mod harness;

use gx_compile::layout::types::INSTANT;
use gx_core::control::step::id as stepid;
use gx_core::control::{DecisionKind, Topic};
use gx_core::legal::operand::{Action, decode};
use gx_core::legal::{class, class_of};
use gx_encode::facts::{FaceFacts, kind};
use gx_encode::view::{Named, Place};
use gx_encode::{Pending, SeatView};
use gx_policy::Hbot;
use gx_state::zone::status;
use harness::{N, Table, link_fixture, play};

/// The four deck lists the deck picker chose at the merge base the policy
/// comparison was calibrated on (D-POL1's fixed decks), kept with the test.
const FIXED_DECKS: &str = include_str!("fixtures/policy_decks.tsv");

/// The cast stage's own decks: the fixed policy decks are four mono-coloured
/// lists with no counter, so rule C5 has nothing to refuse there. This fixture
/// gives one seat a general counter and the islands to cast it, beside three
/// decks of creatures and removal that keep the games moving.
const CAST_DECKS: &str = include_str!("fixtures/cast_decks.tsv");

/// The seeds every decision is checked over.
const SEEDS: core::ops::RangeInclusive<u64> = 1..=20;

/// gorge `DefaultCastWeights` (`bots/botpolicy/cast.go`): the default
/// profile's numbers, as the rules quote them.
const CREATURE_BASE: i32 = 30;
const CREATURE_POWER: i32 = 4;
const NON_CREATURE_MV: i32 = 1;
const KICKED: i32 = 6;
const FLASHBACK: i32 = 4;
const RESERVE_SCALE: i32 = 5;
const COMMAND_TAX_SCALE: i32 = 5;

/// The cast-as modes of a cast from the graveyard by a permission
/// (`gx_core::control::cast::origin`): flashback (CR 702.34a), and a
/// permission at the card's own cost (CR 601.3).
const FLASHBACK_MODE: u8 = 8;
const YARD_MODE: u8 = 9;

/// The board's fixed table caps (`src/hbot/board.rs`): a fill that exceeds one
/// answers with `heuristic-v0`, so the test asserts none does.
const HAND_CARDS: usize = 16;
const PRODUCERS: usize = 64;
const CAST_CARDS: usize = 160;

/// A rule the ranking can be re-run without, to see which one decided.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Off {
    /// Every rule on: the expectation.
    None,
    /// C1: a creature's base worth; without it a creature scores its MV.
    CreatureBase,
    /// C1: a creature's power term.
    Power,
    /// C4: the mana reserve.
    Reserve,
    /// C6: the command-zone tax and its below-zero refusal.
    Tax,
    /// C5: the counter refusal.
    Counter,
}

/// What the rules read about the board, computed here from the view: the
/// producible mana (proposal Q3), the mana reserve, the foreign-spell census
/// and the board's own table sizes.
#[derive(Clone, Copy, Debug, Default)]
struct Read {
    producible: i32,
    reserve: i32,
    foreign: bool,
    hand: usize,
    producers: usize,
    cast: usize,
}

impl Read {
    fn of(v: &SeatView<'_>, p: &Pending<'_>) -> Read {
        let f = v.seat_facts(0);
        let mut r = Read {
            producible: i32::from(f.mana_other),
            ..Read::default()
        };
        for &n in &f.mana {
            r.producible += i32::from(n);
        }
        for o in v.objects() {
            match o.place {
                Place::Battlefield => {
                    let Some(ff) = v.facts_of(&o, p) else {
                        continue;
                    };
                    if ff.produces == 0 && !ff.produces_any {
                        continue;
                    }
                    r.producers += 1;
                    if o.status & status::TAPPED == 0 {
                        r.producible += 1;
                    }
                }
                Place::Stack => {
                    let spell = o.card != 0 || o.status & status::FACE_DOWN != 0;
                    if spell && o.controller != 0 {
                        r.foreign = true;
                    }
                }
                Place::Hand if o.known => {
                    let Some(ff) = v.facts_of(&o, p) else {
                        continue;
                    };
                    r.hand += 1;
                    r.cast += 1;
                    r.see_instant(ff);
                }
                Place::Command if o.known && o.owner == 0 => {
                    let Some(ff) = v.facts_of(&o, p) else {
                        continue;
                    };
                    r.cast += 1;
                    r.see_instant(ff);
                }
                Place::Graveyard if o.known && o.zone_seat == Some(0) => {
                    r.cast += usize::from(v.facts_of(&o, p).is_some());
                }
                Place::Exile if o.known && o.owner == 0 => {
                    r.cast += usize::from(v.facts_of(&o, p).is_some());
                }
                _ => {}
            }
        }
        r
    }

    /// The reserve is the cheapest instant-speed card's mana value (CR 702.8a).
    fn see_instant(&mut self, ff: &FaceFacts) {
        let instant = ff.kind & (kind::INSTANT | kind::FLASH) != 0;
        if instant && ff.mv > 0 && (self.reserve == 0 || i32::from(ff.mv) < self.reserve) {
            self.reserve = i32::from(ff.mv);
        }
    }

    /// Whether a fill of these objects stays inside the board's tables.
    fn fits(&self) -> bool {
        self.hand <= HAND_CARDS && self.producers <= PRODUCERS && self.cast <= CAST_CARDS
    }
}

/// C1 and C2: a creature's worth is its base plus its printed power, anything
/// else its printed mana value; an unreadable card is a non-creature of 0.
fn worth(ff: Option<&FaceFacts>, off: Off) -> i32 {
    let Some(ff) = ff else {
        return 0;
    };
    if ff.kind & kind::CREATURE != 0 {
        let base = if off == Off::CreatureBase {
            NON_CREATURE_MV * i32::from(ff.mv)
        } else {
            CREATURE_BASE
        };
        let power = if off == Off::Power {
            0
        } else {
            CREATURE_POWER * i32::from(ff.power)
        };
        base + power
    } else {
        NON_CREATURE_MV * i32::from(ff.mv)
    }
}

/// C3: the premium of another cast mode of the card, or of a second use from
/// the graveyard by a permission.
fn premium(mode: u8) -> i32 {
    match mode {
        0 => 0,
        FLASHBACK_MODE | YARD_MODE => FLASHBACK,
        _ => KICKED,
    }
}

/// C4: whether a cast of printed mana value `cost` keeps the reserve.
fn keeps(r: &Read, cost: i32) -> bool {
    r.reserve > 0 && r.producible - cost >= r.reserve
}

/// C1 to C8: the listed cast the rules pick, with `off` switched off.
fn pick(v: &SeatView<'_>, p: &Pending<'_>, r: &Read, off: Off) -> Option<usize> {
    let o = v.options(p).ok()?;
    let casts = i32::from(v.seat_facts(0).commander_casts);
    let mut best: Option<(i32, usize)> = None;
    for (i, a) in o.iter().enumerate() {
        if a.class != class::CAST {
            continue;
        }
        let Named::Object(at) = a.subject else {
            continue;
        };
        let Some(ob) = v.objects().nth(usize::from(at)) else {
            continue;
        };
        let ff = v.facts_of(&ob, p);
        let counter = ff.is_some_and(|f| f.kind & kind::COUNTER != 0);
        if off != Off::Counter && counter && !r.foreign {
            continue; // C5
        }
        let mv = ff.map_or(0, |f| i32::from(f.mv));
        let mut s = worth(ff, off) + premium(a.mode);
        if ob.place == Place::Command {
            if off != Off::Tax {
                s -= COMMAND_TAX_SCALE * casts * mv; // C6
                if s < 0 {
                    continue;
                }
            }
        } else if off != Off::Reserve && keeps(r, mv) {
            s += r.reserve * RESERVE_SCALE; // C4
        }
        if best.is_none_or(|(x, _)| s > x) {
            best = Some((s, i)); // C8: a tie keeps the lower index
        }
    }
    best.map(|(_, i)| i)
}

/// C7: `heuristic-v0`'s off-turn rule: the listed instant of the highest mana
/// value, the first listed on a tie.
fn high_instant(v: &SeatView<'_>, p: &Pending<'_>) -> Option<usize> {
    let o = v.options(p).ok()?;
    let mut best: Option<(u8, usize)> = None;
    for (i, a) in o.iter().enumerate() {
        if a.class != class::CAST {
            continue;
        }
        let Named::Object(at) = a.subject else {
            continue;
        };
        let Some(ob) = v.objects().nth(usize::from(at)) else {
            continue;
        };
        if ob.types & INSTANT == 0 {
            continue;
        }
        if best.is_none_or(|(mv, _)| ob.mana_value > mv) {
            best = Some((ob.mana_value, i));
        }
    }
    best.map(|(_, i)| i)
}

/// The index of the pass in a priority list (CR 117.3d).
fn pass_index(p: &Pending<'_>) -> usize {
    p.codes
        .iter()
        .position(|&c| class_of(c) == class::PASS)
        .unwrap_or(0)
}

/// Whether the list offers a land drop, which the land stage ranks first.
fn lists_land(p: &Pending<'_>) -> bool {
    p.codes
        .iter()
        .any(|&c| matches!(decode(c), Action::PlayLand { .. }))
}

/// Whether the list offers an activated ability, which the frame takes after
/// the cast stage declines (a later lane fills that stage).
fn lists_activate(p: &Pending<'_>) -> bool {
    p.codes.iter().any(|&c| class_of(c) == class::ACTIVATE)
}

/// Whether the list offers a cast of a counter (the printed `COUNTER` bit).
fn lists_counter(v: &SeatView<'_>, p: &Pending<'_>) -> bool {
    let Ok(o) = v.options(p) else {
        return false;
    };
    for a in o.iter() {
        if a.class != class::CAST {
            continue;
        }
        let Named::Object(at) = a.subject else {
            continue;
        };
        let Some(ob) = v.objects().nth(usize::from(at)) else {
            continue;
        };
        if v.facts_of(&ob, p)
            .is_some_and(|f| f.kind & kind::COUNTER != 0)
        {
            return true;
        }
    }
    false
}

/// A mismatch dump for the test's own diagnosis: every listed action, the
/// object it names and the printed facts the rules read.
fn dump(v: &SeatView<'_>, p: &Pending<'_>, r: &Read, win: usize, got: usize) {
    println!(
        "--- mismatch: turn {} step {} active {} stack {} read {:?} want {win} got {got}",
        v.turn(),
        v.step(),
        v.active(),
        v.stack_len(),
        r
    );
    let o = v.options(p).ok();
    for (i, &code) in p.codes.iter().enumerate() {
        let mut line = format!("  [{i}] class {:02x} code {code:08x}", class_of(code));
        if let Some(a) = o.as_ref().and_then(|o| o.get(i)) {
            line.push_str(&format!(" act {a:?}"));
            if let Named::Object(at) = a.subject
                && let Some(ob) = v.objects().nth(usize::from(at))
            {
                let ff = v.facts_of(&ob, p);
                line.push_str(&format!(
                    " obj place {:?} card {} mv_now {} types {:04x} printed mv {:?} power {:?} kind {:02x}",
                    ob.place,
                    ob.card,
                    ob.mana_value,
                    ob.types,
                    ff.map(|f| f.mv),
                    ff.map(|f| f.power),
                    ff.map_or(0, |f| f.kind),
                ));
            }
        }
        println!("{line}");
    }
}

/// How many decisions each rule decided, plus what was not judged and why.
#[derive(Debug, Default)]
struct Census {
    /// Decisions the cast ranking decided.
    cast: u32,
    /// C1: without the creature base worth, the pick changes.
    creature: u32,
    /// C1: without the power term, the pick changes.
    power: u32,
    /// C4: the picked cast kept the reserve.
    reserve_kept: u32,
    /// C4: without the reserve bonus, the pick changes.
    reserve_decided: u32,
    /// C3: the picked cast is not the card's ordinary cast (mode 0).
    premium: u32,
    /// C5: a counter was listed with no foreign spell on the stack.
    counter: u32,
    /// C6: a cast from the command zone was ranked (the pricing branch ran).
    command: u32,
    /// C6: one with a non-zero tax (a recast) was ranked.
    command_taxed: u32,
    /// C6: the command-zone cast won.
    command_won: u32,
    /// C6: it was refused for scoring below zero.
    command_refused: u32,
    /// A decision where the frame passed (C7).
    pass: u32,
    /// Decisions off the seat's own turn, as `heuristic-v0` answers them.
    off_turn: u32,
    /// Decisions the land stage ranks first, not judged here.
    land: u32,
}

impl Census {
    /// Adds `other`'s counts: the same rules over another deck set.
    fn plus(&self, other: &Census) -> Census {
        Census {
            cast: self.cast + other.cast,
            creature: self.creature + other.creature,
            power: self.power + other.power,
            reserve_kept: self.reserve_kept + other.reserve_kept,
            reserve_decided: self.reserve_decided + other.reserve_decided,
            premium: self.premium + other.premium,
            counter: self.counter + other.counter,
            command: self.command + other.command,
            command_taxed: self.command_taxed + other.command_taxed,
            command_won: self.command_won + other.command_won,
            command_refused: self.command_refused + other.command_refused,
            pass: self.pass + other.pass,
            off_turn: self.off_turn + other.off_turn,
            land: self.land + other.land,
        }
    }

    /// One line of counts.
    fn line(&self, what: &str) -> String {
        format!(
            "{what}: {} decided casts; C1 creature base {}, power {}; C3 another cast mode {}; \
             C4 reserve kept {} (decided {}); C5 counter refused {}; C6 command zone ranked {} \
             (taxed {}, won {}, refused {}); passes {}, off turn {}, land decisions {}",
            self.cast,
            self.creature,
            self.power,
            self.premium,
            self.reserve_kept,
            self.reserve_decided,
            self.counter,
            self.command,
            self.command_taxed,
            self.command_won,
            self.command_refused,
            self.pass,
            self.off_turn,
            self.land,
        )
    }

    /// Counts the rules that decided the pick `win`.
    fn see(&mut self, v: &SeatView<'_>, p: &Pending<'_>, r: &Read, win: usize) {
        if pick(v, p, r, Off::CreatureBase) != Some(win) {
            self.creature += 1;
        }
        if pick(v, p, r, Off::Power) != Some(win) {
            self.power += 1;
        }
        if pick(v, p, r, Off::Reserve) != Some(win) {
            self.reserve_decided += 1;
        }
        let o = match v.options(p) {
            Ok(o) => o,
            Err(_) => return,
        };
        if o.get(win).is_some_and(|a| a.mode != 0) {
            self.premium += 1;
        }
        let casts = i32::from(v.seat_facts(0).commander_casts);
        let mut saw_command = false;
        let mut saw_taxed = false;
        for (i, a) in o.iter().enumerate() {
            if a.class != class::CAST {
                continue;
            }
            let Named::Object(at) = a.subject else {
                continue;
            };
            let Some(ob) = v.objects().nth(usize::from(at)) else {
                continue;
            };
            let ff = v.facts_of(&ob, p);
            if ob.place != Place::Command {
                let mv = ff.map_or(0, |f| i32::from(f.mv));
                if i == win && keeps(r, mv) {
                    self.reserve_kept += 1;
                }
                continue;
            }
            // C6: the command-zone branch priced this cast from the seat's
            // cast count and exempted it from the reserve.
            saw_command = true;
            let mv = ff.map_or(0, |f| i32::from(f.mv));
            let taxed = worth(ff, Off::None) + premium(a.mode) - COMMAND_TAX_SCALE * casts * mv;
            if casts > 0 {
                saw_taxed = true;
            }
            if i == win {
                self.command_won += 1;
            } else if taxed < 0 {
                self.command_refused += 1;
            }
        }
        self.command += u32::from(saw_command);
        self.command_taxed += u32::from(saw_taxed);
    }
}

/// The census over `seeds`, asserting every judged cast decision.
fn scan(c: &impl Table, seeds: core::ops::RangeInclusive<u64>) -> Census {
    let mut census = Census::default();
    for seed in seeds {
        let mut pols: [Hbot; N] = core::array::from_fn(|_| Hbot::new());
        // The turn each seat abandoned a cast in (CR 601.2h), mirrored from
        // the frame's memory through the decisions it answers.
        let mut no_cast = [u32::MAX; N];
        play(c, seed, true, &mut pols, &mut |v, p, i| {
            let seat = usize::from(v.seat());
            if p.kind == DecisionKind::Choose && p.topic == Topic::Mana {
                let code = p.codes.get(usize::from(i)).copied().unwrap_or(0);
                if decode(code) == Action::Abandon {
                    no_cast[seat] = v.turn();
                }
                return;
            }
            if p.kind != DecisionKind::Priority || !lists_cast(p) {
                return;
            }
            let r = Read::of(v, p);
            assert!(
                r.fits(),
                "seed {seed} seat {seat}: a board table overflowed (hand {}, producers {}, \
                 casts {}), so the frame answers with heuristic-v0",
                r.hand,
                r.producers,
                r.cast
            );
            let answer = usize::from(i);
            if v.active() != 0 {
                census.off_turn += 1;
                let want =
                    (v.stack_len() == 0 && v.step() == stepid::END && no_cast[seat] != v.turn())
                        .then(|| high_instant(v, p))
                        .flatten();
                assert_eq!(
                    answer,
                    want.unwrap_or_else(|| pass_index(p)),
                    "seed {seed} seat {seat}: off turn, heuristic-v0's rule"
                );
                return;
            }
            // C7: with an empty stack the frame casts in the seat's own main
            // phases only; a non-empty stack is a response window.
            if v.stack_len() == 0 {
                let main = v.step() == stepid::MAIN1 || v.step() == stepid::MAIN2;
                if !main {
                    census.pass += 1;
                    assert_eq!(
                        answer,
                        pass_index(p),
                        "seed {seed} seat {seat}: not a main phase, so pass"
                    );
                    return;
                }
                // CR 305.1: the land stage ranks before the cast.
                if lists_land(p) {
                    census.land += 1;
                    return;
                }
                if no_cast[seat] == v.turn() {
                    census.pass += 1;
                    assert_eq!(answer, pass_index(p), "seed {seed}: no cast this turn");
                    return;
                }
            }
            // C5: a counter is never cast with no foreign spell on the stack.
            if !r.foreign && lists_counter(v, p) {
                census.counter += 1;
            }
            let full = pick(v, p, &r, Off::None);
            match full {
                Some(win) => {
                    if answer != win {
                        dump(v, p, &r, win, answer);
                    }
                    assert_eq!(
                        answer, win,
                        "seed {seed} seat {seat}: the cast rules want index {win}"
                    );
                    census.cast += 1;
                    census.see(v, p, &r, win);
                }
                None => {
                    let code = p.codes.get(answer).copied().unwrap_or(0);
                    assert_ne!(
                        class_of(code),
                        class::CAST,
                        "seed {seed} seat {seat}: the rules refused every listed cast, \
                         but hbot cast one"
                    );
                    if !lists_activate(p) {
                        assert_eq!(
                            answer,
                            pass_index(p),
                            "seed {seed} seat {seat}: nothing else to take, so pass"
                        );
                    }
                }
            }
        });
    }
    census
}

/// Whether the list offers a cast.
fn lists_cast(p: &Pending<'_>) -> bool {
    p.codes.iter().any(|&c| class_of(c) == class::CAST)
}

#[test]
fn every_cast_rule_holds_on_real_decisions() {
    let fixed = link_fixture(FIXED_DECKS);
    let a = scan(&fixed, SEEDS);
    let own = link_fixture(CAST_DECKS);
    let b = scan(&own, SEEDS);
    let n = a.plus(&b);
    println!(
        "{} (seeds {}..={})",
        a.line("the fixed policy decks"),
        SEEDS.start(),
        SEEDS.end()
    );
    println!("{}", b.line("the cast stage's decks"));
    println!("{}", n.line("both"));
    assert!(n.cast > 0, "no cast decision was decided by the ranking");
    for (what, k) in [
        ("C1 creature over non-creature", n.creature),
        ("C1 higher power first", n.power),
        ("C4 the reserve is kept", n.reserve_kept),
        ("C5 a counter is refused with no foreign spell", n.counter),
        ("C6 a command-zone cast is priced", n.command),
    ] {
        assert!(k > 0, "never saw: {what}");
    }
}
