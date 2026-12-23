//! The CR 616.1 replacement order as the contract's `REPLACE` decision
//! (`canon_replace.rs`): two draw replacements of two sources on one seat, and
//! protection against a shield.

use gx_bench::transition::n4::{Dv, St};
use gx_compile::layout::types;
use gx_core::control::{DecisionKind, Outcome, Topic};
use gx_oracle::canon::{act, kind, owner_flag, unpack};
use gx_oracle::trace::{ExceptionClass, Record, parse_line, parse_options_into};
use gx_prog::filter::{Clause, Filter, MAX_WORDS, sig};
use gx_prog::format::FormatId;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Timing};
use gx_state::event::EmitStore;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::zone;
use gx_view::ce::part::{Face, Program};
use gx_view::repl_index::{ReplDef, routine, stub as repl_stub};

use super::super::{CanonKind, CanonRunCfg, play_canon, start_engine};
use super::tests::test_session;
use crate::canon_state::{CountingRng, SeatDeck, snapshot_deal};

/// Free sorcery-speed artifacts: the two draw stubs, and a filler.
struct DrawBook {
    ret: Vec<Op>,
}

impl Program for DrawBook {
    fn face(&self, card: u16, _face: u8) -> Face {
        let ty = if card == repl_stub::DREDGE_TWO {
            types::SORCERY
        } else {
            types::ARTIFACT
        };
        Face {
            types: ty,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        matches!(
            card,
            repl_stub::DRAW_TWO | repl_stub::DRAW_TO_LIFE | repl_stub::DREDGE_TWO
        )
        .then_some(Spell {
            timing: Timing::Sorcery,
            ops: &self.ret,
            routine: card,
            ..Spell::EMPTY
        })
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell(routine, 0)
    }
}

/// Seat 0 casts "draw two instead" and "gain 1 life instead" (CR 614.1a, 616.1):
/// its next draw poses `REPLACE`, one option per effect in ascending source
/// ref, the drawing seat in `b`, purpose 0, and no replacement choice stops the
/// game.
#[test]
fn two_draw_replacements_pose_replace_by_source() {
    let mut ret = vec![Op::ZERO; 8];
    let n = gx_prog::op::assemble("RET", &mut ret).expect("assemble");
    ret.truncate(n);
    let book = DrawBook { ret };
    let s0: Vec<u16> = (0..20)
        .map(|i| [repl_stub::DRAW_TWO, repl_stub::DRAW_TO_LIFE][i % 2])
        .collect();
    let other = [15u16; 20];
    let seat = |file_name, main| SeatDeck {
        file_name,
        main,
        commanders: &[],
        expanded: main,
    };
    let seats = [
        seat("s0.txt", &s0[..]),
        seat("s1.txt", &other[..]),
        seat("s2.txt", &other[..]),
        seat("s3.txt", &other[..]),
    ];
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
        max_turns: 9,
        max_decisions: 600,
        seats: &seats,
        facts: None,
    };
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    let out = play_canon(&mut g, &mut d, &mut x, &book, &cfg, None).expect("play");
    let mut orders = Vec::new();
    let mut last = None;
    for l in out.trace_lines.lines() {
        match parse_line(l) {
            Ok(Record::Exception(e)) => assert!(
                e.class != ExceptionClass::Unencodable,
                "no unencodable stop expected: {l}"
            ),
            Ok(Record::Decision(r)) => last = Some(r),
            Ok(Record::OptionsRaw { k, raw, .. }) => {
                if let Some(r) = last.take().filter(|r| r.k == k && r.kind == kind::REPLACE) {
                    let mut buf = [0u64; 64];
                    let n = parse_options_into(raw, &mut buf).expect("options");
                    orders.push((r, buf[..n].to_vec()));
                }
            }
            _ => {}
        }
    }
    assert!(
        !orders.is_empty(),
        "expected a REPLACE decision:\n{}",
        out.trace_lines
    );
    for (r, opts) in orders {
        assert_eq!(r.purpose, 0, "a replacement order has purpose 0");
        assert!(opts.len() >= 2, "a posed order has two effects or more");
        let mut prev = None;
        for &o in &opts {
            let u = unpack(o);
            assert_eq!(u.act, act::REPLACE);
            assert_eq!(u.b, 0, "the draw affects seat 0, who orders it");
            assert_eq!(u.flags, owner_flag(Some(0)), "seat 0 owns each source");
            assert!(
                prev.is_none_or(|p| u.a > p),
                "one option per source, ascending"
            );
            prev = Some(u.a);
        }
    }
}

fn draw_book() -> DrawBook {
    let mut ret = vec![Op::ZERO; 8];
    let n = gx_prog::op::assemble("RET", &mut ret).expect("assemble");
    ret.truncate(n);
    DrawBook { ret }
}

fn draw_cfg<'a>(
    seats: &'a [SeatDeck<'a>; 4],
    seed: u64,
    policy: CanonKind,
    trace: bool,
) -> CanonRunCfg<'a> {
    CanonRunCfg {
        game_idx: 0,
        seed,
        policy,
        life: 40,
        format: FormatId::Commander as u8,
        record_trace: trace,
        pay_trace: false,
        pay_follow: None,
        ls: None,
        lslog: false,
        verbose: trace,
        max_turns: 12,
        max_decisions: 600,
        seats,
        facts: None,
    }
}

fn zone_len(g: &mut St, z: u8) -> usize {
    let r = EmitStore::regions(g);
    zone::segment(r.order, r.zones, r.index, z).len()
}

/// Seat 0 casts free dredge-2 sorceries into its graveyard (CR 702.52a, 614.1,
/// 121.6): subsequent draws pose `REPLACE` with one `act::REPLACE` per dredge
/// card in ascending source ref followed by one `act::DONE` to decline all of
/// them, purpose 0, and never stop with `X unencodable`.
#[test]
fn dredge_draw_poses_replace_and_done() {
    let book = draw_book();
    let other = [15u16; 24];
    let (mut saw_lone, mut saw_multi, mut saw_done, mut saw_repl) = (false, false, false, false);
    for (s0, seed) in [
        (
            (0..24)
                .map(|i| {
                    if i % 6 == 0 {
                        repl_stub::DREDGE_TWO
                    } else {
                        15
                    }
                })
                .collect::<Vec<_>>(),
            7u64,
        ),
        (vec![repl_stub::DREDGE_TWO; 24], 42u64),
    ] {
        let seat = |file_name, main| SeatDeck {
            file_name,
            main,
            commanders: &[],
            expanded: main,
        };
        let seats = [
            seat("s0.txt", &s0[..]),
            seat("s1.txt", &other[..]),
            seat("s2.txt", &other[..]),
            seat("s3.txt", &other[..]),
        ];
        let cfg = draw_cfg(&seats, seed, CanonKind::Random, true);
        let (mut g, mut d, mut x) = (
            Box::new(St::EMPTY),
            Box::new(Dv::ZERO),
            Box::new(Scratch::ZERO),
        );
        let out = play_canon(&mut g, &mut d, &mut x, &book, &cfg, None).expect("play");
        let (mut orders, mut last) = (Vec::new(), None);
        for l in out.trace_lines.lines() {
            match parse_line(l) {
                Ok(Record::Exception(e)) => assert!(
                    e.class != ExceptionClass::Unencodable,
                    "no unencodable stop expected: {l}"
                ),
                Ok(Record::Decision(r)) => last = Some(r),
                Ok(Record::OptionsRaw { k, raw, .. }) => {
                    if let Some(r) = last.take().filter(|r| r.k == k && r.kind == kind::REPLACE) {
                        let mut buf = [0u64; 64];
                        let n = parse_options_into(raw, &mut buf).expect("options");
                        orders.push((r, buf[..n].to_vec()));
                    }
                }
                _ => {}
            }
        }
        assert!(
            !orders.is_empty(),
            "expected dredge REPLACE:\n{}",
            out.trace_lines
        );
        for (r, opts) in orders {
            assert_eq!(r.purpose, 0, "a replacement order has purpose 0");
            let (&done, repls) = opts.split_last().expect("non-empty");
            assert!(!repls.is_empty(), "optional replacement has REPLACE + DONE");
            let du = unpack(done);
            assert_eq!(
                (du.act, du.a, du.b, du.x, du.flags),
                (act::DONE, 0, 0, 0, 0)
            );
            saw_lone |= repls.len() == 1;
            saw_multi |= repls.len() >= 2;
            let mut prev = None;
            for &o in repls {
                let u = unpack(o);
                assert_eq!(
                    (u.act, u.b, u.flags),
                    (act::REPLACE, 0, owner_flag(Some(0)))
                );
                assert!(prev.is_none_or(|p| u.a > p), "ascending source ref");
                prev = Some(u.a);
            }
            let chosen = unpack(r.action).act;
            saw_done |= chosen == act::DONE;
            saw_repl |= chosen == act::REPLACE;
        }
    }
    assert!(saw_lone && saw_multi && saw_done && saw_repl);
}

fn run_to_first_replacement<F>(s0: &[u16], check: F)
where
    F: FnOnce(&mut super::super::CanonSession<'_, DrawBook>, gx_core::control::Decision, &[u32]),
{
    run_book(&draw_book(), s0, check);
}

/// Plays `book` with seat 0's deck `s0` until the first replacement choice.
fn run_book<P: Program, F>(book: &P, s0: &[u16], check: F)
where
    F: FnOnce(&mut super::super::CanonSession<'_, P>, gx_core::control::Decision, &[u32]),
{
    let other = [15u16; 24];
    let seat = |file_name, main| SeatDeck {
        file_name,
        main,
        commanders: &[],
        expanded: main,
    };
    let seats = [
        seat("s0.txt", s0),
        seat("s1.txt", &other[..]),
        seat("s2.txt", &other[..]),
        seat("s3.txt", &other[..]),
    ];
    let cfg = draw_cfg(&seats, 42, CanonKind::Fixed, false);
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    g.set_rng(&Xoshiro256::from_seed(42));
    let mut rng = CountingRng::new(42);
    let o = start_engine(&mut g, &mut d, &mut x, book, &mut rng, &cfg).expect("start");
    let (sg, refs) = snapshot_deal(&mut g, 0, 42, &seats, 40).expect("snapshot");
    let mut sess = test_session(
        &mut g,
        &mut d,
        &mut x,
        book,
        CanonKind::Fixed,
        false,
        None,
        sg,
        refs,
    );
    let mut o = sess.keep_all_mulligans(o).expect("mulligans");
    let mut buf = [0u32; 1024];
    for _ in 0..400 {
        let Outcome::Decision(dec) = o else {
            panic!("game ended before Topic::Replacement");
        };
        if dec.kind == DecisionKind::Choose && dec.topic == Topic::Replacement {
            let n = sess.list_codes(&dec, &mut buf);
            check(&mut sess, dec, &buf[..n]);
            return;
        }
        o = sess.handle_decision(dec).expect("handle");
        assert!(!sess.stopped, "unexpected stop before replacement choice");
    }
    panic!("did not reach Topic::Replacement");
}

/// With two dredge cards in graveyard, `DONE` declines both in one canonical
/// decision and draws normally (CR 614.1, 702.52a); `REPLACE` mills two and
/// returns the dredge card to hand.
#[test]
fn dredge_done_declines_all_optional_and_replace_mills_and_returns() {
    let s0 = [repl_stub::DREDGE_TWO; 24];
    run_to_first_replacement(&s0, |sess, dec, codes| {
        sess.encode_choose_options(&dec, codes).expect("encode");
        assert!(
            sess.cands
                .iter()
                .filter(|c| unpack(c.code).act == act::REPLACE)
                .count()
                >= 2
        );
        let done = *sess
            .cands
            .iter()
            .find(|c| unpack(c.code).act == act::DONE)
            .expect("DONE");
        let (lib, gy, hand) = (
            zone_len(sess.g, zone::library(0)),
            zone_len(sess.g, zone::graveyard(0)),
            zone_len(sess.g, zone::hand(0)),
        );
        let next = sess
            .apply_replacement_decline(&dec, codes, done)
            .expect("decline all");
        assert!(!matches!(
            next,
            Outcome::Decision(d) if d.kind == DecisionKind::Choose && d.topic == Topic::Replacement
        ));
        assert_eq!(zone_len(sess.g, zone::library(0)), lib - 1);
        assert_eq!(zone_len(sess.g, zone::graveyard(0)), gy);
        assert_eq!(zone_len(sess.g, zone::hand(0)), hand + 1);
    });
    run_to_first_replacement(&s0, |sess, dec, codes| {
        sess.encode_choose_options(&dec, codes).expect("encode");
        let repl = *sess
            .cands
            .iter()
            .find(|c| unpack(c.code).act == act::REPLACE)
            .expect("REPLACE");
        let (lib, gy, hand) = (
            zone_len(sess.g, zone::library(0)),
            zone_len(sess.g, zone::graveyard(0)),
            zone_len(sess.g, zone::hand(0)),
        );
        let _ = sess.apply_native(&dec, repl.native_idx).expect("dredge");
        assert_eq!(zone_len(sess.g, zone::library(0)), lib - 2);
        assert_eq!(zone_len(sess.g, zone::graveyard(0)), gy + 1);
        assert_eq!(zone_len(sess.g, zone::hand(0)), hand + 1);
    });
}

/// When a mandatory draw replacement (`DRAW_TWO`) and an optional one
/// (`DREDGE_TWO`) both apply (CR 616.1), `DONE` is withheld.
#[test]
fn mandatory_and_optional_draw_replacement_omits_done() {
    let s0: Vec<u16> = (0..24)
        .map(|i| [repl_stub::DRAW_TWO, repl_stub::DREDGE_TWO][i % 2])
        .collect();
    run_to_first_replacement(&s0, |sess, dec, codes| {
        sess.encode_choose_options(&dec, codes)
            .expect("encode mixed");
        assert!(sess.cands.len() >= 2);
        assert!(
            sess.cands
                .iter()
                .all(|c| unpack(c.code).act == act::REPLACE)
        );
    });
}

/// Two shields of one source that prevent the same are one option; one that has less left is not (CR 615.7).
#[test]
fn shields_with_the_same_left_are_twins() {
    use gx_state::store::d07_replacement::{ReplEntry, Shield};
    let row = |remaining| Shield {
        source: 9,
        remaining,
        ..Shield::ZERO
    };
    let rows = [row(1), row(1), row(2)];
    let entry = |shield| ReplEntry {
        shield,
        ..ReplEntry::ZERO
    };
    let twins = |a, b| super::replace_order::twins(&rows, &entry(a), &entry(b));
    assert!(twins(0, 1));
    assert!(!twins(0, 2));
    let none = gx_view::repl_index::NIL;
    assert!(!twins(none, none), "two effects that are no shields");
}

/// A creature with protection from green, and a green sorcery that shields
/// each creature for 1 and then deals 3 damage to each.
const KNIGHT: u16 = 20;
const QUAKE: u16 = 21;

struct WardBook {
    ops: Vec<Op>,
    consts: Vec<u32>,
}

impl WardBook {
    fn new() -> WardBook {
        let mut words = [0u32; MAX_WORDS];
        let on_battlefield = (1u128 << 2) << sig::ZONE;
        let lit = u128::from(types::CREATURE) << sig::TYPES | on_battlefield;
        let mut creature = Filter::ANY;
        creature.clauses[0] = Clause {
            mask: lit,
            want: lit,
            ..creature.clauses[0]
        };
        creature.n = 1;
        let n = creature.with_reads().encode(&mut words);
        let mut ops = vec![Op::ZERO; 16];
        let text = "FOR_EACH_OBJ r0, #0, #3\nSHIELD r0, #1, #128\nNEXT #0\nBATCH_OPEN\n\
                    FOR_EACH_OBJ r0, #0, #7\nDEAL_DAMAGE ctx.self, r0, #3\nNEXT #4\n\
                    BATCH_CLOSE\nRET";
        let used = gx_prog::op::assemble(text, &mut ops).expect("assemble");
        ops.truncate(used);
        WardBook {
            ops,
            consts: words[..n].to_vec(),
        }
    }
}

impl Program for WardBook {
    fn face(&self, card: u16, _face: u8) -> Face {
        let mut f = Face {
            name: u32::from(card),
            ..Face::default()
        };
        match card {
            KNIGHT => {
                (f.types, f.power, f.toughness) = (types::CREATURE, 2, 9);
                (f.keywords, f.protection) = (gx_view::chars::kw::PROTECTION, 1 << 4);
            }
            QUAKE => (f.types, f.colours) = (types::SORCERY, 1 << 4),
            _ => f.types = types::ARTIFACT,
        }
        f
    }

    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        let effect = Spell {
            timing: Timing::Sorcery,
            routine: card,
            ..Spell::EMPTY
        };
        match card {
            KNIGHT => Some(Spell {
                ops: &self.ops[self.ops.len() - 1..],
                ..effect
            }),
            QUAKE => Some(Spell {
                ops: &self.ops,
                consts: &self.consts,
                regs: 2,
                ..effect
            }),
            _ => None,
        }
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell(routine, 0)
    }
}

/// Protection from the damage's source and a shield are two options (CR 616.1,
/// 702.16e): the damaged permanent stands for protection. Protection first
/// leaves the shield as it was; the shield first is used up.
#[test]
fn protection_is_an_option_beside_a_shield() {
    let s0: Vec<u16> = (0..24).map(|i| [KNIGHT, QUAKE][i % 2]).collect();
    for protection in [true, false] {
        run_book(&WardBook::new(), &s0, |sess, dec, codes| {
            sess.encode_choose_options(&dec, codes).expect("encode");
            let cands = sess.cands.clone();
            assert_eq!(cands.len(), 2);
            let acts = cands.iter().map(|c| unpack(c.code));
            assert!(acts.clone().all(|u| u.act == act::REPLACE));
            let knight = unpack(cands[0].code).b;
            let is_protection = |c: &&super::super::Cand| unpack(c.code).a == knight;
            assert_eq!(cands.iter().filter(is_protection).count(), 1);
            let ch = *cands
                .iter()
                .find(|c| is_protection(c) == protection)
                .expect("option");
            assert_eq!(super::replace_order::declines(ch.native_code), protection);
            let left = |g: &mut St| -> u32 {
                let r = g.regions();
                r.shields.iter().map(|s| u32::from(s.remaining)).sum()
            };
            let before = left(sess.g);
            let next = if protection {
                sess.apply_protection(&dec, ch)
            } else {
                sess.apply_native(&dec, ch.native_idx)
            };
            next.expect("applied");
            assert_eq!(before - left(sess.g), u32::from(!protection));
        });
    }
}

/// Several copies of one effect beside another are one option, its source the
/// copy with the lowest ref (CR 616.1): applying one of them leaves the names
/// as they are while two different effects are still to be ordered.
#[test]
fn copies_of_one_effect_are_one_option_beside_another() {
    let s0: Vec<u16> = (0..24)
        .map(|i| [repl_stub::DRAW_TWO, repl_stub::DRAW_TO_LIFE][i % 2])
        .collect();
    run_to_first_replacement(&s0, |sess, dec, codes| {
        assert!(codes.len() > 2, "an effect is there more than once");
        let mut lowest = [repl_stub::DRAW_TWO, repl_stub::DRAW_TO_LIFE].map(|card| {
            let r = EmitStore::regions(sess.g);
            let field = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)).to_vec();
            let of_card = field
                .into_iter()
                .filter(|&s| sess.g.regions().slots[usize::from(s)].card == card)
                .collect::<Vec<u16>>();
            let refs = of_card
                .iter()
                .filter_map(|&s| sess.refs.ref_of(sess.g, s))
                .collect::<Vec<u16>>();
            refs.into_iter().min().expect("on the battlefield")
        });
        lowest.sort_unstable();
        sess.encode_choose_options(&dec, codes).expect("encode");
        let named = |sess: &super::super::CanonSession<'_, DrawBook>| {
            let mut a: Vec<u16> = sess.cands.iter().map(|c| unpack(c.code).a).collect();
            a.sort_unstable();
            a
        };
        assert_eq!(named(sess), lowest);
    });
}

/// Artifacts under which every permanent enters tapped (three different cards)
/// or untapped (one), CR 614.1d.
const TAPPERS: [u16; 3] = [30, 31, 32];
const UNTAPPER: u16 = 33;

struct TapBook {
    draw: DrawBook,
    defs: [[ReplDef; 1]; 2],
}

impl TapBook {
    fn new() -> TapBook {
        let def = |arg| {
            [ReplDef {
                kind: gx_state::event::EventKind::ZoneMove,
                zq: 1 << zone::ZoneClass::Enter as u16,
                qualifier: 0,
                class: gx_view::repl_index::class::OTHER,
                flags: 0,
                routine: routine::code(routine::ZONE_REPL, arg),
                affected: gx_view::repl_index::filter::ANY,
                source: gx_view::repl_index::filter::ANY,
            }]
        };
        TapBook {
            draw: draw_book(),
            defs: [def(2), def(3)],
        }
    }
}

impl Program for TapBook {
    fn face(&self, card: u16, face: u8) -> Face {
        self.draw.face(card, face)
    }

    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        (TAPPERS.contains(&card) || card == UNTAPPER).then_some(Spell {
            timing: Timing::Sorcery,
            ops: &self.draw.ret,
            routine: card,
            ..Spell::EMPTY
        })
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell(routine, 0)
    }

    fn has_repl_defs(&self) -> bool {
        true
    }

    fn repl_defs(&self, card: u16, _face: u8) -> &[ReplDef] {
        match card {
            UNTAPPER => &self.defs[1],
            c if TAPPERS.contains(&c) => &self.defs[0],
            _ => &[],
        }
    }
}

/// Once a permanent enters tapped, the other "enters tapped" effects are no
/// options (CR 614.1d, 616.1f): with nothing else left the order is not asked,
/// and the board is the one the pick of the first of them leaves.
#[test]
fn what_enters_tapped_already_is_not_ordered_again() {
    let s0: Vec<u16> = (0..24).map(|i| TAPPERS[i % 3]).collect();
    let mut boards = Vec::new();
    for picked in [true, false] {
        run_book(&TapBook::new(), &s0, |sess, dec, codes| {
            sess.encode_choose_options(&dec, codes).expect("encode");
            assert!(sess.cands.len() >= 2, "not tapped yet: the order is asked");
            let first = sess.cands[0].native_idx;
            let next = sess.apply_native(&dec, first).expect("applied");
            let Outcome::Decision(dec) = next else {
                panic!("the engine asks for the rest")
            };
            assert_eq!(dec.topic, Topic::Replacement);
            let elided = sess.elided;
            if picked {
                sess.apply_native(&dec, 0).expect("applied");
            } else {
                sess.handle_decision(dec).expect("handled");
                assert_eq!(sess.elided, elided + 1, "nothing is asked");
            }
            boards.push(format!("{:?}", sess.g.regions().slots));
        });
    }
    assert!(boards[0] == boards[1], "one board");
}

/// While an effect that makes it enter untapped may still apply, another
/// "enters tapped" can be the last word, so the order is asked (CR 616.1f).
#[test]
fn enters_tapped_again_is_ordered_with_enters_untapped() {
    let s0: Vec<u16> = (0..24)
        .map(|i| [TAPPERS[0], TAPPERS[1], UNTAPPER][i % 3])
        .collect();
    let mut asked = false;
    run_book(&TapBook::new(), &s0, |sess, dec, codes| {
        let mut dec = dec;
        let mut n = codes.len();
        let mut buf = [0u32; 1024];
        buf[..n].copy_from_slice(codes);
        for _ in 0..200 {
            if dec.topic == Topic::Replacement {
                let f = sess.frame_ref(dec.frame).expect("a frame");
                let ev = gx_core::control::replace::cursor_event(sess.g, f).expect("a move");
                let tapped = ev.b & gx_state::event::emit::enter_face::TAPPED != 0;
                sess.encode_choose_options(&dec, &buf[..n]).expect("encode");
                let card = |c: &super::super::Cand| {
                    let a = unpack(c.code).a;
                    let slots = 0..EmitStore::regions(sess.g).slots.len() as u16;
                    let at = slots.into_iter().find(|&s| {
                        sess.g.regions().slots[usize::from(s)].zone != zone::NONE
                            && sess.refs.ref_of(sess.g, s) == Some(a)
                    });
                    at.map(|s| sess.g.regions().slots[usize::from(s)].card)
                };
                let cands = sess.cands.clone();
                let cards: Vec<_> = cands.iter().map(card).collect();
                let untap = cards.contains(&Some(UNTAPPER));
                if tapped && untap && cards.iter().any(|c| *c != Some(UNTAPPER)) {
                    asked = true;
                    return;
                }
                let tap = cards.iter().position(|c| *c != Some(UNTAPPER)).unwrap_or(0);
                match sess
                    .apply_native(&dec, cands[tap].native_idx)
                    .expect("applied")
                {
                    Outcome::Decision(d) => dec = d,
                    _ => return,
                }
            } else {
                match sess.handle_decision(dec).expect("handled") {
                    Outcome::Decision(d) => dec = d,
                    _ => return,
                }
            }
            n = if dec.topic == Topic::Replacement {
                sess.list_codes(&dec, &mut buf)
            } else {
                0
            };
        }
    });
    assert!(asked, "tapped once, one tapper and the untapper are asked");
}
