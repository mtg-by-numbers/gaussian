//! `XE-A2`: a total divided among targets as a spell is cast is the contract's
//! `DIVISION` sequence (CR 601.2d): one `ASSIGN` decision per point above the
//! one-each floor, recipient in `b`, purpose the cast's own.
//!
//! `XE-A3`: an "unless you pay" election (CR 118.12) is the contract's `UNLESS`
//! (PAY / DECLINE), told from an ordinary yes/no by the engine's `PAY_UNLESS`
//! frame bit (`gx_core::control::choose::is_unless`).
//!
//! Not covered here, and why: a combat damage division (CR 510.1c) has no engine
//! hook that tells it from the ordinary amount ask (see the PR body, `### XE-A2`).

use gx_bench::transition::n4::{Dv, St};
use gx_core::control::{Decision, DecisionKind, Outcome, Topic};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::{act, kind, pack, unpack};
use gx_oracle::trace::{Record, parse_line};
use gx_prog::format::FormatId;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, On, Spell, Target, Timing, Trigger, seat, this};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_view::ce::part::{Face, Program};

use super::super::super::super::{CanonKind, CanonRunCfg, start_engine};
use super::super::test_session;
use super::advance_to;
use crate::canon_adapter::{CanonSession, SeatPolicy};
use crate::canon_state::{CountingRng, SeatDeck, snapshot_deal};
use crate::self_check::{StandInBook, standin_decks};

/// The stand-in book with card 4 turned into a divided spell over two players.
pub(super) struct DivBook {
    base: StandInBook,
    ops: Vec<Op>,
    targets: Vec<Target>,
    divide: u16,
    /// Which of card 4's targets may be left unchosen (`Program::up_to_targets`).
    up_to: u16,
    /// Card 4 is "pay {0} unless ..." (an ask marked `PAY_UNLESS`), not a divided spell.
    unless: bool,
    /// Card 4's payment can be made in either of two ways (with `unless`).
    two_ways: bool,
    /// Card 4's casting records (a kicker, for `canon_kick_tests.rs`).
    pub(super) castings: Vec<gx_prog::casting::Casting>,
    /// Card 4 asks for a gift as it is cast (CR 702.174a).
    pub(super) gift: bool,
    /// Card 1's enters trigger divides this amount among two target players (CR 603.3d).
    trig: u16,
    /// Card 1's second ability divides this amount among two target players (CR 602.2b).
    act: u16,
    /// Optional routine constants, cost pips, legs, and zero cast cost for card 4.
    pub(super) consts: Vec<u32>,
    pub(super) cost_pips: [u8; 8],
    pub(super) legs: Vec<gx_prog::spell::Leg>,
    pub(super) free: bool,
    /// Card 2 (land) asks to pay 2 life on entry or enter tapped (`ENTER_PRICE_LINK`).
    enter_price: bool,
}

/// The effect routines of card 1's enters trigger and its divided ability.
const TRIG_R: u16 = 0x4010;
const ACT_R: u16 = 0x4011;

impl DivBook {
    fn new(divide: u16) -> Self {
        Self::build(divide, false)
    }

    /// Card 4 is "you may pay {0}" (a plain pay ask, no `PAY_UNLESS` bit).
    fn plain_pay() -> Self {
        let mut b = Self::build(0, true);
        b.ops[0] = Op::ZERO;
        let n = gx_prog::op::assemble("PAY_COST r0, #0, #0\nPAY_COST r0, #16, #0\nRET", &mut b.ops)
            .expect("assemble");
        b.ops.truncate(n);
        b
    }

    /// Card 4 is "... unless they [way a] or [way b]", compiled as `gx-compile`
    /// does: one ask per way over one register, the second skipped when the
    /// first is paid. Each way costs nothing, so each is asked. Its caster gains
    /// 1 life for the first way and 2 for the second.
    fn unless_either() -> Self {
        let mut b = Self::build(0, true);
        b.two_ways = true;
        b.ops = vec![Op::ZERO; 11];
        let text = "PAY_COST r0, #64, #0\nPAY_COST r0, #16, #0\nJUMP_IF r0, #7\n\
                    PAY_COST r0, #65, #0\nPAY_COST r0, #17, #0\nJUMP_IF r0, #9\nRET\n\
                    GAIN_LIFE ctx.controller, #1\nRET\n\
                    GAIN_LIFE ctx.controller, #2\nRET";
        let n = gx_prog::op::assemble(text, &mut b.ops).expect("assemble");
        b.ops.truncate(n);
        b
    }

    pub(super) fn build(divide: u16, unless: bool) -> Self {
        let mut ops = vec![Op::ZERO; 4];
        let text = if unless {
            "PAY_COST r0, #64, #0\nPAY_COST r0, #16, #0\nRET"
        } else {
            "RET"
        };
        let n = gx_prog::op::assemble(text, &mut ops).expect("assemble");
        ops.truncate(n);
        let player = Target {
            zones: 0,
            types: 0,
            players: true,
            filter: gx_prog::filter::Filter::ANY,
            gift_only: false,
            kicked_only: false,
            unkicked_only: false,
        };
        Self {
            base: StandInBook::new(),
            ops,
            targets: if unless { vec![] } else { vec![player, player] },
            divide,
            up_to: 0,
            unless,
            two_ways: false,
            castings: Vec::new(),
            gift: false,
            trig: 0,
            act: 0,
            consts: Vec::new(),
            cost_pips: [0; 8],
            legs: Vec::new(),
            free: false,
            enter_price: false,
        }
    }

    /// Card 1's effect of `routine`: two player targets and the amount divided.
    fn divided_effect(&self, routine: u16, divide: u16) -> Spell<'_> {
        Spell {
            targets: &self.targets,
            ops: &self.ops,
            regs: 1,
            routine,
            divide,
            ..Spell::EMPTY
        }
    }

    fn enters_trigger(&self) -> Option<Trigger<'_>> {
        (self.trig > 0).then(|| Trigger {
            on: On::Enter,
            seat: seat::ANY,
            this: this::SOURCE,
            filter: gx_prog::filter::Filter::ANY,
            effect: self.divided_effect(TRIG_R, self.trig),
        })
    }

    fn divided_ability(&self) -> Option<Ability<'_>> {
        (self.act > 0).then(|| Ability {
            effect: self.divided_effect(ACT_R, self.act),
            ..Ability::default()
        })
    }
}

impl Program for DivBook {
    fn face(&self, card: u16, face: u8) -> Face {
        self.base.face(card, face)
    }

    fn has_entries(&self) -> bool {
        self.enter_price
    }

    fn entry(&self, card: u16, face: u8) -> gx_prog::enter::Entry {
        if self.enter_price && card == 1 && face == 0 {
            gx_prog::enter::Entry {
                price: gx_prog::enter::Price {
                    part: gx_prog::spell::Leg {
                        kind: gx_prog::part::LIFE,
                        n: 2,
                        filter: gx_prog::filter::Filter::ANY,
                    },
                    ..gx_prog::enter::Price::NONE
                },
                ..gx_prog::enter::Entry::NONE
            }
        } else {
            self.base.entry(card, face)
        }
    }

    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        if card != 4 {
            return self.base.spell(card, face);
        }
        Some(Spell {
            cost: if self.free {
                [0; 8]
            } else {
                [1, 0, 0, 0, 0, 0, 0, 1]
            },
            targets: &self.targets,
            timing: Timing::Sorcery,
            ops: &self.ops,
            consts: &self.consts,
            regs: 0x14,
            routine: 4,
            divide: self.divide,
            gift: self.gift,
            ..Spell::EMPTY
        })
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell(routine, 0)
    }

    fn ability(&self, card: u16, face: u8, i: u8) -> Option<gx_prog::spell::Ability<'_>> {
        if card == 1 && i == 1 {
            return self.divided_ability();
        }
        self.base.ability(card, face, i)
    }

    fn ability_by_routine(&self, routine: u16) -> Option<gx_prog::spell::Ability<'_>> {
        if routine == ACT_R {
            return self.divided_ability();
        }
        self.base.ability_by_routine(routine)
    }

    fn features(&self) -> gx_view::ce::part::features::Features {
        gx_view::ce::part::features::Features {
            triggers: self.trig > 0,
            ..gx_view::ce::part::features::Features::NONE
        }
    }

    fn trigger(&self, card: u16, _face: u8, i: u8) -> Option<Trigger<'_>> {
        if card == 1 && i == 0 {
            return self.enters_trigger();
        }
        None
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        if routine == TRIG_R {
            return self.enters_trigger();
        }
        None
    }

    fn identity(&self, card: u16) -> u8 {
        self.base.identity(card)
    }

    fn up_to_targets(&self, routine: u16) -> u16 {
        if routine == 4 { self.up_to } else { 0 }
    }

    fn has_casting(&self) -> bool {
        !self.castings.is_empty()
    }

    fn casting(&self, card: u16, _face: u8) -> &[gx_prog::casting::Casting] {
        if card == 4 { &self.castings } else { &[] }
    }

    /// The unless payment's cost: nothing, so the ask is always posed.
    fn cost_ability(&self, key: u16) -> Option<gx_prog::spell::Ability<'_>> {
        let way_b = self.two_ways && key == 4 | 1 << 15;
        (self.unless && (key == 4 || way_b)).then(|| gx_prog::spell::Ability {
            any_player: false,
            cost: self.cost_pips,
            tap: false,
            mana: false,
            effect: Spell {
                ops: &self.ops[self.ops.len() - 1..],
                timing: Timing::Instant,
                regs: 1,
                routine: key,
                ..Spell::EMPTY
            },
            costs: &self.legs,
            identity: 0,
            zone: 0,
        })
    }
}

pub(super) fn with_session<R>(
    book: &DivBook,
    f: impl FnOnce(&mut CanonSession<'_, DivBook>, Outcome) -> R,
) -> R {
    let (cmd, main, expanded) = standin_decks();
    let names = ["s0.txt", "s1.txt", "s2.txt", "s3.txt"];
    let seats: Vec<SeatDeck<'_>> = names
        .iter()
        .map(|&file_name| SeatDeck {
            file_name,
            main: &main,
            commanders: &cmd,
            expanded: &expanded,
        })
        .collect();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let cfg = CanonRunCfg {
        game_idx: 0,
        seed: 42,
        policy: CanonKind::Fixed,
        life: 40,
        format: FormatId::Commander as u8,
        record_trace: true,
        pay_trace: false,
        pay_follow: None,
        ls: None,
        lslog: false,
        verbose: true,
        max_turns: 8,
        max_decisions: 4000,
        seats: &seats,
        facts: None,
    };
    g.set_rng(&Xoshiro256::from_seed(cfg.seed));
    let mut rng = CountingRng::new(cfg.seed);
    let o = start_engine(&mut g, &mut d, &mut x, book, &mut rng, &cfg).expect("start_engine");
    let (sg, refs) = snapshot_deal(&mut g, 0, cfg.seed, &seats, 40).expect("snapshot");
    let mut sess = test_session(
        &mut g,
        &mut d,
        &mut x,
        book,
        CanonKind::Fixed,
        true,
        None,
        sg,
        refs,
    );
    sess.out.verbose = true;
    let o = sess.keep_all_mulligans(o).expect("mulligans");
    f(&mut sess, o)
}

/// More share asks than one cast of two targets can make means the driver loops.
const MAX_SHARE_ROUNDS: usize = 20;

/// Plays on until the cast's first share ask, answers every share ask of that
/// cast through the driver, and returns the trace.
fn divided_cast_trace(divide: u16) -> String {
    divided_trace_of(&DivBook::new(divide))
}

/// [`divided_cast_trace`] of `book`; a target that may be left unchosen is.
fn divided_trace_of(book: &DivBook) -> String {
    divided_run(book).0
}

/// [`divided_trace_of`] and the shares the stack object holds when the asks end.
fn divided_run(book: &DivBook) -> (String, [u16; 2]) {
    with_session(book, |sess, o| {
        let is_share = |s: &mut CanonSession<'_, DivBook>, d: &Decision| {
            d.kind == DecisionKind::Choose && d.topic == Topic::Announce && s.is_divide_ask(d)
        };
        let (mut o, mut asked) = (o, 0usize);
        let mut dec = loop {
            let d = advance_to(sess, o, |s, d| d.topic == Topic::Target || is_share(s, d));
            if is_share(sess, &d) {
                break d;
            }
            let mut buf = [0u32; 1024];
            let n = sess.list_codes(&d, &mut buf);
            let done = buf[..n].iter().position(|&c| decode(c) == Action::Done);
            // The k-th target ask takes the k-th candidate: one divided word's
            // targets are distinct (CR 115.3), and a trigger's list keeps the earlier pick.
            o = match done {
                Some(i) => sess.apply_native(&d, i as u16).expect("no more targets"),
                None => {
                    let pick = asked.min(n - 1);
                    asked += 1;
                    sess.apply_native(&d, pick as u16).expect("target")
                }
            };
        };
        // Every share ask of this cast, the last one (a single option) included.
        for _ in 0..MAX_SHARE_ROUNDS {
            let (obj, _) = gx_core::control::cast::divide_at(sess.g, dec.frame).expect("share");
            let o = sess.handle_decision(dec).expect("share ask");
            assert!(!sess.stopped, "stopped: {}", sess.out.trace);
            match o {
                Outcome::Decision(n) if is_share(sess, &n) => dec = n,
                _ => {
                    let at = |s: &mut CanonSession<'_, DivBook>, i| {
                        gx_core::control::cast::share_of(s.g, obj, i)
                    };
                    return (sess.out.trace.clone(), [at(sess, 0), at(sess, 1)]);
                }
            }
        }
        panic!(
            "share asks did not end within {MAX_SHARE_ROUNDS} rounds: {}",
            sess.out.trace
        )
    })
}

fn divisions(trace: &str) -> Vec<gx_oracle::trace::DecisionRec> {
    trace
        .lines()
        .filter_map(|l| match parse_line(l) {
            Ok(Record::Decision(r)) if r.kind == kind::DIVISION => Some(r),
            _ => None,
        })
        .collect()
}

fn options_of(trace: &str, k: u32) -> Vec<u64> {
    let mut buf = [0u64; 64];
    for line in trace.lines() {
        if let Ok(Record::OptionsRaw { k: rk, raw, .. }) = parse_line(line)
            && rk == k
        {
            let n = gx_oracle::trace::parse_options_into(raw, &mut buf).expect("options");
            return buf[..n].to_vec();
        }
    }
    Vec::new()
}

/// CR 601.2d: 3 divided among 2 targets gives each one point, so one point is
/// posed, over both targets in ascending ref order, with the cast's purpose.
#[test]
fn three_over_two_targets_poses_one_assign() {
    let trace = divided_cast_trace(3);
    let ds = divisions(&trace);
    assert_eq!(ds.len(), 1, "one point above the floor: {trace}");
    let opts = options_of(&trace, ds[0].k);
    assert_eq!(opts.len(), 2, "both targets are offered: {opts:016x?}");
    assert!(opts.iter().all(|&c| unpack(c).act == act::ASSIGN));
    assert!(unpack(opts[0]).b < unpack(opts[1]).b, "ascending refs");
    assert_eq!(unpack(ds[0].purpose).act, act::CAST, "the cast's purpose");
}

/// CR 601.2d: 2 divided among 2 targets is the floor alone, so no decision.
#[test]
fn the_floor_alone_poses_nothing() {
    let trace = divided_cast_trace(2);
    assert!(divisions(&trace).is_empty(), "{trace}");
}

/// CR 601.2d: 4 divided among 2 targets poses 2 points.
#[test]
fn four_over_two_targets_poses_two_assigns() {
    let trace = divided_cast_trace(4);
    assert_eq!(divisions(&trace).len(), 2, "{trace}");
}

/// CR 601.2c, 601.2d: one target chosen of "one or two" takes all 3. It is the
/// only recipient, so nothing is posed, and the empty slot stops nothing.
#[test]
fn a_target_left_unchosen_takes_no_share() {
    let mut book = DivBook::new(3);
    book.up_to = 1 << 1;
    let trace = divided_trace_of(&book);
    assert!(divisions(&trace).is_empty(), "{trace}");
}

/// Plays on until the unless card's payment ask is posed, answers it through
/// the driver and returns the trace.
fn unless_trace() -> String {
    let book = DivBook::build(0, true);
    with_session(&book, |sess, o| {
        let d = advance_to(sess, o, |s, d| {
            d.topic == Topic::YesNo && s.is_unless_ask(d)
        });
        sess.handle_decision(d).expect("unless ask");
        assert!(!sess.stopped, "stopped: {}", sess.out.trace);
        sess.out.trace.clone()
    })
}

/// CR 118.12: an "unless you pay" ask is posed as `UNLESS`, not `CHOOSE`:
/// options `PAY` then `DECLINE`, ascending, purpose 0.
#[test]
fn an_unless_ask_is_posed_as_unless_with_pay_and_decline() {
    let trace = unless_trace();
    let ds: Vec<_> = trace
        .lines()
        .filter_map(|l| match parse_line(l) {
            Ok(Record::Decision(r)) if r.kind == kind::UNLESS => Some(r),
            _ => None,
        })
        .collect();
    assert_eq!(ds.len(), 1, "one UNLESS decision: {trace}");
    assert_eq!(ds[0].purpose, 0);
    let opts = options_of(&trace, ds[0].k);
    assert_eq!(
        opts,
        vec![0xc500_0000_0000_0000, 0xc600_0000_0000_0000],
        "PAY then DECLINE: {opts:016x?}"
    );
    assert_eq!(unpack(opts[0]).act, act::PAY);
}

/// CR 118.1, 608.2d: a resolving spell's single "you may pay" ask with no
/// consequence on declining poses `CHOOSE` `YES` / `NO`, purpose 0, not
/// `MODE 0` / `1` (`canon.rs`, #6017).
#[test]
fn a_spells_single_may_pay_ask_is_posed_as_yes_no() {
    let book = DivBook::plain_pay();
    let trace = with_session(&book, |sess, o| {
        let d = advance_to(sess, o, |s, d| {
            d.topic == Topic::YesNo && !s.is_unless_ask(d) && !s.is_spell_pay_ask(d)
        });
        sess.handle_decision(d).expect("pay ask");
        assert!(!sess.stopped, "stopped: {}", sess.out.trace);
        sess.out.trace.clone()
    });
    let ds: Vec<_> = trace
        .lines()
        .filter_map(|l| match parse_line(l) {
            Ok(Record::Decision(r)) if r.kind == kind::CHOOSE && r.purpose == 0 => Some(r),
            _ => None,
        })
        .collect();
    let d = ds
        .iter()
        .find(|r| {
            options_of(&trace, r.k) == vec![pack(act::YES, 0, 0, 0, 0), pack(act::NO, 0, 0, 0, 0)]
        })
        .unwrap_or_else(|| panic!("a YES/NO decision: {trace}"));
    assert_eq!(
        gx_oracle::canon::options_hash(&options_of(&trace, d.k)),
        0x65aa_243c_8024_86f2
    );
}

/// A posed decision: kind, purpose, options, the pick.
type Posed = (u8, u64, Vec<u64>, u16);

/// Plays the two-way unless ask under the random policy of `seed`: the posed
/// decisions from the `UNLESS` on and the life its caster gained.
fn either(seed: u64) -> (Vec<Posed>, i32) {
    let book = DivBook::unless_either();
    with_session(&book, |sess, o| {
        let d = advance_to(sess, o, |s, d| {
            d.topic == Topic::YesNo && s.is_unless_ask(d)
        });
        let life = |s: &mut CanonSession<'_, DivBook>| {
            let r = gx_state::event::EmitStore::regions(s.g);
            r.seats[usize::from(d.answerer)].life
        };
        let before = life(sess);
        sess.seed = seed;
        for (s, p) in sess.pols.iter_mut().enumerate() {
            *p = SeatPolicy::new(CanonKind::Random, seed, s as u8);
        }
        let out = sess.handle_decision(d).expect("unless ask");
        assert!(!sess.stopped, "stopped: {}", sess.out.trace);
        if let Outcome::Decision(d2) = out {
            assert!(!sess.is_unless_ask(&d2), "the second way is asked again");
        }
        let trace = sess.out.trace.clone();
        let all: Vec<_> = trace
            .lines()
            .filter_map(|l| match parse_line(l) {
                Ok(Record::Decision(r)) => {
                    Some((r.kind, r.purpose, options_of(&trace, r.k), r.chosen))
                }
                _ => None,
            })
            .collect();
        let at = all.iter().position(|r| r.0 == kind::UNLESS);
        (all[at.expect("UNLESS")..].to_vec(), life(sess) - before)
    })
}

/// CR 118.12: "unless they sacrifice a permanent or discard a card" asks whether
/// to pay, then which way; the engine's second ask is no decision of its own.
#[test]
fn an_unless_payment_with_two_ways_is_pay_then_the_way() {
    let mode = |x| pack(act::MODE, 0, 0, x, 0);
    let mut seen = [false; 3];
    for seed in 0..24 {
        let (ds, gained) = either(seed);
        let pay = pack(act::PAY, 0, 0, 0, 0);
        assert_eq!(ds[0].2, vec![pay, pack(act::DECLINE, 0, 0, 0, 0)]);
        let want = if ds[0].3 == 1 {
            assert_eq!(ds.len(), 1, "declining is one decision: {ds:x?}");
            0
        } else {
            assert_eq!(ds.len(), 2, "paying asks which way: {ds:x?}");
            assert_eq!((ds[1].0, ds[1].1), (kind::CHOOSE, 0));
            assert_eq!(ds[1].2, vec![mode(0), mode(1)]);
            1 + i32::from(ds[1].3)
        };
        assert_eq!(gained, want, "the way chosen is the way paid: {ds:x?}");
        seen[want as usize] = true;
    }
    assert_eq!(seen, [true; 3], "every answer was played");
}

/// CR 603.3d, 601.2d: an enters trigger that divides 3 over two targets is the
/// contract's `DIVISION` (one `ASSIGN` for the point above the floor) with the
/// trigger's own purpose, as a divided cast is; not the engine's `x=1..n` share ask.
#[test]
fn a_divided_trigger_is_posed_as_a_division() {
    let mut book = DivBook::build(0, false);
    book.trig = 3;
    let trace = divided_trace_of(&book);
    let ds = divisions(&trace);
    assert_eq!(ds.len(), 1, "one point above the floor: {trace}");
    let opts = options_of(&trace, ds[0].k);
    assert_eq!(opts.len(), 2, "both targets are offered: {opts:016x?}");
    assert!(opts.iter().all(|&c| unpack(c).act == act::ASSIGN));
    assert_ne!(
        unpack(ds[0].purpose).act,
        act::CAST,
        "the trigger's purpose"
    );
}

/// CR 603.3d, 601.2d: 5 over two targets poses 3 points, and each share the
/// engine is told is the floor plus that target's count.
#[test]
fn a_divided_trigger_poses_a_point_each_and_applies_the_shares() {
    let mut book = DivBook::build(0, false);
    book.trig = 5;
    let (trace, shares) = divided_run(&book);
    let ds = divisions(&trace);
    assert_eq!(ds.len(), 3, "{trace}");
    // The engine's shares follow the picks: each target's count of picks plus 1.
    let mut want = [1u16; 2];
    for d in &ds {
        let pick = options_of(&trace, d.k)[usize::from(d.chosen)];
        let first = options_of(&trace, d.k)[0];
        want[usize::from(pick != first)] += 1;
    }
    assert_eq!(shares, want, "{trace}");
    assert_eq!(shares[0] + shares[1], 5);
}

/// CR 602.2b, 601.2d: an activated ability that divides 4 over two targets
/// poses 2 points as `DIVISION`.
#[test]
fn a_divided_activation_is_posed_as_a_division() {
    let mut book = DivBook::build(0, false);
    book.act = 4;
    let (trace, shares) = divided_run(&book);
    assert_eq!(divisions(&trace).len(), 2, "{trace}");
    assert_eq!(shares[0] + shares[1], 4, "{trace}");
}

/// CR 614.1c, 614.12a, 119.4: an entering permanent's optional life payment
/// ("as this enters, you may pay 2 life; if you don't, it enters tapped") is
/// posed as `kind::UNLESS` (`PAY` / `DECLINE`, purpose 0), not `CHOOSE MODE`.
#[test]
fn entering_life_payment_is_posed_as_unless() {
    use gx_state::event::EmitStore;
    use gx_state::zone::{self, status};
    let mut book = DivBook::build(0, false);
    book.enter_price = true;
    let mut seen = [false; 2];
    for seed in 1u64..40 {
        with_session(&book, |sess, mut o| {
            sess.seed = seed;
            sess.pols = (0..4)
                .map(|s| SeatPolicy::new(CanonKind::Random, seed, s))
                .collect();
            let ask = loop {
                let Outcome::Decision(d) = o else {
                    panic!("{o:?}")
                };
                let mut buf = [0u32; 1024];
                let n = sess.list_codes(&d, &mut buf);
                if let Some(i) = buf[..n]
                    .iter()
                    .position(|&c| matches!(decode(c), Action::PlayLand { .. }))
                {
                    let Outcome::Decision(ask) = sess.apply_native(&d, i as u16).expect("play")
                    else {
                        panic!("expected entering life payment");
                    };
                    break ask;
                }
                o = sess.apply_native(&d, 0).expect("step");
            };
            let seat = ask.answerer;
            assert!(sess.is_unless_ask(&ask));
            let _ = sess.handle_unless(ask).expect("handle unless");
            let rec = sess
                .out
                .trace
                .lines()
                .filter_map(|l| match parse_line(l) {
                    Ok(Record::Decision(r)) => Some(r),
                    _ => None,
                })
                .next_back()
                .expect("UNLESS decision written");
            assert_eq!((rec.kind, rec.purpose), (kind::UNLESS, 0));
            assert_eq!(
                options_of(&sess.out.trace, rec.k),
                [pack(act::PAY, 0, 0, 0, 0), pack(act::DECLINE, 0, 0, 0, 0)]
            );
            let r = EmitStore::regions(sess.g);
            let life = r.seats[usize::from(seat)].life;
            let bf = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
            let tapped = r.slots[usize::from(bf[0])].status & status::TAPPED != 0;
            assert_eq!(
                (life, tapped),
                if rec.chosen == 0 {
                    (38, false)
                } else {
                    (40, true)
                }
            );
            seen[usize::from(rec.chosen)] = true;
        });
        if seen == [true, true] {
            break;
        }
    }
    assert_eq!(seen, [true, true], "both PAY and DECLINE tested");
}

#[path = "canon_pay_shape_tests.rs"]
mod pay_shape_tests;
