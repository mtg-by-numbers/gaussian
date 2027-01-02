//! Driver tests for `#1401` items 34 and 35:
//! - Item 34: `encode_announce` handles `Action::Done` for multi-mode (`min < max`) spells.
//! - Item 35: `attackers_loop` tracks attack tax cumulatively and excludes committed
//!   non-vigilance attackers from tap-mana sources (CR 508.1f, 508.1h).

use gx_bench::transition::n4::{Dv, St};
use gx_compile::layout::types;
use gx_core::control::{DecisionKind, Outcome, Topic};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::{act, kind, pack, seat_ref, unpack};
use gx_prog::combat::{Check, Kind as CombatCheckKind, Scope as CombatScope};
use gx_prog::format::FormatId;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, ModePick, Spell, Timing, leg};
use gx_state::event::{EmitStore, mana as unit};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::zone::status;
use gx_view::ce::part::{Face, Filter, Op as PartOp, Part, Program, Static, layer};
use gx_view::chars::{ch_flag, kw};

use super::super::super::super::{CanonKind, CanonRunCfg, CanonSession, start_engine};
use super::super::test_session;
use super::{CARD_PLAIN, advance_to, create_permanent, decisions_of, options_of};
use crate::canon_state::{CountingRng, SeatDeck, snapshot_deal};
use crate::self_check::StandInBook;

/// Invented card id of a "choose one or more" (min=1, max=2) modal spell.
const CARD_MODAL: u16 = 22;
/// Invented card id of an enchantment taxing attackers {2} each to attack you.
const CARD_TOLL: u16 = 23;
/// Invented card id of a non-vigilance 2/2 with `{T}: Add {G}{G}`.
const CARD_TAPPER: u16 = 24;
/// Invented card id of an untapped land with `{T}: Add {G}`.
const CARD_SPRING: u16 = 25;
/// Invented card id of a vigilance 2/2 with `{T}: Add {G}{G}`.
const CARD_WATCH_TAPPER: u16 = 26;
/// Invented card id of a non-vigilance 2/2 that attacks each combat if able,
/// with `{T}: Add {G}{G}`.
const CARD_REQ_TAPPER: u16 = 27;
/// Invented card id of a 2/2 that can't attack (CR 508.1a) with `{T}: Add {G}`:
/// an untapped mana creature that stays available to pay a cost.
const CARD_MANA_WALL: u16 = 28;
/// Invented card id of a creature taxing attackers {2} each to attack you only
/// while it is untapped (CR 611.3a).
const CARD_WARDEN: u16 = 29;
/// A land with `{T}: Add {G}` and `{T}`, sacrifice it: `{G}{G}`.
const CARD_PYRE: u16 = 30;
const PYRE_SAC: u16 = 0x5C00;
#[rustfmt::skip]
const MANA_CARDS: [u16; 6] = [CARD_PYRE, CARD_SPRING, CARD_TAPPER, CARD_WATCH_TAPPER, CARD_REQ_TAPPER, CARD_MANA_WALL];
const WARDEN_CHECK: [Check; 1] = [Check {
    kind: CombatCheckKind::AttackCost,
    scope: CombatScope::AttackingYou,
    flags: gx_prog::combat::flags::SOURCE_UNTAPPED,
    pips: [0, 0, 0, 0, 0, 0, 0, 2],
    who: gx_prog::filter::Filter::ANY,
    by: gx_prog::filter::Filter::ANY,
    ..Check::NONE
}];
const REQ_ROUTINE: u16 = 0x5A00;
const REQ_STATIC: [Static; 1] = [Static {
    routine: REQ_ROUTINE,
    parts: 1,
    zones: 0,
}];
const WALL_ROUTINE: u16 = 0x5A01;
const WALL_STATIC: [Static; 1] = [Static {
    routine: WALL_ROUTINE,
    parts: 1,
    zones: 0,
}];
const TOLL_CHECK: [Check; 1] = [Check {
    kind: CombatCheckKind::AttackCost,
    scope: CombatScope::AttackingYou,
    flags: 0,
    pips: [0, 0, 0, 0, 0, 0, 0, 2],
    who: gx_prog::filter::Filter::ANY,
    by: gx_prog::filter::Filter::ANY,
    ..Check::NONE
}];
const GREEN_1: u32 = unit::word(unit::key(0, 4, unit::GENERIC), 1);
const GREEN_2: u32 = unit::word(unit::key(0, 4, unit::GENERIC), 2);

struct ModeTaxBook {
    base: StandInBook,
    ret_ops: Vec<Op>,
    add_ops: Vec<Op>,
    green_1: [u32; 1],
    green_2: [u32; 1],
}

impl ModeTaxBook {
    fn new() -> Self {
        let mut ret_ops = vec![Op::ZERO; 2];
        let rn = gx_prog::op::assemble("RET", &mut ret_ops).expect("assemble ret");
        ret_ops.truncate(rn);
        let mut add_ops = vec![Op::ZERO; 4];
        let an = gx_prog::op::assemble("ADD_MANA ctx.controller, k0\nRET", &mut add_ops)
            .expect("assemble mana");
        add_ops.truncate(an);
        Self {
            base: StandInBook::new(),
            ret_ops,
            add_ops,
            green_1: [GREEN_1],
            green_2: [GREEN_2],
        }
    }
}

impl Program for ModeTaxBook {
    fn face(&self, card: u16, face: u8) -> Face {
        match card {
            CARD_TAPPER | CARD_REQ_TAPPER | CARD_MANA_WALL | CARD_WARDEN => Face {
                types: types::CREATURE,
                power: 2,
                toughness: 2,
                mana_value: 9,
                name: u32::from(card),
                ..Face::default()
            },
            CARD_WATCH_TAPPER => Face {
                types: types::CREATURE,
                power: 2,
                toughness: 2,
                keywords: kw::VIGILANCE,
                mana_value: 9,
                name: u32::from(card),
                ..Face::default()
            },
            CARD_MODAL => Face {
                types: types::SORCERY,
                name: u32::from(card),
                ..Face::default()
            },
            CARD_TOLL => Face {
                types: types::ENCHANTMENT,
                name: u32::from(card),
                ..Face::default()
            },
            CARD_SPRING | CARD_PYRE => Face {
                types: types::LAND,
                name: u32::from(card),
                ..Face::default()
            },
            _ => self.base.face(card, face),
        }
    }

    fn has_combat_checks(&self) -> bool {
        true
    }

    fn has_rules(&self) -> bool {
        true
    }

    fn statics(&self, card: u16, face: u8) -> &[Static] {
        match card {
            CARD_REQ_TAPPER => &REQ_STATIC,
            CARD_MANA_WALL => &WALL_STATIC,
            _ => self.base.statics(card, face),
        }
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        let arg = if routine == REQ_ROUTINE && part == 0 {
            ch_flag::MUST_ATTACK
        } else if routine == WALL_ROUTINE && part == 0 {
            ch_flag::CANT_ATTACK
        } else {
            return None;
        };
        Some(Part {
            layer: layer::RULES,
            op: PartOp::Rule,
            arg: u64::from(arg >> ch_flag::RULE_SHIFT),
            ext: 0,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }

    fn combat_checks(&self, card: u16, _face: u8) -> &[Check] {
        match card {
            CARD_TOLL => &TOLL_CHECK,
            CARD_WARDEN => &WARDEN_CHECK,
            _ => &[],
        }
    }

    fn mode_pick(&self, routine: u16) -> ModePick {
        if routine == CARD_MODAL {
            ModePick {
                min: 1,
                max: 2,
                by: Default::default(),
                surcharge: [0; 8],
                budget: 0,
            }
        } else {
            ModePick::ONE
        }
    }

    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        if card == CARD_MODAL {
            Some(Spell {
                timing: Timing::Sorcery,
                modes: 2,
                ops: &self.ret_ops,
                routine: CARD_MODAL,
                ..Spell::EMPTY
            })
        } else {
            self.base.spell(card, face)
        }
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        if routine == CARD_MODAL {
            self.spell(CARD_MODAL, 0)
        } else {
            self.base.spell_by_routine(routine)
        }
    }

    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        if card == CARD_PYRE && i == 1 {
            return Some(Ability {
                tap: true,
                mana: true,
                effect: Spell {
                    ops: &self.add_ops,
                    consts: &self.green_2,
                    routine: PYRE_SAC,
                    ..Spell::EMPTY
                },
                costs: &[Leg {
                    kind: leg::SACRIFICE_SELF,
                    n: 1,
                    filter: gx_prog::filter::Filter::ANY,
                }],
                ..Ability::default()
            });
        }
        if i == 0 && MANA_CARDS.contains(&card) {
            Some(Ability {
                tap: true,
                mana: true,
                effect: Spell {
                    ops: &self.add_ops,
                    consts: if matches!(card, CARD_SPRING | CARD_MANA_WALL | CARD_PYRE) {
                        &self.green_1
                    } else {
                        &self.green_2
                    },
                    routine: 0x5B00 + card,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            })
        } else {
            self.base.ability(card, face, i)
        }
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        if routine == PYRE_SAC {
            return self.ability(CARD_PYRE, 0, 1);
        }
        if let Some(card) = routine.checked_sub(0x5B00)
            && MANA_CARDS.contains(&card)
        {
            return self.ability(card, 0, 0);
        }
        self.base.ability_by_routine(routine)
    }

    fn identity(&self, card: u16) -> u8 {
        self.base.identity(card)
    }
}

/// `#1401` item 34: `encode_announce` encodes `Action::Done` as `act::DONE`
/// alongside remaining modes for a multi-mode (`min < max`) spell, and
/// applying that candidate advances cleanly past mode announcement.
#[test]
fn encode_announce_handles_done_for_multi_mode_spell() {
    let book = ModeTaxBook::new();
    let modal_main = vec![CARD_MODAL; 20];
    let blank_main = vec![CARD_PLAIN; 20];
    let empty_cmd: Vec<u16> = Vec::new();
    let names = ["s0.txt", "s1.txt", "s2.txt", "s3.txt"];
    let seats: Vec<SeatDeck<'_>> = names
        .iter()
        .map(|&name| SeatDeck {
            file_name: name,
            main: if name == "s0.txt" {
                &modal_main
            } else {
                &blank_main
            },
            commanders: &empty_cmd,
            expanded: if name == "s0.txt" {
                &modal_main
            } else {
                &blank_main
            },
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
        max_turns: 4,
        max_decisions: 1000,
        seats: &seats,
        facts: None,
    };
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
        true,
        None,
        sg,
        refs,
    );
    let mut o = sess.keep_all_mulligans(o).expect("mulligans");

    let mut buf = [0u32; 1024];
    let cast_dec = loop {
        let Outcome::Decision(dec) = o else {
            panic!("game ended before cast");
        };
        let n = sess.list_codes(&dec, &mut buf);
        if dec.kind == DecisionKind::Priority
            && dec.seat == 0
            && let Some(ci) = buf[..n]
                .iter()
                .position(|&c| matches!(decode(c), Action::Cast { .. }))
        {
            break (dec, ci as u16);
        }
        let pass = buf[..n]
            .iter()
            .position(|&c| matches!(decode(c), Action::Pass))
            .unwrap_or(0) as u16;
        o = sess.apply_native(&dec, pass).expect("advance");
    };
    let Outcome::Decision(d1) = sess.apply_native(&cast_dec.0, cast_dec.1).expect("cast") else {
        panic!("expected first mode decision");
    };
    assert_eq!(d1.topic, Topic::Announce);
    let Outcome::Decision(d2) = sess.handle_decision(d1).expect("first mode") else {
        panic!("expected second mode decision");
    };
    assert!(!sess.stopped, "stopped on first mode: {}", sess.out.trace);
    assert_eq!(d2.topic, Topic::Announce);

    let n = sess.list_codes(&d2, &mut buf);
    assert!(
        buf[..n].iter().any(|&c| matches!(decode(c), Action::Done)),
        "expected Action::Done in second mode listing"
    );
    assert!(
        sess.encode_choose_options(&d2, &buf[..n]).is_some(),
        "encode_announce must accept Action::Done, trace:\n{}",
        sess.out.trace
    );
    let done_cand = sess
        .cands
        .iter()
        .copied()
        .find(|c| c.code == pack(act::DONE, 0, 0, 0, 0))
        .expect("expected packed act::DONE candidate");
    let after = sess
        .apply_native(&d2, done_cand.native_idx)
        .expect("apply DONE");
    assert!(
        !matches!(after, Outcome::Decision(nd) if nd.topic == Topic::Announce),
        "applying DONE must leave the mode announce stage"
    );
}

type TaxedAttack = (u8, Vec<(u32, u64)>, Vec<Vec<u64>>, bool, String);

/// Helper for `#1401` item 35: runs one `DeclareAttackers` step for the active
/// seat with `taxed_def` controlling `CARD_TOLL` ({2} tax per attacker) and
/// `attacker_board` permanents created under the active seat in order.
fn run_taxed_attack(attacker_board: &[u16]) -> TaxedAttack {
    let (taxed_def, posed, opts, stopped, trace, ()) =
        run_taxed_attack_then(attacker_board, |_, _| ());
    (taxed_def, posed, opts, stopped, trace)
}

/// `run_taxed_attack`, plus `tail` run on the session and the declaration's
/// outcome before the trace is read.
type TaxedRun<R> = (u8, Vec<(u32, u64)>, Vec<Vec<u64>>, bool, String, R);

fn run_taxed_attack_then<R>(
    attacker_board: &[u16],
    tail: impl FnOnce(&mut CanonSession<'_, ModeTaxBook>, Outcome) -> R,
) -> TaxedRun<R> {
    run_taxed_attack_by(CARD_TOLL, false, attacker_board, tail)
}

/// `run_taxed_attack_then` with the taxing permanent `taxer`, tapped when
/// `tap_taxer`.
fn run_taxed_attack_by<R>(
    taxer: u16,
    tap_taxer: bool,
    attacker_board: &[u16],
    tail: impl FnOnce(&mut CanonSession<'_, ModeTaxBook>, Outcome) -> R,
) -> TaxedRun<R> {
    let book = ModeTaxBook::new();
    let blank_main = vec![CARD_PLAIN; 20];
    let empty_cmd: Vec<u16> = Vec::new();
    let names = ["s0.txt", "s1.txt", "s2.txt", "s3.txt"];
    let seats: Vec<SeatDeck<'_>> = names
        .iter()
        .map(|&name| SeatDeck {
            file_name: name,
            main: &blank_main,
            commanders: &empty_cmd,
            expanded: &blank_main,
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
        max_turns: 2,
        max_decisions: 1000,
        seats: &seats,
        facts: None,
    };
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
        true,
        None,
        sg,
        refs,
    );
    sess.out.verbose = true;
    let o = sess.keep_all_mulligans(o).expect("mulligans");
    let first = EmitStore::regions(sess.g).header.seat_fields[1];
    let taxed_def = if first == 0 { 1 } else { 0 };
    let mut at = 300u32;
    let taxer_slot = create_permanent(&mut sess, taxer, taxed_def, at);
    if tap_taxer {
        EmitStore::regions(sess.g).slots[usize::from(taxer_slot)].status |= status::TAPPED;
    }
    at += 1;
    for &card in attacker_board {
        create_permanent(&mut sess, card, first, at);
        at += 1;
    }
    sess.refs.sync_created(sess.g);

    let dec = advance_to(&mut sess, o, |_, d| {
        d.kind == DecisionKind::DeclareAttackers && d.answerer == first
    });
    let out = sess.handle_attackers(dec).expect("handle attackers");
    let r = tail(&mut sess, out);
    let posed = decisions_of(&sess.out.trace, kind::ATTACK);
    let opts: Vec<Vec<u64>> = posed
        .iter()
        .map(|&(k, _)| options_of(&sess.out.trace, k))
        .collect();
    (taxed_def, posed, opts, sess.stopped, sess.out.trace, r)
}

/// `#1401` item 35 (a): with {2} attack tax on the lowest-seat opponent and 2
/// total mana across 2 lands, after creature 1 commits to attack the taxed
/// defender, creature 2 must NOT be offered that defender.
#[test]
fn attack_tax_cumulative_filters_second_attacker() {
    let (taxed_def, posed, opts, stopped, trace) =
        run_taxed_attack(&[CARD_SPRING, CARD_SPRING, CARD_PLAIN, CARD_PLAIN]);
    assert!(
        !stopped,
        "cumulative attack tax must not stop session, trace:\n{trace}"
    );
    assert_eq!(
        posed.len(),
        2,
        "expected 2 posed attackers, trace:\n{trace}"
    );
    assert_eq!(
        unpack(posed[0].1).b,
        seat_ref(taxed_def),
        "first attacker should attack taxed defender"
    );
    let offers_taxed_second = opts[1]
        .iter()
        .any(|&c| unpack(c).act == act::ATTACK && unpack(c).b == seat_ref(taxed_def));
    assert!(
        !offers_taxed_second,
        "second attacker must not be offered taxed defender once mana is committed, opts={:016x?}",
        opts[1]
    );
}

/// `#3121` (CR 508.1d, 611.3a): "as long as this is untapped" taxes attackers
/// only while the taxing creature is untapped, so with it tapped the defender
/// is offered to an attacker that has no mana; with it untapped it is not.
#[test]
fn attack_tax_while_untapped_is_not_priced_when_the_taxer_is_tapped() {
    for (tapped, offered) in [(true, true), (false, false)] {
        let (taxed_def, posed, opts, stopped, trace, ()) =
            run_taxed_attack_by(CARD_WARDEN, tapped, &[CARD_PLAIN], |_, _| ());
        assert!(!stopped, "must not stop, trace:\n{trace}");
        assert_eq!(posed.len(), 1, "one posed attacker, trace:\n{trace}");
        let has = opts[0]
            .iter()
            .any(|&c| unpack(c).act == act::ATTACK && unpack(c).b == seat_ref(taxed_def));
        assert_eq!(
            has, offered,
            "taxer tapped={tapped}: taxed defender offered={offered}, opts={:016x?}",
            opts[0]
        );
    }
}

/// `#1401` item 35 (b): committing an untapped non-vigilance mana creature to
/// attack excludes its tap-mana from paying attack tax for a second creature.
#[test]
fn attack_tax_excludes_committed_non_vigilance_mana_attacker() {
    let (taxed_def, posed, opts, stopped, trace) = run_taxed_attack(&[CARD_TAPPER, CARD_PLAIN]);
    assert!(
        !stopped,
        "tapped mana attacker must not stop session, trace:\n{trace}"
    );
    assert_eq!(
        posed.len(),
        2,
        "expected 2 posed attackers, trace:\n{trace}"
    );
    assert_eq!(
        unpack(posed[0].1).act,
        act::ATTACK,
        "mana creature attacks an untaxed opponent"
    );
    let offers_taxed_second = opts[1]
        .iter()
        .any(|&c| unpack(c).act == act::ATTACK && unpack(c).b == seat_ref(taxed_def));
    assert!(
        !offers_taxed_second,
        "second attacker must not be offered taxed defender after mana creature attacks, opts={:016x?}",
        opts[1]
    );
}

/// `#1401` item 35 guard: a vigilance mana creature does not tap when attacking
/// (CR 508.1f, 702.20b), so it can attack the taxed defender AND pay its own {2}
/// tax, leaving creature 2 unable to pay a second {2}.
#[test]
fn vigilance_mana_attacker_keeps_tap_mana_for_first_tax_only() {
    let (taxed_def, posed, opts, stopped, trace) =
        run_taxed_attack(&[CARD_WATCH_TAPPER, CARD_PLAIN]);
    assert!(
        !stopped,
        "vigilance mana attacker must not stop session, trace:\n{trace}"
    );
    assert_eq!(
        posed.len(),
        2,
        "expected 2 posed attackers, trace:\n{trace}"
    );
    assert_eq!(
        unpack(posed[0].1).b,
        seat_ref(taxed_def),
        "vigilance mana creature can attack taxed defender and pay {{2}} itself"
    );
    let offers_taxed_second = opts[1]
        .iter()
        .any(|&c| unpack(c).act == act::ATTACK && unpack(c).b == seat_ref(taxed_def));
    assert!(
        !offers_taxed_second,
        "second attacker still cannot pay a second {{2}}, opts={:016x?}",
        opts[1]
    );
}

/// `#1631` (CR 508.1d, 508.1f, 508.1i): a required non-vigilance attacker taps
/// as an attacker is declared (508.1f) before attack-tax mana abilities are
/// activated (508.1i), so its `{T}` mana cannot fund an earlier-posed optional
/// attacker's tax. The optional attacker (lower ref) must not be offered the
/// taxed defender, and the required one must still be posed and attack.
#[test]
fn required_mana_attacker_does_not_fund_an_earlier_attackers_tax() {
    let (taxed_def, posed, opts, stopped, trace) =
        run_taxed_attack(&[CARD_PLAIN, CARD_REQ_TAPPER, CARD_SPRING]);
    assert!(
        !stopped,
        "the required attacker must not be skipped, trace:\n{trace}"
    );
    assert_eq!(
        posed.len(),
        2,
        "expected 2 posed attackers, trace:\n{trace}"
    );
    let offers_taxed_first = opts[0]
        .iter()
        .any(|&c| unpack(c).act == act::ATTACK && unpack(c).b == seat_ref(taxed_def));
    assert!(
        !offers_taxed_first,
        "the optional attacker must not be offered the taxed defender, opts={:016x?}",
        opts[0]
    );
    assert_eq!(
        unpack(posed[1].1).act,
        act::ATTACK,
        "required attacker attacks"
    );
}

/// `#1564` (CR 508.1i): the mana window an attack tax poses is planned from the
/// frame's locked total, not paid by the greedy fallback. The two lands pay the
/// `{2}`, lowest ref first, and no `mana plan fallback` note is written.
#[test]
fn attack_tax_window_is_planned_not_a_fallback() {
    let (_, _, _, stopped, trace, (windows, tapped)) =
        run_taxed_attack_then(&[CARD_SPRING, CARD_SPRING, CARD_PLAIN], |sess, out| {
            let mut windows = 0;
            let mut o = out;
            while let Outcome::Decision(d) = o {
                if d.topic != Topic::Mana {
                    break;
                }
                windows += 1;
                o = sess.handle_mana_window(d).expect("mana window");
            }
            let r = EmitStore::regions(sess.g);
            let tapped = r
                .slots
                .iter()
                .filter(|s| s.status & status::TAPPED != 0)
                .count();
            (windows, tapped)
        });
    assert!(
        !stopped,
        "attack tax payment must not stop, trace:\n{trace}"
    );
    assert!(windows > 0, "expected a mana window, trace:\n{trace}");
    assert!(
        !trace.contains("mana plan fallback"),
        "attack tax window fell back to greedy payment, trace:\n{trace}"
    );
    assert!(tapped >= 2, "both lands pay the tax, tapped={tapped}");
}

/// `#1564` (CR 508.1i, canonical payment rule 2(a)): the attack-tax window is
/// planned from the frame's locked total, so a `{2}` tax taps the two untapped
/// lands and leaves the untapped mana creature, which has the *lower* ref,
/// untapped. The greedy fallback taps the lowest-ref source, the creature.
#[test]
fn attack_tax_window_taps_lands_before_a_lower_ref_mana_creature() {
    let (_, posed, _, stopped, trace, (wall_tapped, lands_tapped)) = run_taxed_attack_then(
        &[CARD_MANA_WALL, CARD_SPRING, CARD_SPRING, CARD_PLAIN],
        |sess, out| {
            let mut o = out;
            while let Outcome::Decision(d) = o {
                if d.topic != Topic::Mana {
                    break;
                }
                o = sess.handle_mana_window(d).expect("mana window");
            }
            // Slots follow the helper: the toll, then the board in order.
            let r = EmitStore::regions(sess.g);
            let tapped = |slot: usize| r.slots[slot].status & status::TAPPED != 0;
            (tapped(301), tapped(302) && tapped(303))
        },
    );
    assert!(
        !stopped,
        "attack tax payment must not stop, trace:\n{trace}"
    );
    assert!(
        !trace.contains("mana plan fallback"),
        "attack tax window fell back to greedy payment, trace:\n{trace}"
    );
    // The wall can't attack, so it is offered `NO_ATTACK` alone and elided;
    // only the plain creature's declaration is recorded.
    assert_eq!(posed.len(), 1, "only the plain attacker is posed");
    assert!(lands_tapped, "both lands pay the tax, trace:\n{trace}");
    assert!(
        !wall_tapped,
        "the lower-ref mana creature must stay untapped, trace:\n{trace}"
    );
}

/// CR 508.1h, 605.1a: a land's `{T}`, sacrifice it: `{G}{G}` pays a {2} attack tax.
#[test]
fn a_sacrifice_mana_ability_counts_toward_the_attack_tax() {
    let (taxed_def, posed, opts, stopped, trace) = run_taxed_attack(&[CARD_PYRE, CARD_PLAIN]);
    assert!(
        !stopped && posed.len() == 1,
        "one attacker, trace:\n{trace}"
    );
    assert!(
        opts[0]
            .iter()
            .any(|&c| unpack(c).act == act::ATTACK && unpack(c).b == seat_ref(taxed_def)),
        "the sacrifice ability's two mana pay the {{2}} tax, opts={:016x?}",
        opts[0]
    );
}
