//! Encoding parity tests for `CanonSession`:
//! - Item 1: `purpose` for resolution chooses, trigger targets, and post-action SBA choices
//! - Item 2: flashback (`mode == 8`) `x` encoding in `encode_priority_code`
//! - Item 3: CR 903.9b commander-zone replacement choice (`YES` / `NO`)

use std::mem::offset_of;

use gx_bench::transition::n4::{Dv, St};
use gx_compile::layout::types;
use gx_core::control::{DecisionKind, Outcome, Topic, activate, cast};
use gx_core::legal::operand::{Action, decode};
use gx_core::legal::{class, code};
use gx_oracle::canon::{act, kind, owner_flag, pack, unpack};
use gx_oracle::trace::{ExceptionClass, Record, parse_line, parse_options_into};
use gx_prog::filter::Filter;
use gx_prog::format::FormatId;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{
    Ability, Leg, On, Spell, Target, Timing, Trigger, leg, seat as trig_seat, this,
};
use gx_state::event::EmitStore;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone;
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Program};
use gx_view::repl_index::stub as repl_stub;

use super::super::super::{CanonKind, CanonRunCfg, play_canon, start_engine};
use super::sync_tests::create_permanent;
use super::test_session;
use crate::canon_state::{CountingRng, SeatDeck, snapshot_deal};

const CARD_RUMMAGE: u16 = 11;
const CARD_WATCHER: u16 = 12;
const CARD_CHIEF: u16 = 13;
const CARD_BOUNCE: u16 = 14;
const CARD_FILLER: u16 = 15;
const CARD_SAC_CHIEF: u16 = 16;
/// An artifact whose ability's own cost leg is a sacrifice (CR 602.2b).
const CARD_COSTLY: u16 = 17;
/// An artifact whose ability pays a cost an instruction makes (CR 118.12).
const CARD_PAYER: u16 = 18;

/// Artifacts whose ability taps three, or two, untapped permanents (CR 602.2b).
const CARD_TAP3: u16 = 19;
const CARD_TAP2: u16 = 20;

const RT_TAP3: u16 = 0x5302;
const RT_TAP2: u16 = 0x5303;

const RT_WATCHER: u16 = 0x5100;
const RT_SAC: u16 = 0x5200;
const RT_COSTLY: u16 = 0x5300;
const RT_PAYER: u16 = 0x5301;

const ONE_CREATURE: [Target; 1] = [Target::plain(1 << 2, types::CREATURE, false)];
const SAC_SELF: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
}];
const SAC_OTHER: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_OTHER,
    n: 1,
    filter: Filter::ANY,
}];

struct EncBook {
    ret_ops: Vec<Op>,
    discard_ops: Vec<Op>,
    bounce_ops: Vec<Op>,
    pay_ops: Vec<Op>,
    option_ops: Vec<Op>,
    /// What the cost of the `PAY_COST` instruction takes.
    paid: &'static [Leg],
}

/// A sorcery whose resolution offers three numbered options (CR 608.2d, 700.2).
const CARD_OPTION: u16 = 21;

fn asm(src: &str) -> Vec<Op> {
    let mut ops = vec![Op::ZERO; 8];
    let n = gx_prog::op::assemble(src, &mut ops).expect("assemble");
    ops.truncate(n);
    ops
}

impl EncBook {
    fn new() -> Self {
        Self {
            ret_ops: asm("RET"),
            discard_ops: asm("DISCARD ctx.controller, #1, #0\nRET"),
            bounce_ops: asm("MOVE r0, #1, #0\nRET"),
            pay_ops: asm("PAY_COST r0, #0, #0\nPAY_COST r0, #16, #0\nRET"),
            option_ops: asm("CHOOSE_VALUE r0, #259, ctx.controller\nRET"),
            paid: &SAC_OTHER,
        }
    }
}

impl Program for EncBook {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        match card {
            CARD_RUMMAGE | CARD_OPTION => Face {
                types: types::SORCERY,
                name,
                ..Face::default()
            },
            CARD_BOUNCE => Face {
                types: types::INSTANT,
                name,
                ..Face::default()
            },
            CARD_WATCHER | CARD_CHIEF | CARD_SAC_CHIEF | repl_stub::MAY_ENTER => Face {
                types: types::CREATURE,
                power: 2,
                toughness: 2,
                name,
                ..Face::default()
            },
            _ => Face {
                types: types::ARTIFACT,
                name,
                ..Face::default()
            },
        }
    }

    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        match card {
            CARD_RUMMAGE => Some(Spell {
                timing: Timing::Sorcery,
                ops: &self.discard_ops,
                routine: CARD_RUMMAGE,
                ..Spell::EMPTY
            }),
            CARD_OPTION => Some(Spell {
                timing: Timing::Sorcery,
                ops: &self.option_ops,
                regs: 1,
                routine: CARD_OPTION,
                ..Spell::EMPTY
            }),
            CARD_BOUNCE => Some(Spell {
                timing: Timing::Instant,
                targets: &ONE_CREATURE,
                ops: &self.bounce_ops,
                regs: 1,
                routine: CARD_BOUNCE,
                ..Spell::EMPTY
            }),
            CARD_WATCHER | CARD_CHIEF | CARD_SAC_CHIEF | repl_stub::MAY_ENTER => Some(Spell {
                timing: Timing::Sorcery,
                ops: &self.ret_ops,
                routine: card,
                ..Spell::EMPTY
            }),
            _ => None,
        }
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell(routine, 0)
    }

    fn ability(&self, card: u16, _face: u8, i: u8) -> Option<Ability<'_>> {
        if i != 0 {
            return None;
        }
        let costly = Ability {
            cost: [0; 8],
            tap: false,
            mana: false,
            costs: &SAC_OTHER,
            effect: Spell {
                ops: &self.ret_ops,
                routine: RT_COSTLY,
                ..Spell::EMPTY
            },
            ..Ability::default()
        };
        let payer = Ability {
            cost: [0; 8],
            tap: false,
            mana: false,
            costs: &[],
            effect: Spell {
                ops: &self.pay_ops,
                regs: 1,
                timing: Timing::Instant,
                routine: RT_PAYER,
                ..Spell::EMPTY
            },
            ..Ability::default()
        };
        let tapper = |routine: u16, costs: &'static [Leg]| Ability {
            cost: [0; 8],
            tap: false,
            mana: false,
            costs,
            effect: Spell {
                ops: &self.ret_ops,
                routine,
                ..Spell::EMPTY
            },
            ..Ability::default()
        };
        match card {
            CARD_TAP3 => Some(tapper(RT_TAP3, &may_tests::TAP_THREE)),
            CARD_TAP2 => Some(tapper(RT_TAP2, &may_tests::TAP_TWO)),
            CARD_SAC_CHIEF => Some(Ability {
                cost: [0; 8],
                tap: false,
                mana: false,
                costs: &SAC_SELF,
                effect: Spell {
                    ops: &self.ret_ops,
                    routine: RT_SAC,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            }),
            CARD_COSTLY => Some(costly),
            CARD_PAYER => Some(payer),
            _ => None,
        }
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        match routine {
            RT_SAC => self.ability(CARD_SAC_CHIEF, 0, 0),
            RT_COSTLY => self.ability(CARD_COSTLY, 0, 0),
            RT_PAYER => self.ability(CARD_PAYER, 0, 0),
            RT_TAP3 => self.ability(CARD_TAP3, 0, 0),
            RT_TAP2 => self.ability(CARD_TAP2, 0, 0),
            _ => None,
        }
    }

    /// The payment of the `PAY_COST` instruction (CR 118.12, 608.2c).
    fn cost_ability(&self, routine: u16) -> Option<Ability<'_>> {
        (routine == RT_PAYER).then_some(Ability {
            cost: [0; 8],
            tap: false,
            mana: false,
            costs: self.paid,
            effect: Spell {
                ops: &self.ret_ops,
                regs: 1,
                routine,
                ..Spell::EMPTY
            },
            ..Ability::default()
        })
    }

    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }
    fn trigger(&self, card: u16, _face: u8, i: u8) -> Option<Trigger<'_>> {
        (card == CARD_WATCHER && i == 0).then_some(Trigger {
            on: On::Enter,
            seat: trig_seat::ANY,
            this: this::SOURCE,
            filter: Filter::ANY,
            effect: Spell {
                targets: &ONE_CREATURE,
                ops: &self.ret_ops,
                regs: 1,
                routine: RT_WATCHER,
                ..Spell::EMPTY
            },
        })
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        (routine == RT_WATCHER)
            .then(|| self.trigger(CARD_WATCHER, 0, 0))
            .flatten()
    }
}

fn parsed_decisions_with_opts(trace: &str) -> Vec<(gx_oracle::trace::DecisionRec, Vec<u64>)> {
    let mut out = Vec::new();
    let mut pending: Option<gx_oracle::trace::DecisionRec> = None;
    for line in trace.lines() {
        match parse_line(line) {
            Ok(Record::Decision(rec)) => {
                if let Some(prev) = pending.replace(rec) {
                    out.push((prev, Vec::new()));
                }
            }
            Ok(Record::OptionsRaw { k, raw, .. }) => {
                if let Some(rec) = pending.take()
                    && rec.k == k
                {
                    let mut buf = [0u64; 64];
                    let n = parse_options_into(raw, &mut buf).expect("parse opts");
                    out.push((rec, buf[..n].to_vec()));
                }
            }
            _ => {}
        }
    }
    if let Some(prev) = pending {
        out.push((prev, Vec::new()));
    }
    out
}

fn four_seats<'a>(
    s0_main: &'a [u16],
    s0_cmd: &'a [u16],
    s0_exp: &'a [u16],
    other_main: &'a [u16],
    empty_cmd: &'a [u16],
) -> [SeatDeck<'a>; 4] {
    [
        SeatDeck {
            file_name: "s0.txt",
            main: s0_main,
            commanders: s0_cmd,
            expanded: s0_exp,
        },
        SeatDeck {
            file_name: "s1.txt",
            main: other_main,
            commanders: empty_cmd,
            expanded: other_main,
        },
        SeatDeck {
            file_name: "s2.txt",
            main: other_main,
            commanders: empty_cmd,
            expanded: other_main,
        },
        SeatDeck {
            file_name: "s3.txt",
            main: other_main,
            commanders: empty_cmd,
            expanded: other_main,
        },
    ]
}

fn trace_cfg<'a>(seats: &'a [SeatDeck<'a>], max_decisions: u64, verbose: bool) -> CanonRunCfg<'a> {
    CanonRunCfg {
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
        verbose,
        max_turns: 5,
        max_decisions,
        seats,
        facts: None,
    }
}

/// Item 1: a resolution discard choice poses `purpose == 0`.
#[test]
fn resolution_discard_choose_has_zero_purpose() {
    let book = EncBook::new();
    let s0_main = vec![CARD_RUMMAGE; 20];
    let other_main = vec![CARD_FILLER; 20];
    let empty_cmd: Vec<u16> = Vec::new();
    let seats = four_seats(&s0_main, &empty_cmd, &s0_main, &other_main, &empty_cmd);
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let cfg = trace_cfg(&seats, 400, true);
    let out = play_canon(&mut g, &mut d, &mut x, &book, &cfg, None).expect("play");
    let decs = parsed_decisions_with_opts(&out.trace_lines);
    let discard_rec = decs
        .iter()
        .find(|(r, opts)| {
            r.kind == kind::CHOOSE
                && !opts.is_empty()
                && opts.iter().all(|&o| unpack(o).act == act::PICK)
        })
        .expect("expected a resolution discard CHOOSE decision");
    assert_eq!(
        discard_rec.0.purpose, 0,
        "resolution discard choice must have purpose 0, got {:016x}",
        discard_rec.0.purpose
    );
}

/// Item 1: a trigger's target choice poses `pack(ORDER, source_ref, 0, 0, owner_flag)`.
#[test]
fn trigger_target_choose_has_order_source_purpose() {
    let book = EncBook::new();
    let s0_main = vec![CARD_WATCHER; 20];
    let other_main = vec![CARD_FILLER; 20];
    let empty_cmd: Vec<u16> = Vec::new();
    let seats = four_seats(&s0_main, &empty_cmd, &s0_main, &other_main, &empty_cmd);
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let cfg = trace_cfg(&seats, 600, true);
    let out = play_canon(&mut g, &mut d, &mut x, &book, &cfg, None).expect("play");
    let decs = parsed_decisions_with_opts(&out.trace_lines);
    // First WATCHER enters when alone (1 target -> elided); second WATCHER enters with 2 targets.
    let mut casts = decs
        .iter()
        .filter(|(r, _)| r.kind == kind::PRIORITY && unpack(r.action).act == act::CAST)
        .map(|(r, _)| unpack(r.action));
    let _first_cast = casts.next().expect("first watcher cast");
    let second_cast = casts.next().expect("second watcher cast");
    let expected = pack(act::ORDER, second_cast.a, 0, 0, owner_flag(Some(0)));
    let trig_tgt = decs
        .iter()
        .find(|(r, opts)| {
            r.kind == kind::CHOOSE
                && opts.len() >= 2
                && opts.iter().all(|&o| unpack(o).act == act::TARGET)
        })
        .expect("expected a trigger target CHOOSE decision");
    assert_eq!(
        trig_tgt.0.purpose, expected,
        "trigger target choice must have ORDER purpose for source {:04x}",
        second_cast.a
    );
}

/// Item 1: removing the `ctx_*` fallback ensures an immediate post-activation
/// SBA choice (CR 903.9a after sacrificing commander as cost) has `purpose == 0`
/// rather than leaking the activation's `ACTIVATE` purpose.
#[test]
fn sba_after_activation_does_not_leak_ctx_purpose() {
    let book = EncBook::new();
    let other_main = vec![CARD_FILLER; 20];
    let s0_cmd = vec![CARD_SAC_CHIEF];
    let mut s0_expanded = s0_cmd.clone();
    s0_expanded.extend_from_slice(&other_main);
    let empty_cmd: Vec<u16> = Vec::new();
    let seats = four_seats(&other_main, &s0_cmd, &s0_expanded, &other_main, &empty_cmd);
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let cfg = trace_cfg(&seats, 400, true);
    let out = play_canon(&mut g, &mut d, &mut x, &book, &cfg, None).expect("play");
    let decs = parsed_decisions_with_opts(&out.trace_lines);
    let sba_rec = decs
        .iter()
        .find(|(r, opts)| {
            r.kind == kind::CHOOSE
                && opts == &[pack(act::YES, 0, 0, 0, 0), pack(act::NO, 0, 0, 0, 0)]
        })
        .expect("expected SBA commander-return YES/NO choice after sacrifice activation");
    assert_eq!(
        sba_rec.0.purpose, 0,
        "SBA choice must have purpose 0, got {:016x}",
        sba_rec.0.purpose
    );
}

/// Item 1: a cost an instruction makes while an object resolves (CR 118.12,
/// 608.2c) is a resolution choice, so the pick it poses has `purpose == 0`;
/// the same pick as an activation's own cost still carries `ACTIVATE`. Both
/// are posed by an `Activate` frame at its cost stage; the frame's `COST_ONLY`
/// flag marks the one an instruction started during another object's
/// resolution.
#[test]
fn a_resolution_pick_has_purpose_zero() {
    let (purpose, flags, _src_ref) = cost_pick(CARD_PAYER);
    assert_eq!(
        purpose, 0,
        "a cost-only frame's pick is a resolution choice, got {purpose:016x}"
    );
    assert!(
        flags & activate::flag::COST_ONLY != 0,
        "the resolution pick must be posed by a cost-only frame, flags {flags:#x}"
    );

    let (purpose, flags, src_ref) = cost_pick(CARD_COSTLY);
    assert_eq!(
        flags & activate::flag::COST_ONLY,
        0,
        "the activation's cost pick is posed by the activation's own frame, flags {flags:#x}"
    );
    assert_eq!(
        purpose,
        pack(act::ACTIVATE, src_ref, 0, 0, owner_flag(Some(0))),
        "an activation's own cost pick keeps the ACTIVATE purpose"
    );
}

/// Drives one activation of `card` under seat 0 and returns the sacrifice
/// pick's `(purpose, posing-frame flags, the source's ref)`.
fn cost_pick(card: u16) -> (u64, u8, u16) {
    let book = EncBook::new();
    let filler = vec![CARD_FILLER; 20];
    let empty_cmd: Vec<u16> = Vec::new();
    let seats = four_seats(&filler, &empty_cmd, &filler, &filler, &empty_cmd);
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let cfg = trace_cfg(&seats, 400, false);
    g.set_rng(&Xoshiro256::from_seed(cfg.seed));
    let mut rng = CountingRng::new(cfg.seed);
    let o = start_engine(&mut g, &mut d, &mut x, &book, &mut rng, &cfg).expect("start_engine");
    let (sg, refs) = snapshot_deal(&mut g, 0, cfg.seed, &seats, 40).expect("snapshot");
    let mut sess = test_session(
        &mut g,
        &mut d,
        &mut x,
        &book,
        CanonKind::Fixed,
        false,
        None,
        sg,
        refs,
    );
    // The source and one other permanent for `SACRIFICE_OTHER` to name.
    let src = create_permanent(&mut sess, card, 0, 300);
    create_permanent(&mut sess, CARD_FILLER, 0, 301);
    sess.refs.sync_created(sess.g);
    let src_ref = sess.refs.ref_of(sess.g, src).expect("source ref");

    let mut buf = [0u32; 1024];
    let mut o = sess.keep_all_mulligans(o).expect("mulligans");
    let activate_code = code(class::ACTIVATE, activate::operand(src, 0));
    for _ in 0..400 {
        let Outcome::Decision(dec) = o else {
            panic!("the game ended before the ability was activated: {o:?}")
        };
        let n = sess.list_codes(&dec, &mut buf);
        if dec.kind == DecisionKind::Priority && dec.seat == 0 {
            if let Some(i) = buf[..n].iter().position(|&c| c == activate_code) {
                o = sess.apply_native(&dec, i as u16).expect("activate");
                break;
            }
            let pass = buf[..n]
                .iter()
                .position(|&c| matches!(decode(c), Action::Pass))
                .expect("a priority decision offers a pass");
            o = sess.apply_native(&dec, pass as u16).expect("pass");
            continue;
        }
        o = sess.handle_decision(dec).expect("handle decision");
        assert!(!sess.stopped, "the session stopped before the activation");
    }
    for _ in 0..64 {
        let Outcome::Decision(dec) = o else {
            panic!("the game ended before the sacrifice pick: {o:?}")
        };
        if dec.kind == DecisionKind::Choose && dec.topic == Topic::Permanent {
            let flags = {
                let r = EmitStore::regions(sess.g);
                let at = usize::from(dec.frame) + offset_of!(CastFrame, flags);
                r.frames.get(at).copied().expect("the posing frame's flags")
            };
            return (sess.purpose_of(&dec), flags, src_ref);
        }
        let n = sess.list_codes(&dec, &mut buf);
        let i = if dec.topic == Topic::YesNo {
            buf[..n]
                .iter()
                .position(|&c| matches!(decode(c), Action::Choose { n: 1 }))
                .expect("the payment asks yes or no")
        } else {
            0
        };
        o = sess.apply_native(&dec, i as u16).expect("answer");
    }
    panic!("no sacrifice pick was posed");
}

/// Item 2: flashback (`mode == 8`) encodes `x` as the face (0 for front face,
/// 1 for non-front face) while preserving alternative-cost modes 1..=7.
#[test]
fn flashback_cast_encodes_face_as_x_and_face_down_as_alt_ordinal_1() {
    let book = EncBook::new();
    let s0_main = vec![CARD_RUMMAGE; 20];
    let other_main = vec![CARD_FILLER; 20];
    let empty_cmd: Vec<u16> = Vec::new();
    let seats = four_seats(&s0_main, &empty_cmd, &s0_main, &other_main, &empty_cmd);
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let cfg = trace_cfg(&seats, 100, false);
    g.set_rng(&Xoshiro256::from_seed(cfg.seed));
    let mut rng = CountingRng::new(cfg.seed);
    let _ = start_engine(&mut g, &mut d, &mut x, &book, &mut rng, &cfg).expect("start_engine");
    let (sg, refs) = snapshot_deal(&mut g, 0, cfg.seed, &seats, 40).expect("snapshot");
    let slot = {
        let r = EmitStore::regions(&mut *g);
        zone::segment(r.order, r.zones, r.index, zone::hand(0))[0]
    };
    let mut sess = test_session(
        &mut g,
        &mut d,
        &mut x,
        &book,
        CanonKind::Fixed,
        false,
        None,
        sg,
        refs,
    );

    let fb0 = code(class::CAST, cast::operand(slot, 0, 8));
    let u0 = unpack(sess.encode_priority_code(fb0).expect("ok").expect("some"));
    assert_eq!(u0.act, act::CAST);
    assert_eq!(u0.x, 0, "flashback front face must encode x == 0");

    let fb1 = code(class::CAST, cast::operand(slot, 2, 8));
    let u1 = unpack(sess.encode_priority_code(fb1).expect("ok").expect("some"));
    assert_eq!(u1.act, act::CAST);
    assert_eq!(
        u1.x, 1,
        "face 1 with an escape it was given must encode x == 1"
    );

    let yard0 = code(class::CAST, cast::operand(slot, 0, 9));
    let uy0 = unpack(sess.encode_priority_code(yard0).expect("ok").expect("some"));
    assert_eq!(uy0.act, act::CAST);
    assert_eq!(uy0.x, 0, "yard cast (mode 9) front face encodes x == 0");

    // Zone permissions 10..=13; markers (12: foretold 1, plotted 2; 13: granting 1) encode x == 0.
    for m in 10u8..=13 {
        for face in 0u8..=(1 + u8::from(m == 12)) {
            let c = code(class::CAST, cast::operand(slot, face, m));
            let u = unpack(sess.encode_priority_code(c).expect("ok").expect("some"));
            let want = if m >= 12 { 0 } else { u16::from(face) };
            assert_eq!(u.x, want, "mode {m} face {face}");
        }
    }

    for m in 1u8..=7 {
        let want = if m == 6 { 1 } else { u16::from(m) }; // face down (CR 702.37c): alt-cost ordinal 1
        let c0 = code(class::CAST, cast::operand(slot, 0, m));
        let um0 = unpack(sess.encode_priority_code(c0).expect("ok").expect("some"));
        assert_eq!(um0.x, want, "mode {m} face 0");
        let c1 = code(class::CAST, cast::operand(slot, 1, m));
        let um1 = unpack(sess.encode_priority_code(c1).expect("ok").expect("some"));
        assert_eq!(um1.x, (want << 4) | 1, "mode {m} face 1");
    }
}

/// A card that its own permission and an ability of this turn both let a seat
/// cast from the graveyard is one option (CR 601.3); any other pair of
/// permissions, faces or cards stays two and stops the game.
#[test]
fn two_free_permissions_of_one_graveyard_card_are_one_cast() {
    use crate::canon_adapter::act_enc::same_yard_cast;
    let cast = |slot, face, mode| code(class::CAST, cast::operand(slot, face, mode));
    let (own, turn) = (cast(41, 0, 9), cast(41, 0, 10));
    assert!(same_yard_cast(own, turn));
    assert!(!same_yard_cast(own, cast(42, 0, 10)), "another card");
    for face in 1..=3 {
        let other = cast(41, face, 9);
        assert!(!same_yard_cast(other, turn), "retrace, jump-start, escape");
    }
    for mode in [0, 8, 11, 12, 13] {
        assert!(!same_yard_cast(cast(41, 0, mode), turn), "mode {mode}");
        assert!(!same_yard_cast(own, cast(41, 0, mode)), "mode {mode}");
    }
}

/// Item 3: bouncing a commander poses a CR 903.9b replacement choice encoded as
/// `[YES, NO]` (purpose 0); YES moves it to the command zone, NO leaves it in hand.
#[test]
fn bounced_commander_replacement_poses_yes_and_no() {
    let book = EncBook::new();
    let s0_main = vec![CARD_BOUNCE; 20];
    let other_main = vec![CARD_FILLER; 20];
    let s0_cmd = vec![CARD_CHIEF];
    let mut s0_expanded = s0_cmd.clone();
    s0_expanded.extend_from_slice(&s0_main);
    let empty_cmd: Vec<u16> = Vec::new();
    let seats = four_seats(&s0_main, &s0_cmd, &s0_expanded, &other_main, &empty_cmd);
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let cfg = trace_cfg(&seats, 600, true);
    let out = play_canon(&mut g, &mut d, &mut x, &book, &cfg, None).expect("play");
    let unencodable: Vec<&str> = out
        .trace_lines
        .lines()
        .filter(|l| {
            matches!(
                parse_line(l),
                Ok(Record::Exception(e)) if e.class == ExceptionClass::Unencodable
            )
        })
        .collect();
    assert!(
        unencodable.is_empty(),
        "bouncing commander must not stop unencodable, got: {unencodable:?}"
    );
    let decs = parsed_decisions_with_opts(&out.trace_lines);
    let repl_rec = decs
        .iter()
        .find(|(r, opts)| {
            r.kind == kind::CHOOSE
                && opts == &[pack(act::YES, 0, 0, 0, 0), pack(act::NO, 0, 0, 0, 0)]
        })
        .expect("expected commander-bounce YES/NO replacement decision");
    assert_eq!(
        repl_rec.0.purpose, 0,
        "replacement choice must have purpose 0"
    );

    // Also verify native index mapping directly: YES -> command zone, NO -> hand.
    for (want_act, expect_command) in [(act::YES, true), (act::NO, false)] {
        let mut g2 = Box::new(St::EMPTY);
        let mut d2 = Box::new(Dv::ZERO);
        let mut x2 = Box::new(Scratch::ZERO);
        g2.set_rng(&Xoshiro256::from_seed(cfg.seed));
        let mut rng = CountingRng::new(cfg.seed);
        let o = start_engine(&mut g2, &mut d2, &mut x2, &book, &mut rng, &cfg).expect("start");
        let (sg, refs) = snapshot_deal(&mut g2, 0, cfg.seed, &seats, 40).expect("snapshot");
        let cmd_slot = {
            let r = EmitStore::regions(&mut *g2);
            zone::segment(r.order, r.zones, r.index, zone::command(r.n))[0]
        };
        let mut sess = test_session(
            &mut g2,
            &mut d2,
            &mut x2,
            &book,
            CanonKind::Fixed,
            false,
            None,
            sg,
            refs,
        );
        let mut o = sess.keep_all_mulligans(o).expect("mulligans");
        let mut hit = false;
        for _ in 0..400 {
            let Outcome::Decision(dec) = o else {
                break;
            };
            if dec.kind == DecisionKind::Choose && dec.topic == Topic::Replacement {
                let mut buf = [0u32; 1024];
                let n = sess.list_codes(&dec, &mut buf);
                sess.encode_choose_options(&dec, &buf[..n])
                    .expect("encode commander replacement");
                assert_eq!(sess.cands.len(), 2);
                let pick = sess
                    .cands
                    .iter()
                    .find(|c| unpack(c.code).act == want_act)
                    .expect("expected YES/NO candidate");
                let _ = sess.apply_native(&dec, pick.native_idx).expect("apply");
                let r = EmitStore::regions(sess.g);
                let z = r.slots[usize::from(cmd_slot)].zone;
                if expect_command {
                    assert_eq!(
                        z,
                        zone::command(r.n),
                        "YES must move commander to command zone"
                    );
                } else {
                    assert_eq!(z, zone::hand(0), "NO must leave commander in hand");
                }
                hit = true;
                break;
            }
            o = sess.handle_decision(dec).expect("handle");
            assert!(!sess.stopped, "unexpected stop before replacement choice");
        }
        assert!(
            hit,
            "expected to reach Topic::Replacement during commander bounce"
        );
    }
}

/// Item 3 guard: optional non-commander `Topic::Replacement` choices pose
/// `kind::REPLACE` (`REPLACE` / `DONE`, CR 614.1, 616.1) instead of stopping.
#[test]
fn non_commander_optional_replacement_poses_replace_and_done() {
    let book = EncBook::new();
    let s0_main = vec![repl_stub::MAY_ENTER; 20];
    let other_main = vec![CARD_FILLER; 20];
    let empty_cmd: Vec<u16> = Vec::new();
    let seats = four_seats(&s0_main, &empty_cmd, &s0_main, &other_main, &empty_cmd);
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let cfg = trace_cfg(&seats, 400, false);
    let out = play_canon(&mut g, &mut d, &mut x, &book, &cfg, None).expect("play");
    let has_replace = out
        .trace_lines
        .lines()
        .any(|l| matches!(parse_line(l), Ok(Record::Decision(r)) if r.kind == kind::REPLACE));
    let has_unenc = out.trace_lines.lines().any(|l| {
        matches!(parse_line(l), Ok(Record::Exception(e)) if e.class == ExceptionClass::Unencodable)
    });
    assert!(has_replace && !has_unenc, "trace:\n{}", out.trace_lines);
}

#[path = "canon_may_tests.rs"]
mod may_tests;

#[path = "canon_option_tests.rs"]
mod option_tests;
